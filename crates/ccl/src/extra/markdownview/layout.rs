//! Lays a block out in pixels: lines of styled runs (the leaves the user
//! selects), the decorations under them (code boxes, quote bars, table
//! grids), and the buttons and links to click.  Colors are roles, resolved
//! when painting, so a theme change needs no new layout.

use std::rc::Rc;

use crate::graphics::TextMetrics;
use crate::types::{Color, Font, FontStyle, Rect};

use super::model::*;
use crate::extra::codeedit::TokenKind;

/// Lines of code shown before "Show more".
pub const CODE_CAP: usize = 400;
/// Table rows shown before "Show more".
pub const TABLE_CAP: usize = 200;
/// How many more each "Show more" reveals.
pub const MORE_STEP: usize = 1500;
/// Code above this size is not highlighted.
const HIGHLIGHT_MAX: usize = 200_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    Ui,
    Bold,
    Italic,
    BoldItalic,
    Mono,
    MonoBold,
    Head(u8),
}

impl Face {
    pub fn index(self) -> usize {
        match self {
            Face::Ui => 0,
            Face::Bold => 1,
            Face::Italic => 2,
            Face::BoldItalic => 3,
            Face::Mono => 4,
            Face::MonoBold => 5,
            Face::Head(n) => 5 + n.clamp(1, 6) as usize,
        }
    }
    pub const COUNT: usize = 12;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sev {
    Info,
    Success,
    Warning,
    Error,
    Hint,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToneRole {
    Text,
    Icon,
    Bg,
}

/// What a color is, resolved against the theme when painting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    Fg,
    Muted,
    Link,
    CodeBg,
    CodeHead,
    Border,
    Accent,
    TableHead,
    Zebra,
    Tone(Sev, ToneRole),
    Token(TokenKind),
    Abs(Color),
}

pub fn alert_sev(a: Alert) -> Sev {
    match a {
        Alert::Note => Sev::Info,
        Alert::Tip => Sev::Success,
        Alert::Important => Sev::Hint,
        Alert::Warning => Sev::Warning,
        Alert::Caution => Sev::Error,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RunStyle {
    pub face: Face,
    pub role: Role,
    pub bg: Option<Role>,
    pub strike: bool,
    pub underline: bool,
    pub link: Option<Rc<str>>,
}

#[derive(Clone, Debug)]
pub struct Run {
    /// The leaf-relative character range.
    pub c0: usize,
    pub c1: usize,
    pub x: i32,
    pub w: i32,
    pub text: String,
    pub style: RunStyle,
}

/// One line of text: what selection, copy and hit testing work on.
#[derive(Clone, Debug)]
pub struct Leaf {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// The character range in the block's plain text.
    pub start: usize,
    pub end: usize,
    pub runs: Vec<Run>,
    /// Distance from the top to the baseline.
    pub base: i32,
    pub base_face: Face,
    /// Moves with the block's horizontal scroll.
    pub scroll: bool,
    pub draw: bool,
    /// Counts as a heading line of this level (accessibility).
    pub heading: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Copy,
    Insert,
    Apply,
    ShowMore,
}

#[derive(Clone, Debug)]
pub struct Button {
    pub r: Rect,
    pub label: String,
    pub icon: Option<&'static str>,
    pub action: Action,
    pub tip: String,
}

#[derive(Clone, Debug)]
pub enum Op {
    Fill {
        r: Rect,
        role: Role,
        radius: i32,
        scroll: bool,
    },
    /// A band across the whole width of the view (gutter included).
    Bleed { y0: i32, y1: i32, role: Role },
    Frame {
        r: Rect,
        role: Role,
        radius: i32,
        scroll: bool,
    },
    Line {
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        role: Role,
        scroll: bool,
    },
    Icon {
        r: Rect,
        name: &'static str,
        role: Role,
    },
    Check {
        r: Rect,
        checked: bool,
        scroll: bool,
    },
    Glyph {
        y: i32,
        kind: RowGlyph,
        color: Color,
    },
    Text {
        x: i32,
        y: i32,
        text: String,
        face: Face,
        role: Role,
    },
}

/// What kind of thing a block is, for accessibility.
#[derive(Clone, Debug, PartialEq)]
pub enum Semantic {
    Heading(u8),
    Code(String),
    Table { cols: usize },
    List,
    Other,
}

#[derive(Debug)]
pub struct Laid {
    pub env: u64,
    pub height: i32,
    /// The widest content (more than the width: the block scrolls).
    pub content_w: i32,
    pub width: i32,
    pub plain: String,
    pub nchars: usize,
    pub leaves: Vec<Leaf>,
    pub ops: Vec<Op>,
    pub buttons: Vec<Button>,
    pub row: Option<(u64, String)>,
    pub semantic: Semantic,
    /// The raw text a code block copies.
    pub code: Option<String>,
    /// A table's cells as (leaf index range start, header text).
    pub headers: Vec<String>,
    pub cells: Vec<(usize, usize, usize)>,
}

impl Laid {
    pub fn scrolls(&self) -> bool {
        self.content_w > self.width + 1
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutKey {
    pub width: i32,
    pub font: String,
    pub ui_pt: i32,
    pub mono_pt: i32,
    pub compact: bool,
    pub wrap_code: bool,
    pub actions: u8,
    pub radius: i32,
}

pub struct Fonts {
    pub f: Vec<Font>,
}

impl Fonts {
    pub fn new(name: &str, ui_pt: i32, mono_pt: i32, compact: bool) -> Fonts {
        let mk = |n: &str, pt: i32, b: bool, i: bool| {
            let mut f = Font {
                name: n.into(),
                size: pt.max(6),
                ..Font::default()
            };
            if b {
                f.style.include(FontStyle::Bold);
            }
            if i {
                f.style.include(FontStyle::Italic);
            }
            f
        };
        let pct: [i32; 6] = if compact {
            [125, 114, 106, 100, 100, 100]
        } else {
            [140, 122, 110, 102, 100, 100]
        };
        let mut f = vec![
            mk(name, ui_pt, false, false),
            mk(name, ui_pt, true, false),
            mk(name, ui_pt, false, true),
            mk(name, ui_pt, true, true),
            mk("Consolas", mono_pt, false, false),
            mk("Consolas", mono_pt, true, false),
        ];
        for p in pct {
            f.push(mk(name, ((ui_pt * p + 50) / 100).max(ui_pt), true, false));
        }
        Fonts { f }
    }
    pub fn get(&self, face: Face) -> &Font {
        &self.f[face.index()]
    }
}

/// The measures a layout is made with.
pub struct Env {
    pub id: u64,
    pub key: LayoutKey,
    pub fonts: Fonts,
    pub th: [i32; Face::COUNT],
    pub asc: [i32; Face::COUNT],
    pub extra: i32,
    pub lh: i32,
    pub mlh: i32,
    pub cw: i32,
    pub cw_ui: i32,
    pub gap: i32,
    pub igap: i32,
    /// Laid out on a grid of character cells.
    pub cell: bool,
}

impl Env {
    pub fn new(m: &dyn TextMetrics, key: LayoutKey, id: u64) -> Env {
        let fonts = Fonts::new(&key.font, key.ui_pt, key.mono_pt, key.compact);
        let mut th = [0; Face::COUNT];
        let mut asc = [0; Face::COUNT];
        for (i, f) in fonts.f.iter().enumerate() {
            th[i] = m.text_height(f).max(1);
            asc[i] = m.font_metrics(f).ascent;
        }
        let cell = m.character_cell();
        // (On a grid of cells every line is a row, and nothing is a fraction of one.)
        let extra = if cell.is_some() {
            0
        } else if key.compact {
            2
        } else {
            4
        };
        let cw = m.text_width("0000000000", &fonts.f[4]).max(10) / 10;
        let cw_ui = (m.text_width("abcdefghijklmnopqrstuvwxyz", &fonts.f[0]) / 26).max(3);
        let lh = th[0] + extra;
        let mlh = th[4]
            + if cell.is_some() {
                0
            } else if key.compact {
                1
            } else {
                3
            };
        let (gap, igap) = match cell {
            Some(cc) => (cc.cy, 0),
            None => (
                if key.compact { 6 } else { 10 },
                if key.compact { 3 } else { 5 },
            ),
        };
        Env {
            id,
            fonts,
            th,
            asc,
            extra,
            lh,
            mlh,
            cw: cw.max(1),
            cw_ui,
            gap,
            igap,
            cell: cell.is_some(),
            key,
        }
    }
    pub fn line_h(&self, face: Face) -> i32 {
        match face {
            Face::Mono | Face::MonoBold => self.mlh,
            f => self.th[f.index()] + self.extra,
        }
    }
    pub fn width_of(&self, m: &dyn TextMetrics, text: &str, face: Face) -> i32 {
        m.text_width(text, self.fonts.get(face))
    }
}

/// The gap between two blocks of a document.
pub fn block_gap(e: &Env, prev: &Block, next: &Block) -> i32 {
    if matches!(prev, Block::Row(_)) || matches!(next, Block::Row(_)) {
        return 0;
    }
    // (A row each on a grid of cells: nothing is a fraction of one.)
    if e.cell {
        return e.gap;
    }
    let extra = if matches!(next, Block::Heading(..)) {
        e.gap / 2 + 1
    } else {
        0
    };
    e.gap + extra
}

/// A rough height for a block not yet laid out.
pub fn estimate(e: &Env, tb: &TopBlock) -> i32 {
    let (bytes, lines) = tb.weight;
    let w = e.key.width.max(60);
    match &*tb.block {
        Block::Row(r) => {
            if r.text.is_empty() {
                r.spacer.max(2)
            } else {
                let n =
                    (r.text.len() as i32 * e.cw_ui / w + 1 + r.text.matches('\n').count() as i32)
                        .max(1);
                n * e.lh + 2
            }
        }
        Block::Code { .. } | Block::Html(_) => {
            (lines.min(CODE_CAP + 1) as i32 + 1) * e.mlh + e.lh + 20
        }
        Block::Table { rows, .. } => (rows.len().min(TABLE_CAP) as i32 + 1) * (e.lh + 6) + 8,
        Block::Rule => 9,
        _ => {
            let per_line = (w / e.cw_ui).max(8) as usize;
            let l = bytes / per_line + 1 + lines;
            (l as i32) * e.lh
        }
    }
}

// ---- tokens ------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TK {
    Word,
    Space,
    Break,
}

#[derive(Clone, Debug)]
struct Tok {
    text: String,
    w: i32,
    style: RunStyle,
    kind: TK,
    off: usize,
}

fn span_face(base: Face, sp: &Span) -> Face {
    if sp.code {
        return if matches!(base, Face::Bold | Face::Head(_)) {
            Face::MonoBold
        } else {
            Face::Mono
        };
    }
    match base {
        Face::Head(n) => Face::Head(n),
        Face::Mono | Face::MonoBold => base,
        _ => {
            let bold = sp.bold || base == Face::Bold || base == Face::BoldItalic;
            let italic = sp.italic || base == Face::Italic || base == Face::BoldItalic;
            match (bold, italic) {
                (true, true) => Face::BoldItalic,
                (true, false) => Face::Bold,
                (false, true) => Face::Italic,
                _ => Face::Ui,
            }
        }
    }
}

fn tokenize(
    m: &dyn TextMetrics,
    e: &Env,
    spans: &[Span],
    base: Face,
    role: Role,
    pre: bool,
) -> (Vec<Tok>, String) {
    let mut toks: Vec<Tok> = Vec::new();
    let mut text = String::new();
    let mut off = 0usize;
    for sp in spans {
        let face = span_face(base, sp);
        let style = RunStyle {
            face,
            role: if sp.link.is_some() { Role::Link } else { role },
            bg: sp.code.then_some(Role::CodeBg),
            strike: sp.strike,
            underline: sp.link.is_some(),
            link: sp.link.clone(),
        };
        let s: String = if sp.image {
            format!("[image: {}]", sp.text)
        } else {
            sp.text.clone()
        };
        let mut push = |toks: &mut Vec<Tok>, t: String, kind: TK| {
            if t.is_empty() {
                return;
            }
            if kind == TK::Space && !pre && toks.last().is_some_and(|l| l.kind == TK::Space) {
                return;
            }
            let w = if kind == TK::Break {
                0
            } else {
                e.width_of(m, &t, face)
            };
            let n = t.chars().count();
            text.push_str(&t);
            toks.push(Tok {
                text: t,
                w,
                style: style.clone(),
                kind,
                off,
            });
            off += n;
        };
        if sp.code {
            for (i, part) in s.split('\n').enumerate() {
                if i > 0 {
                    push(&mut toks, "\n".into(), TK::Break);
                }
                push(&mut toks, part.to_string(), TK::Word);
            }
            continue;
        }
        let mut word = String::new();
        let mut spaces = 0usize;
        for c in s.chars() {
            match c {
                '\n' => {
                    push(&mut toks, std::mem::take(&mut word), TK::Word);
                    if spaces > 0 {
                        push(
                            &mut toks,
                            " ".repeat(if pre { spaces } else { 1 }),
                            TK::Space,
                        );
                        spaces = 0;
                    }
                    push(&mut toks, "\n".into(), TK::Break);
                }
                ' ' | '\t' => {
                    push(&mut toks, std::mem::take(&mut word), TK::Word);
                    spaces += if c == '\t' { 4 } else { 1 };
                }
                c => {
                    if spaces > 0 {
                        push(
                            &mut toks,
                            " ".repeat(if pre { spaces } else { 1 }),
                            TK::Space,
                        );
                        spaces = 0;
                    }
                    word.push(c);
                }
            }
        }
        push(&mut toks, std::mem::take(&mut word), TK::Word);
        if spaces > 0 {
            push(
                &mut toks,
                " ".repeat(if pre { spaces } else { 1 }),
                TK::Space,
            );
        }
    }
    (toks, text)
}

fn trim_tail(line: &mut Vec<Tok>) {
    while line.last().is_some_and(|t| t.kind == TK::Space) {
        line.pop();
    }
}

fn break_lines(m: &dyn TextMetrics, e: &Env, toks: Vec<Tok>, avail: i32) -> Vec<Vec<Tok>> {
    let avail = avail.max(e.cw_ui * 4);
    let mut lines: Vec<Vec<Tok>> = Vec::new();
    let mut cur: Vec<Tok> = Vec::new();
    let mut cw = 0;
    for t in toks {
        match t.kind {
            TK::Break => {
                trim_tail(&mut cur);
                lines.push(std::mem::take(&mut cur));
                cw = 0;
            }
            TK::Space => {
                if !cur.is_empty() {
                    cw += t.w;
                    cur.push(t);
                }
            }
            TK::Word => {
                if cw + t.w > avail && cur.iter().any(|x| x.kind == TK::Word) {
                    trim_tail(&mut cur);
                    lines.push(std::mem::take(&mut cur));
                    cw = 0;
                }
                if t.w > avail {
                    // A word wider than the line is cut.
                    let mut piece = String::new();
                    let mut pw = 0;
                    let mut off = t.off;
                    let mut chars = t.text.chars().peekable();
                    while let Some(c) = chars.next() {
                        let mut b = [0u8; 4];
                        let w = e.width_of(m, c.encode_utf8(&mut b), t.style.face);
                        if pw + w > avail && !piece.is_empty() {
                            let n = piece.chars().count();
                            cur.push(Tok {
                                text: std::mem::take(&mut piece),
                                w: pw,
                                style: t.style.clone(),
                                kind: TK::Word,
                                off,
                            });
                            off += n;
                            lines.push(std::mem::take(&mut cur));
                            pw = 0;
                        }
                        piece.push(c);
                        pw += w;
                        if chars.peek().is_none() {
                            cw = pw;
                            cur.push(Tok {
                                text: std::mem::take(&mut piece),
                                w: pw,
                                style: t.style.clone(),
                                kind: TK::Word,
                                off,
                            });
                        }
                    }
                } else {
                    cw += t.w;
                    cur.push(t);
                }
            }
        }
    }
    trim_tail(&mut cur);
    if !cur.is_empty() || lines.is_empty() {
        lines.push(cur);
    }
    lines
}

// ---- the builder -------------------------------------------------------------------

pub struct B<'a> {
    pub m: &'a dyn TextMetrics,
    pub e: &'a Env,
    plain: String,
    n: usize,
    leaves: Vec<Leaf>,
    ops: Vec<Op>,
    buttons: Vec<Button>,
    content_w: i32,
    scroll: bool,
    row: Option<(u64, String)>,
    semantic: Semantic,
    code: Option<String>,
    headers: Vec<String>,
    cells: Vec<(usize, usize, usize)>,
    shown: usize,
    depth: usize,
}

/// Lays `block` out in `width` pixels.
pub fn layout_block(m: &dyn TextMetrics, e: &Env, block: &Block, shown: usize) -> Laid {
    let mut b = B {
        m,
        e,
        plain: String::new(),
        n: 0,
        leaves: Vec::new(),
        ops: Vec::new(),
        buttons: Vec::new(),
        content_w: 0,
        scroll: false,
        row: None,
        semantic: Semantic::Other,
        code: None,
        headers: Vec::new(),
        cells: Vec::new(),
        shown,
        depth: 0,
    };
    let w = e.key.width.max(40);
    let mut h = b.block(block, 0, 0, w);
    b.content_w = b.content_w.max(w.min(b.content_w.max(0)));
    let scrolls = b.content_w > w + 1;
    if scrolls {
        h += 6;
    }
    Laid {
        env: e.id,
        height: h,
        content_w: b.content_w,
        width: w,
        plain: b.plain,
        nchars: b.n,
        leaves: b.leaves,
        ops: b.ops,
        buttons: b.buttons,
        row: b.row,
        semantic: b.semantic,
        code: b.code,
        headers: b.headers,
        cells: b.cells,
    }
}

impl B<'_> {
    fn push_plain(&mut self, s: &str) -> usize {
        let at = self.n;
        self.plain.push_str(s);
        self.n += s.chars().count();
        at
    }

    fn sep(&mut self, s: &str) {
        if self.n > 0 {
            self.push_plain(s);
        }
    }

    /// A drawn leaf of one line of `text`, at `x, y`, `h` high.
    fn text_leaf(&mut self, text: &str, face: Face, role: Role, x: i32, y: i32, h: i32) {
        let w = self.e.width_of(self.m, text, face);
        let start = self.push_plain(text);
        let base = (h - self.e.th[face.index()]) / 2 + self.e.asc[face.index()];
        let n = text.chars().count();
        let style = RunStyle {
            face,
            role,
            bg: None,
            strike: false,
            underline: false,
            link: None,
        };
        self.leaves.push(Leaf {
            x,
            y,
            w,
            h,
            start,
            end: start + n,
            runs: vec![Run {
                c0: 0,
                c1: n,
                x: 0,
                w,
                text: text.to_string(),
                style,
            }],
            base,
            base_face: face,
            scroll: self.scroll,
            draw: true,
            heading: 0,
        });
        self.content_w = self.content_w.max(x + w);
    }

    /// Lays out inline spans as lines; returns the new y.
    #[allow(clippy::too_many_arguments)]
    fn inline(
        &mut self,
        spans: &[Span],
        face: Face,
        role: Role,
        x: i32,
        y: i32,
        w: i32,
        pre: bool,
        align: Align,
        heading: u8,
    ) -> i32 {
        let (toks, text) = tokenize(self.m, self.e, spans, face, role, pre);
        let base = self.push_plain(&text);
        let lines = break_lines(self.m, self.e, toks, w);
        let lh = self.e.line_h(face);
        let mut y = y;
        for line in lines {
            if line.is_empty() {
                y += lh;
                continue;
            }
            let lw: i32 = line.iter().map(|t| t.w).sum();
            let shift = match align {
                Align::Left => 0,
                Align::Center => ((w - lw) / 2).max(0),
                Align::Right => (w - lw).max(0),
            };
            let first = line[0].off;
            let last = line
                .last()
                .map_or(first, |t| t.off + t.text.chars().count());
            let mut runs: Vec<Run> = Vec::new();
            let mut px = 0;
            for t in &line {
                let n = t.text.chars().count();
                let (c0, c1) = (t.off - first, t.off - first + n);
                match runs.last_mut() {
                    Some(r) if r.style == t.style => {
                        r.text.push_str(&t.text);
                        r.c1 = c1;
                        r.w += t.w;
                    }
                    _ => runs.push(Run {
                        c0,
                        c1,
                        x: px,
                        w: t.w,
                        text: t.text.clone(),
                        style: t.style.clone(),
                    }),
                }
                px += t.w;
            }
            let base_y = (lh - self.e.th[face.index()]) / 2 + self.e.asc[face.index()];
            self.leaves.push(Leaf {
                x: x + shift,
                y,
                w: lw,
                h: lh,
                start: base + first,
                end: base + last,
                runs,
                base: base_y,
                base_face: face,
                scroll: self.scroll,
                draw: true,
                heading,
            });
            self.content_w = self.content_w.max(x + shift + lw);
            y += lh;
        }
        y
    }

    fn block(&mut self, b: &Block, x: i32, y: i32, w: i32) -> i32 {
        let e = self.e;
        match b {
            Block::Para(spans) => {
                self.inline(spans, Face::Ui, Role::Fg, x, y, w, false, Align::Left, 0)
            }
            Block::Heading(n, spans) => {
                if matches!(self.semantic, Semantic::Other) && self.n == 0 {
                    self.semantic = Semantic::Heading(*n);
                }
                let role = if *n >= 6 { Role::Muted } else { Role::Fg };
                self.inline(spans, Face::Head(*n), role, x, y, w, false, Align::Left, *n)
            }
            Block::Rule => {
                let ym = y + 4;
                self.ops.push(Op::Line {
                    x0: x,
                    y0: ym,
                    x1: x + w,
                    y1: ym,
                    role: Role::Border,
                    scroll: false,
                });
                y + 9
            }
            Block::Code { lang, path, text } => {
                self.semantic = Semantic::Code(lang.clone());
                self.code = Some(text.trim_end_matches('\n').to_string());
                self.code_box(lang, path.as_deref(), text, x, y, w, true)
            }
            Block::Html(t) => self.code_box("", None, t, x, y, w, false),
            Block::Quote { alert, kids } => self.quote(*alert, kids, x, y, w),
            Block::List { start, items } => {
                if matches!(self.semantic, Semantic::Other) && self.n == 0 {
                    self.semantic = Semantic::List;
                }
                self.list(*start, items, x, y, w)
            }
            Block::Table { align, head, rows } => self.table(align, head, rows, x, y, w),
            Block::Footnote(name, kids) => {
                let label = format!("[{name}]");
                let lw = e.width_of(self.m, &label, Face::Ui) + 6;
                self.text_leaf(&label, Face::Ui, Role::Muted, x, y, e.lh);
                self.push_plain(" ");
                self.children(kids, x + lw, y, w - lw, "\n")
            }
            Block::Row(r) => self.row(r, x, y, w),
        }
    }

    fn children(&mut self, kids: &[Block], x: i32, y: i32, w: i32, sep: &str) -> i32 {
        let mut y = y;
        for (i, k) in kids.iter().enumerate() {
            if i > 0 {
                let g = if matches!(k, Block::List { .. })
                    || matches!(kids[i - 1], Block::List { .. })
                {
                    e_small(self.e)
                } else if self.e.cell {
                    0
                } else {
                    self.e.igap + 1
                };
                y += g;
                self.sep(sep);
            }
            y = self.block(k, x, y, w);
        }
        y
    }

    fn quote(&mut self, alert: Option<Alert>, kids: &[Block], x: i32, y: i32, w: i32) -> i32 {
        let e = self.e;
        let bar = 3;
        let inset = bar + 8;
        let mut cy = y;
        let bg_idx = self.ops.len();
        self.ops.push(Op::Line {
            x0: 0,
            y0: 0,
            x1: 0,
            y1: 0,
            role: Role::Fg,
            scroll: false,
        });
        let sev = alert.map(alert_sev);
        let pad_v = if alert.is_some() { 6 } else { 1 };
        if sev.is_some() {
            cy += pad_v;
        }
        if let Some(a) = alert {
            let titled = !matches!(kids.first(), Some(Block::Para(s)) if s.first().is_some_and(|f| f.text.trim_start().to_ascii_lowercase().starts_with(&format!("{}:", a.label().to_ascii_lowercase()))));
            if titled {
                let isz = 14;
                let sv = alert_sev(a);
                self.ops.push(Op::Icon {
                    r: Rect::new(
                        x + inset,
                        cy + (e.lh - isz) / 2,
                        x + inset + isz,
                        cy + (e.lh - isz) / 2 + isz,
                    ),
                    name: a.icon(),
                    role: Role::Tone(sv, ToneRole::Icon),
                });
                self.text_leaf(
                    a.label(),
                    Face::Bold,
                    Role::Tone(sv, ToneRole::Text),
                    x + inset + isz + 5,
                    cy,
                    e.lh,
                );
                self.push_plain("\n");
                cy += e.lh + 1;
            }
        }
        let rx = if sev.is_some() { 6 } else { 0 };
        cy = self.children(
            kids,
            x + inset + rx,
            cy,
            w - inset - rx - if sev.is_some() { 8 } else { 0 },
            "\n\n",
        );
        if sev.is_some() {
            cy += pad_v;
        }
        let r = Rect::new(x, y, x + w, cy);
        let bar_role = match sev {
            Some(s) => Role::Tone(s, ToneRole::Icon),
            None => Role::Accent,
        };
        if let Some(s) = sev {
            self.ops[bg_idx] = Op::Fill {
                r,
                role: Role::Tone(s, ToneRole::Bg),
                radius: e.key.radius,
                scroll: false,
            };
            self.ops.push(Op::Fill {
                r: Rect::new(x, y + 1, x + bar, cy - 1),
                role: bar_role,
                radius: 0,
                scroll: false,
            });
        } else {
            self.ops[bg_idx] = Op::Fill {
                r: Rect::new(x, y, x + bar, cy),
                role: bar_role,
                radius: 1,
                scroll: false,
            };
        }
        cy
    }

    fn list(&mut self, start: Option<u64>, items: &[Item], x: i32, y: i32, w: i32) -> i32 {
        let e = self.e;
        let marker = |i: usize| match start {
            Some(s) => format!("{}.", s + i as u64),
            None => "\u{2022}".to_string(),
        };
        let mut mw = items
            .iter()
            .enumerate()
            .map(|(i, _)| e.width_of(self.m, &marker(i), Face::Ui))
            .max()
            .unwrap_or(8);
        if items.iter().any(|i| i.task.is_some()) {
            mw = mw.max(14);
        }
        let indent = mw + if e.key.compact { 6 } else { 8 };
        let mut cy = y;
        self.depth += 1;
        for (i, it) in items.iter().enumerate() {
            if i > 0 {
                cy += if e.key.compact { 2 } else { 3 };
                self.sep("\n");
            }
            let m_y = cy;
            let leaf0 = self.leaves.len();
            match it.task {
                Some(done) => {
                    let sz = 12.min(e.lh - 2);
                    let r = Rect::new(
                        x + mw - sz,
                        m_y + (e.lh - sz) / 2,
                        x + mw,
                        m_y + (e.lh - sz) / 2 + sz,
                    );
                    let scroll = self.scroll;
                    self.ops.push(Op::Check {
                        r,
                        checked: done,
                        scroll,
                    });
                    let label = if done { "[x]" } else { "[ ]" };
                    let start_c = self.push_plain(label);
                    self.leaves.push(Leaf {
                        x: r.left,
                        y: m_y,
                        w: sz,
                        h: e.lh,
                        start: start_c,
                        end: start_c + 3,
                        runs: Vec::new(),
                        base: 0,
                        base_face: Face::Ui,
                        scroll,
                        draw: false,
                        heading: 0,
                    });
                    self.push_plain(" ");
                }
                None => {
                    let t = marker(i);
                    let tw = e.width_of(self.m, &t, Face::Ui);
                    self.text_leaf(&t, Face::Ui, Role::Muted, x + mw - tw, m_y, e.lh);
                    self.push_plain(" ");
                }
            }
            let end = if it.kids.is_empty() {
                m_y + e.lh
            } else {
                self.children(&it.kids, x + indent, cy, w - indent, "\n")
            };
            cy = end.max(m_y + e.lh);
            if matches!(self.semantic, Semantic::List) && self.depth == 1 {
                let l1 = self.leaves.len();
                self.cells.push((leaf0, l1, usize::MAX));
            }
        }
        self.depth -= 1;
        cy
    }

    fn table(
        &mut self,
        align: &[Align],
        head: &[Vec<Span>],
        rows: &[Vec<Vec<Span>>],
        x: i32,
        y: i32,
        w: i32,
    ) -> i32 {
        let e = self.e;
        let shown = if self.shown == 0 {
            TABLE_CAP
        } else {
            self.shown
        };
        let nrows = rows.len().min(shown);
        let cols = head
            .len()
            .max(rows.iter().take(nrows).map(|r| r.len()).max().unwrap_or(0))
            .max(1);
        self.semantic = Semantic::Table { cols };
        let padx = if e.cell {
            e.cw_ui
        } else if e.key.compact {
            6
        } else {
            9
        };
        let pady = if e.cell {
            0
        } else if e.key.compact {
            2
        } else {
            4
        };
        // Natural and minimum width of each column.
        let mut nat = vec![0i32; cols];
        let mut min = vec![e.cw_ui * 3; cols];
        let measure = |this: &Self, spans: &[Span], face: Face, nat: &mut i32, min: &mut i32| {
            let (toks, _) = tokenize(this.m, e, spans, face, Role::Fg, false);
            let mut line = 0;
            for t in &toks {
                match t.kind {
                    TK::Break => {
                        *nat = (*nat).max(line);
                        line = 0;
                    }
                    _ => line += t.w,
                }
                if t.kind == TK::Word {
                    *min = (*min).max(t.w.min(e.cw_ui * 14));
                }
            }
            *nat = (*nat).max(line);
        };
        for (c, cell) in head.iter().enumerate() {
            let (mut n, mut mi) = (nat[c], min[c]);
            measure(self, cell, Face::Bold, &mut n, &mut mi);
            nat[c] = n;
            min[c] = mi;
        }
        for r in rows.iter().take(nrows) {
            for (c, cell) in r.iter().enumerate().take(cols) {
                let (mut n, mut mi) = (nat[c], min[c]);
                measure(self, cell, Face::Ui, &mut n, &mut mi);
                nat[c] = n;
                min[c] = mi;
            }
        }
        let extra_pad = 2 * padx;
        let total_nat: i32 = nat.iter().map(|n| n + extra_pad).sum();
        let total_min: i32 = min.iter().map(|n| n + extra_pad).sum();
        let mut colw: Vec<i32> = if total_nat <= w {
            nat.iter().map(|n| n + extra_pad).collect()
        } else if total_min >= w {
            min.iter().map(|n| n + extra_pad).collect()
        } else {
            let spare = (w - total_min) as i64;
            let want: i64 = nat
                .iter()
                .zip(&min)
                .map(|(a, b)| (a - b).max(0) as i64)
                .sum::<i64>()
                .max(1);
            nat.iter()
                .zip(&min)
                .map(|(a, b)| b + extra_pad + ((a - b).max(0) as i64 * spare / want) as i32)
                .collect()
        };
        for cw in &mut colw {
            *cw = (*cw).max(e.cw_ui * 3 + extra_pad);
        }
        let table_w: i32 = colw.iter().sum();
        let scrolls = table_w > w;
        self.scroll = scrolls;
        let mut xs = vec![x];
        for cw in &colw {
            xs.push(xs.last().copied().unwrap_or(x) + cw);
        }
        let mut cy = y;
        let all: Vec<(&[Vec<Span>], bool)> = std::iter::once((head, true))
            .chain(rows.iter().take(nrows).map(|r| (r.as_slice(), false)))
            .collect();
        let grid_start = self.ops.len();
        let top = y;
        for (ri, (cells, is_head)) in all.iter().enumerate() {
            if ri > 0 || !head.is_empty() {
                self.sep("\n");
            }
            if ri == 0 && head.is_empty() {
                continue;
            }
            let row_y = cy;
            let mut row_h = e.lh + 2 * pady;
            // Lay the cells out into a scratch builder to learn the height first.
            let mut cell_lines: Vec<(usize, i32)> = Vec::new();
            for c in 0..cols {
                let spans: &[Span] = cells.get(c).map_or(&[], |v| v.as_slice());
                let face = if *is_head { Face::Bold } else { Face::Ui };
                if c > 0 {
                    self.push_plain("\t");
                }
                let lstart = self.leaves.len();
                let al = align.get(c).copied().unwrap_or_default();
                let bottom = self.inline(
                    spans,
                    face,
                    Role::Fg,
                    xs[c] + padx,
                    row_y + pady,
                    colw[c] - extra_pad,
                    false,
                    al,
                    0,
                );
                cell_lines.push((lstart, bottom));
                row_h = row_h.max(bottom - row_y + pady);
                if *is_head && c < cols {
                    self.headers.push(super::model::spans_text(spans));
                }
                self.cells.push((lstart, self.leaves.len(), c));
            }
            let band = Rect::new(x, row_y, x + table_w, row_y + row_h);
            if *is_head {
                self.ops.insert(
                    grid_start,
                    Op::Fill {
                        r: band,
                        role: Role::TableHead,
                        radius: 0,
                        scroll: scrolls,
                    },
                );
            } else if ri % 2 == 0 {
                self.ops.insert(
                    grid_start,
                    Op::Fill {
                        r: band,
                        role: Role::Zebra,
                        radius: 0,
                        scroll: scrolls,
                    },
                );
            }
            cy = row_y + row_h;
            // (On a grid of cells the rows are told apart by the band and the zebra, not by rules between them.)
            if ri + 1 < all.len() && !e.cell {
                self.ops.push(Op::Line {
                    x0: x,
                    y0: cy,
                    x1: x + table_w,
                    y1: cy,
                    role: Role::Border,
                    scroll: scrolls,
                });
            }
        }
        for &xc in xs.iter().take(cols).skip(1) {
            self.ops.push(Op::Line {
                x0: xc,
                y0: top,
                x1: xc,
                y1: cy,
                role: Role::Border,
                scroll: scrolls,
            });
        }
        if !e.cell {
            self.ops.push(Op::Frame {
                r: Rect::new(x, top, x + table_w, cy),
                role: Role::Border,
                radius: 0,
                scroll: scrolls,
            });
        }
        self.content_w = self.content_w.max(table_w);
        self.scroll = false;
        if rows.len() > nrows {
            let more = rows.len() - nrows;
            cy += 4;
            cy = self.more_button(
                &format!(
                    "Show {} more row{}",
                    more.min(MORE_STEP),
                    if more.min(MORE_STEP) == 1 { "" } else { "s" }
                ),
                x,
                cy,
            );
        }
        cy
    }

    fn more_button(&mut self, label: &str, x: i32, y: i32) -> i32 {
        let e = self.e;
        let tw = e.width_of(self.m, label, Face::Ui);
        let h = e.lh + 2;
        self.buttons.push(Button {
            r: Rect::new(x, y, x + tw + 20, y + h),
            label: label.to_string(),
            icon: None,
            action: Action::ShowMore,
            tip: "Show more".into(),
        });
        y + h
    }

    #[allow(clippy::too_many_arguments)]
    fn code_box(
        &mut self,
        lang: &str,
        path: Option<&str>,
        text: &str,
        x: i32,
        y: i32,
        w: i32,
        header: bool,
    ) -> i32 {
        let e = self.e;
        let r = e.key.radius;
        let padx = if e.cell {
            e.cw_ui
        } else if e.key.compact {
            7
        } else {
            10
        };
        let pady = if e.cell {
            0
        } else if e.key.compact {
            4
        } else {
            6
        };
        let hh = if header { e.lh + 5 } else { 0 };
        let shown = if self.shown == 0 {
            CODE_CAP
        } else {
            self.shown
        };
        let text = text.strip_suffix('\n').unwrap_or(text);
        let total_lines = text.bytes().filter(|b| *b == b'\n').count() + 1;
        let lines: Vec<&str> = text.split('\n').take(shown).collect();
        let snippet_len: usize = lines.iter().map(|l| l.len() + 1).sum();
        let kinds = if header && snippet_len <= HIGHLIGHT_MAX && !lang.is_empty() {
            crate::extra::codeedit::highlight_snippet(lang, &lines.join("\n"))
        } else {
            None
        };
        let inner_w = (w - 2 * padx).max(e.cw * 8);
        let cols = if e.key.wrap_code {
            (inner_w / e.cw).max(8) as usize
        } else {
            usize::MAX
        };
        let box_idx = self.ops.len();
        self.ops.push(Op::Line {
            x0: 0,
            y0: 0,
            x1: 0,
            y1: 0,
            role: Role::Fg,
            scroll: false,
        });
        let body_top = y + hh;
        let mut cy = body_top + pady;
        let tokrole = |k: TokenKind| {
            if k == TokenKind::Text {
                Role::Fg
            } else {
                Role::Token(k)
            }
        };
        self.scroll = !e.key.wrap_code;
        for (li, line) in lines.iter().enumerate() {
            if li > 0 {
                self.push_plain("\n");
            }
            // Characters with their token kinds, tabs expanded.
            let mut chars: Vec<(char, TokenKind)> = Vec::with_capacity(line.len());
            for (ci, ch) in line.chars().enumerate() {
                let k = kinds
                    .as_ref()
                    .and_then(|k| k.get(li))
                    .and_then(|k| k.get(ci))
                    .copied()
                    .unwrap_or(TokenKind::Text);
                if ch == '\t' {
                    for _ in 0..4 {
                        chars.push((' ', k));
                    }
                } else if ch != '\r' {
                    chars.push((ch, k));
                }
            }
            if chars.is_empty() {
                let at = self.n;
                self.leaves.push(Leaf {
                    x: x + padx,
                    y: cy,
                    w: 0,
                    h: e.mlh,
                    start: at,
                    end: at,
                    runs: Vec::new(),
                    base: (e.mlh - e.th[4]) / 2 + e.asc[4],
                    base_face: Face::Mono,
                    scroll: self.scroll,
                    draw: true,
                    heading: 0,
                });
                cy += e.mlh;
                continue;
            }
            for chunk in chars.chunks(cols.min(chars.len().max(1))) {
                let s: String = chunk.iter().map(|c| c.0).collect();
                let start = self.push_plain(&s);
                let mut runs: Vec<Run> = Vec::new();
                for (i, (c, k)) in chunk.iter().enumerate() {
                    match runs.last_mut() {
                        Some(r) if r.style.role == tokrole(*k) => {
                            r.text.push(*c);
                            r.c1 = i + 1;
                            r.w += e.cw;
                        }
                        _ => runs.push(Run {
                            c0: i,
                            c1: i + 1,
                            x: i as i32 * e.cw,
                            w: e.cw,
                            text: c.to_string(),
                            style: RunStyle {
                                face: Face::Mono,
                                role: tokrole(*k),
                                bg: None,
                                strike: false,
                                underline: false,
                                link: None,
                            },
                        }),
                    }
                }
                let lw = chunk.len() as i32 * e.cw;
                self.leaves.push(Leaf {
                    x: x + padx,
                    y: cy,
                    w: lw,
                    h: e.mlh,
                    start,
                    end: start + chunk.len(),
                    runs,
                    base: (e.mlh - e.th[4]) / 2 + e.asc[4],
                    base_face: Face::Mono,
                    scroll: self.scroll,
                    draw: true,
                    heading: 0,
                });
                self.content_w = self.content_w.max(x + padx + lw + padx);
                cy += e.mlh;
            }
        }
        self.scroll = false;
        cy += pady;
        if total_lines > lines.len() {
            let more = total_lines - lines.len();
            let n = more.min(MORE_STEP);
            cy = self.more_button(
                &format!("Show {} more line{}", n, if n == 1 { "" } else { "s" }),
                x + padx,
                cy,
            ) + pady;
        }
        let boxr = Rect::new(x, y, x + w, cy);
        self.ops[box_idx] = Op::Fill {
            r: boxr,
            role: Role::CodeBg,
            radius: r,
            scroll: false,
        };
        if header {
            let hr = Rect::new(x, y, x + w, y + hh);
            self.ops.push(Op::Fill {
                r: hr,
                role: Role::CodeHead,
                radius: r,
                scroll: false,
            });
            self.ops.push(Op::Fill {
                r: Rect::new(x, y + hh / 2, x + w, y + hh),
                role: Role::CodeHead,
                radius: 0,
                scroll: false,
            });
            self.ops.push(Op::Line {
                x0: x,
                y0: y + hh,
                x1: x + w,
                y1: y + hh,
                role: Role::Border,
                scroll: false,
            });
            let label = match (lang.is_empty(), path) {
                (true, None) => "text".to_string(),
                (true, Some(p)) => p.to_string(),
                (false, None) => lang.to_string(),
                (false, Some(p)) => format!("{lang}  \u{b7}  {p}"),
            };
            // Buttons from the right.
            let compact_btn = w < 300;
            let mut specs: Vec<(Action, &str, &'static str, String)> =
                vec![(Action::Copy, "Copy", "copy", "Copy code".into())];
            if e.key.actions & 1 != 0 {
                specs.push((
                    Action::Insert,
                    "Insert",
                    "corner-down-left",
                    "Insert at cursor".into(),
                ));
            }
            if e.key.actions & 2 != 0
                && let Some(p) = path
            {
                specs.push((Action::Apply, "Apply", "file-pen", format!("Apply to {p}")));
            }
            let bh = hh - 6;
            let mut rx = x + w - 4;
            let mut btns = Vec::new();
            for (act, lbl, icon, tip) in specs.into_iter().rev() {
                let tw = e.width_of(self.m, lbl, Face::Ui);
                let bw = 6 + 12 + if compact_btn { 0 } else { 4 + tw } + 6;
                let br = Rect::new(rx - bw, y + 3, rx, y + 3 + bh);
                btns.push(Button {
                    r: br,
                    label: lbl.to_string(),
                    icon: Some(icon),
                    action: act,
                    tip,
                });
                rx -= bw + 2;
            }
            let avail = (rx - (x + padx)).max(20);
            let shown_label =
                crate::graphics::fit_text(self.m, &label, avail, e.fonts.get(Face::Ui));
            self.ops.push(Op::Text {
                x: x + padx,
                y: y + (hh - e.th[0]) / 2,
                text: shown_label,
                face: Face::Ui,
                role: Role::Muted,
            });
            self.buttons.extend(btns);
            self.ops.push(Op::Frame {
                r: boxr,
                role: Role::Border,
                radius: r,
                scroll: false,
            });
        } else {
            self.ops.push(Op::Frame {
                r: boxr,
                role: Role::Border,
                radius: r,
                scroll: false,
            });
        }
        cy
    }

    fn row(&mut self, r: &RowSpec, x: i32, y: i32, w: i32) -> i32 {
        let e = self.e;
        if r.tag != 0 || !r.tip.is_empty() {
            self.row = Some((r.tag, r.tip.clone()));
        }
        if r.text.is_empty() {
            let h = r.spacer.max(2);
            if let Some(bg) = r.bg {
                self.ops.push(Op::Bleed {
                    y0: y,
                    y1: y + h,
                    role: Role::Abs(bg),
                });
            }
            return y + h;
        }
        let face = if r.mono {
            if r.bold { Face::MonoBold } else { Face::Mono }
        } else if r.bold && r.italic {
            Face::BoldItalic
        } else if r.bold {
            Face::Bold
        } else if r.italic {
            Face::Italic
        } else {
            Face::Ui
        };
        let role = r.fg.map_or(Role::Fg, Role::Abs);
        let spans = [Span {
            text: r.text.clone(),
            ..Default::default()
        }];
        let top = y + 1;
        let end = self.inline(&spans, face, role, x, top, w, true, Align::Left, 0);
        let h = end + 1 - y;
        if let Some(bg) = r.bg {
            self.ops.insert(
                0,
                Op::Bleed {
                    y0: y,
                    y1: y + h,
                    role: Role::Abs(bg),
                },
            );
        }
        if let Some((kind, color)) = r.glyph {
            self.ops.push(Op::Glyph {
                y: y + 1 + e.line_h(face) / 2,
                kind,
                color,
            });
        }
        h
    }
}

fn e_small(e: &Env) -> i32 {
    if e.cell {
        0
    } else if e.key.compact {
        2
    } else {
        3
    }
}
