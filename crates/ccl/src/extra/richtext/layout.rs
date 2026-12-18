//! Lays a document out for a width: lines of segments with positions, the
//! plain text they spell, table borders.  Pure geometry on `TextMetrics`,
//! so it runs headless in tests.

use std::rc::Rc;

use crate::graphics::{Image, TextMetrics};
use crate::types::*;

use super::model::*;

/// Pixels of `twips` at 96 dpi (15 twips a pixel) and `zoom` percent.
fn px(twips: i32, zoom: i32) -> i32 {
    let v = twips as i64 * zoom as i64;
    ((v.abs() + 750) / 1500) as i32 * if v < 0 { -1 } else { 1 }
}

const CELL_PAD: i32 = 4;
const PAD: i32 = 6;

/// The settings a layout depends on.
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutKey {
    pub width: i32,
    pub zoom: i32,
    pub font: String,
    pub pt: i32,
    pub wrap: bool,
}

/// A piece of a line: a word with the space after it, a tab, a break, or a picture.
#[derive(Clone)]
pub struct Seg {
    pub x: i32,
    pub w: i32,
    pub text: String,
    pub font: Rc<Font>,
    pub color: Option<Rgb>,
    pub back: Option<Rgb>,
    pub link: Option<Rc<str>>,
    /// Characters before it in the plain text.
    pub start: usize,
    pub n: usize,
    /// Pixels up (negative) or down from the line's bottom-aligned place.
    pub dy: i32,
    pub pic: Option<(Rc<Picture>, Option<Rc<Image>>)>,
    /// Height of the text (or the picture).
    pub h: i32,
}

#[derive(Clone)]
pub struct Line {
    pub y: i32,
    pub h: i32,
    pub segs: Vec<Seg>,
    /// Where the column of this paragraph begins and ends.
    pub col: (i32, i32),
    pub start: usize,
    pub end: usize,
    pub marker: Option<(i32, String, Rc<Font>)>,
    /// The first line of its paragraph.
    pub first: bool,
}

pub struct Laid {
    pub key: LayoutKey,
    pub lines: Vec<Line>,
    /// Table cell borders.
    pub rects: Vec<Rect>,
    pub plain: String,
    pub height: i32,
}

pub struct Layouter<'a> {
    m: &'a dyn TextMetrics,
    key: LayoutKey,
    base: Font,
    fonts: Vec<(Font, Rc<Font>)>,
    lines: Vec<Line>,
    rects: Vec<Rect>,
    plain: String,
    off: usize,
    counts: Vec<(ListKind, u8, usize)>,
    images: &'a mut dyn FnMut(&Rc<Picture>) -> Option<Rc<Image>>,
}

impl<'a> Layouter<'a> {
    pub fn new(
        m: &'a dyn TextMetrics,
        key: LayoutKey,
        images: &'a mut dyn FnMut(&Rc<Picture>) -> Option<Rc<Image>>,
    ) -> Layouter<'a> {
        let base = Font {
            name: key.font.clone(),
            size: key.pt,
            color: Color::DEFAULT,
            style: EnumSet::empty(),
        };
        Layouter {
            m,
            key,
            base,
            fonts: Vec::new(),
            lines: Vec::new(),
            rects: Vec::new(),
            plain: String::new(),
            off: 0,
            counts: Vec::new(),
            images,
        }
    }

    pub fn run(mut self, doc: &RtfDoc) -> Laid {
        let w = self.key.width;
        let mut y = PAD;
        let n = doc.blocks.len();
        for (i, b) in doc.blocks.iter().enumerate() {
            let sep = if i + 1 < n { '\n' } else { '\0' };
            match b {
                Block::Para(p) => y = self.para(p, PAD, w - 2 * PAD, y, sep),
                Block::Table(t) => y = self.table(t, PAD, w - 2 * PAD, y, sep),
            }
        }
        Laid {
            key: self.key,
            lines: self.lines,
            rects: self.rects,
            plain: self.plain,
            height: y + PAD,
        }
    }

    fn font_for(&mut self, s: &CharStyle) -> (Rc<Font>, i32) {
        let mut f = self.base.clone();
        if let Some(n) = &s.font {
            f.name = n.clone();
        }
        let mut size = if s.size > 0.0 {
            s.size * self.key.zoom as f32 / 100.0
        } else {
            self.key.pt as f32 * self.key.zoom as f32 / 100.0
        };
        let mut dy = 0;
        if s.script != 0 {
            size *= 0.65;
        }
        f.size = size.round().max(1.0) as i32;
        let mut st = Vec::new();
        for (on, v) in [
            (s.bold, FontStyle::Bold),
            (s.italic, FontStyle::Italic),
            (s.underline || s.link.is_some(), FontStyle::Underline),
            (s.strike, FontStyle::StrikeOut),
        ] {
            if on {
                st.push(v);
            }
        }
        f.style = EnumSet::of(&st);
        if s.script != 0 {
            let h = self.m.text_height(&f);
            dy = if s.script > 0 { -h / 3 } else { h / 5 };
        }
        if let Some((_, rc)) = self.fonts.iter().find(|(k, _)| *k == f) {
            return (rc.clone(), dy);
        }
        let rc = Rc::new(f.clone());
        self.fonts.push((f, rc.clone()));
        (rc, dy)
    }

    fn base_font(&mut self) -> Rc<Font> {
        self.font_for(&CharStyle::default()).0
    }

    /// Lays out one paragraph in the column `x0..x0 + w` from `y`; the
    /// plain text gets `sep` after it (`\0`: nothing).  Returns the new y.
    fn para(&mut self, p: &Para, x0: i32, w: i32, y: i32, sep: char) -> i32 {
        let z = self.key.zoom;
        let f = &p.fmt;
        let mut y = y + px(f.before, z);
        let right = x0 + w - px(f.right, z).min(w / 2);
        let left = x0 + px(f.left, z).clamp(0, w / 2);
        let mut first_x = (x0 + px(f.left + f.first, z)).max(x0);
        let mut text_left = left;
        let mut marker: Option<(i32, String, Rc<Font>)> = None;
        if f.list.is_none() {
            self.counts.clear();
        }
        if let Some(l) = &f.list {
            let mf = self.base_font();
            let n = match self.counts.last_mut() {
                Some((k, lv, n)) if *k == l.kind && *lv == l.level => {
                    *n += 1;
                    *n
                }
                _ => {
                    self.counts.push((l.kind, l.level, 1));
                    1
                }
            };
            let mut text = l.marker.clone().unwrap_or_else(|| list_marker(l.kind, n));
            if text.is_empty() {
                text = "\u{2022}".into();
            }
            let mw = self.m.text_width(&text, &mf);
            let gap = px(360, z).max(mw + 6);
            if f.first < 0 {
                // Hanging: the marker in the margin, the text at the left indent.
                let mx = first_x;
                text_left = text_left.max(mx + mw + 6).max(left);
                first_x = text_left;
                marker = Some((mx, text, mf));
            } else {
                let mx = left + px(f.first, z);
                text_left = left + gap + px(f.first, z);
                first_x = text_left;
                marker = Some((mx, text, mf));
            }
        }
        let first_x = first_x.min(right - 10);
        let mut b = LineBuilder {
            cur: Vec::new(),
            x: first_x,
            left_x: first_x,
            y,
            marker,
            started: false,
        };
        let wrap = self.key.wrap;
        let mut tokens: Vec<(Token, usize)> = Vec::new();
        for (ri, r) in p.runs.iter().enumerate() {
            if let Some(pic) = &r.picture {
                tokens.push((Token::Pic(pic.clone()), ri));
                continue;
            }
            tokenize(&r.text, |t| tokens.push((t, ri)));
        }
        for (tok, ri) in tokens {
            let style = &p.runs[ri].style;
            if style.hidden {
                continue;
            }
            let (font, dy) = self.font_for(style);
            match tok {
                Token::Break => {
                    let seg = self.seg("\n", &font, style, dy, b.x, 0);
                    b.cur.push(seg);
                    y = self.finish_line(&mut b, p, text_left, right, false, (x0, x0 + w));
                }
                Token::Tab => {
                    let stop = self.next_tab(f, b.x - x0, x0);
                    let tw = (stop - b.x).max(4);
                    if b.x + tw > right && !b.cur.is_empty() && wrap {
                        y = self.finish_line(&mut b, p, text_left, right, false, (x0, x0 + w));
                        b.x = text_left;
                    }
                    let seg = self.seg("\t", &font, style, dy, b.x, tw);
                    b.x += tw;
                    b.cur.push(seg);
                }
                Token::Word(word) => {
                    let trimmed = word.trim_end_matches(' ');
                    let full = self.m.text_width(&word, &font);
                    let tw = if trimmed.len() == word.len() {
                        full
                    } else {
                        self.m.text_width(trimmed, &font)
                    };
                    if wrap && b.x + tw > right && !b.cur.is_empty() {
                        y = self.finish_line(&mut b, p, text_left, right, false, (x0, x0 + w));
                    }
                    if wrap && b.x + tw > right {
                        // A word wider than the column: broken between characters.
                        let mut rest: &str = &word;
                        while !rest.is_empty() {
                            let mut n = 0;
                            let mut acc = 0;
                            for (bi, ch) in rest.char_indices() {
                                let cw = self.m.text_width(&rest[bi..bi + ch.len_utf8()], &font);
                                if acc + cw > right - b.x && n > 0 {
                                    break;
                                }
                                acc += cw;
                                n = bi + ch.len_utf8();
                            }
                            let (piece, tail) =
                                rest.split_at(n.max(rest.chars().next().map_or(0, char::len_utf8)));
                            let pw = self.m.text_width(piece, &font);
                            let seg = self.seg(piece, &font, style, dy, b.x, pw);
                            b.x += pw;
                            b.cur.push(seg);
                            rest = tail;
                            if !rest.is_empty() {
                                y = self.finish_line(
                                    &mut b,
                                    p,
                                    text_left,
                                    right,
                                    false,
                                    (x0, x0 + w),
                                );
                            }
                        }
                    } else {
                        let seg = self.seg(&word, &font, style, dy, b.x, full);
                        b.x += full;
                        b.cur.push(seg);
                    }
                }
                Token::Pic(pic) => {
                    let img = (self.images)(&pic);
                    let z = self.key.zoom;
                    let (mut pw, mut ph) = match (&img, pic.width, pic.height) {
                        (_, w, h) if w > 0 && h > 0 => (px(w, z), px(h, z)),
                        (Some(i), w, _) if w > 0 => (
                            px(w, z),
                            (px(w, z) as i64 * i.height as i64 / (i.width.max(1)) as i64) as i32,
                        ),
                        (Some(i), _, _) => (i.width * z / 100, i.height * z / 100),
                        _ => (120 * z / 100, 40 * z / 100),
                    };
                    let avail = (right - text_left).max(20);
                    if pw > avail {
                        ph = (ph as i64 * avail as i64 / pw.max(1) as i64) as i32;
                        pw = avail;
                    }
                    if wrap && b.x + pw > right && !b.cur.is_empty() {
                        y = self.finish_line(&mut b, p, text_left, right, false, (x0, x0 + w));
                    }
                    let mut seg = self.seg("\u{fffc}", &font, style, 0, b.x, pw);
                    seg.pic = Some((pic, img));
                    seg.h = ph.max(1);
                    b.x += pw;
                    b.cur.push(seg);
                }
            }
        }
        // The last line (an empty paragraph is one line, as tall as its font).
        let sep_px = px(f.after, z);
        let last_font = p
            .runs
            .last()
            .map(|r| self.font_for(&r.style).0)
            .unwrap_or_else(|| self.base_font());
        if !b.cur.is_empty() || !b.started || b.marker.is_some() {
            if b.cur.is_empty() {
                let h = self.m.text_height(&last_font);
                let mut e = Seg {
                    x: b.x,
                    w: 0,
                    text: String::new(),
                    font: last_font,
                    color: None,
                    back: None,
                    link: None,
                    start: self.off,
                    n: 0,
                    dy: 0,
                    pic: None,
                    h,
                };
                e.h = h;
                b.cur.push(e);
            }
            y = self.finish_line(&mut b, p, text_left, right, true, (x0, x0 + w));
        }
        if sep != '\0' {
            self.plain.push(sep);
            self.off += 1;
        }
        y + sep_px
    }

    fn next_tab(&self, f: &ParaFormat, rel: i32, _x0: i32) -> i32 {
        let z = self.key.zoom;
        for t in &f.tabs {
            if px(*t, z) > rel + 1 {
                return _x0 + px(*t, z);
            }
        }
        let step = px(720, z).max(8);
        _x0 + (rel / step + 1) * step
    }

    fn seg(
        &mut self,
        text: &str,
        font: &Rc<Font>,
        style: &CharStyle,
        dy: i32,
        x: i32,
        w: i32,
    ) -> Seg {
        let n = text.chars().count();
        Seg {
            x,
            w,
            text: text.to_string(),
            font: font.clone(),
            color: if style.link.is_some() {
                None
            } else {
                style.color
            },
            back: style.back,
            link: style.link.clone(),
            start: 0,
            n,
            dy,
            pic: None,
            h: self.m.text_height(font),
        }
    }

    /// Closes the line being built: aligns, positions, records.
    fn finish_line(
        &mut self,
        b: &mut LineBuilder,
        p: &Para,
        text_left: i32,
        right: i32,
        last: bool,
        col: (i32, i32),
    ) -> i32 {
        let mut segs = std::mem::take(&mut b.cur);
        let mut h = segs.iter().map(|s| s.h).max().unwrap_or(1).max(1);
        if p.fmt.line > 0.0 && (p.fmt.line - 1.0).abs() > 0.01 {
            h = (h as f32 * p.fmt.line).round() as i32;
        }
        let used_right = segs.last().map_or(b.left_x, |s| s.x + s.w);
        let used_trim = used_right
            - segs.last().map_or(0, |s| {
                if s.text.ends_with(' ') && s.pic.is_none() {
                    self.m.text_width(" ", &s.font)
                } else {
                    0
                }
            });
        let avail = right - b.left_x;
        let used = used_trim - b.left_x;
        let slack = (avail - used).max(0);
        let ends_with_break = segs.last().is_some_and(|s| s.text == "\n");
        match p.fmt.align {
            TextAlign::Center => {
                for s in &mut segs {
                    s.x += slack / 2;
                }
            }
            TextAlign::Right => {
                for s in &mut segs {
                    s.x += slack;
                }
            }
            TextAlign::Justify if !last && !ends_with_break && slack > 0 => {
                let gaps = segs
                    .iter()
                    .take(segs.len().saturating_sub(1))
                    .filter(|s| s.text.ends_with(' '))
                    .count();
                if gaps > 0 {
                    let mut k = 0;
                    let n = segs.len();
                    for (i, s) in segs.iter_mut().enumerate() {
                        s.x += (slack * k) / gaps as i32;
                        if i + 1 < n && s.text.ends_with(' ') {
                            k += 1;
                        }
                    }
                }
            }
            _ => {}
        }
        // The plain text and offsets.
        let start = self.off;
        for s in &mut segs {
            s.start = self.off;
            self.off += s.n;
            self.plain.push_str(&s.text);
        }
        let end = self.off;
        let y = b.y;
        let marker = b.marker.take();
        self.lines.push(Line {
            y,
            h,
            segs,
            col,
            start,
            end,
            marker,
            first: !b.started,
        });
        b.started = true;
        b.y += h;
        b.x = text_left;
        b.left_x = text_left;
        b.y
    }

    fn table(&mut self, t: &Table, x0: i32, w: i32, y: i32, sep: char) -> i32 {
        let z = self.key.zoom;
        let total: i32 = t
            .rows
            .iter()
            .map(|r| r.cells.last().map_or(0, |c| px(c.right, z)))
            .max()
            .unwrap_or(0);
        let scale = if total > w && total > 0 {
            w as f32 / total as f32
        } else {
            1.0
        };
        let sc = |v: i32| (px(v, z) as f32 * scale).round() as i32;
        let mut y = y;
        let nrows = t.rows.len();
        for (ri, row) in t.rows.iter().enumerate() {
            let y0 = y;
            let mut prev = 0;
            let mut row_h = 0;
            let n = row.cells.len();
            let mut cell_rects = Vec::new();
            for (ci, c) in row.cells.iter().enumerate() {
                let right = sc(c.right).max(prev + 8);
                let (cx0, cx1) = (x0 + prev, x0 + right);
                let inner_w = (cx1 - cx0 - 2 * CELL_PAD).max(10);
                let mut cy = y0 + CELL_PAD;
                let np = c.paras.len();
                for (pi, p) in c.paras.iter().enumerate() {
                    let sp = if pi + 1 < np {
                        ' '
                    } else if ci + 1 < n {
                        '\t'
                    } else if ri + 1 < nrows || sep != '\0' {
                        '\n'
                    } else {
                        '\0'
                    };
                    cy = self.para(p, cx0 + CELL_PAD, inner_w, cy, sp);
                }
                if c.paras.is_empty() {
                    let sp = if ci + 1 < n {
                        '\t'
                    } else if ri + 1 < nrows || sep != '\0' {
                        '\n'
                    } else {
                        '\0'
                    };
                    if sp != '\0' {
                        self.plain.push(sp);
                        self.off += 1;
                    }
                    cy += self.m.text_height(&self.base);
                }
                row_h = row_h.max(cy + CELL_PAD - y0);
                cell_rects.push((cx0, cx1));
                prev = right;
            }
            if t.borders {
                for (a, b) in cell_rects {
                    self.rects.push(Rect::new(a, y0, b, y0 + row_h));
                }
            }
            y = y0 + row_h;
        }
        y + 4
    }
}

struct LineBuilder {
    cur: Vec<Seg>,
    x: i32,
    left_x: i32,
    y: i32,
    marker: Option<(i32, String, Rc<Font>)>,
    started: bool,
}

enum Token {
    Word(String),
    Tab,
    Break,
    Pic(Rc<Picture>),
}

/// Words with the spaces that follow them, tabs, and breaks.
fn tokenize(text: &str, mut push: impl FnMut(Token)) {
    let mut cur = String::new();
    let mut in_space = false;
    for ch in text.chars() {
        match ch {
            '\t' | '\n' => {
                if !cur.is_empty() {
                    push(Token::Word(std::mem::take(&mut cur)));
                }
                in_space = false;
                push(if ch == '\t' { Token::Tab } else { Token::Break });
            }
            ' ' => {
                cur.push(' ');
                in_space = true;
            }
            _ => {
                if in_space {
                    push(Token::Word(std::mem::take(&mut cur)));
                    in_space = false;
                }
                cur.push(ch);
            }
        }
    }
    if !cur.is_empty() {
        push(Token::Word(cur));
    }
}
