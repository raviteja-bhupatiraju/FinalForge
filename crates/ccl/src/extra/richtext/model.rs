//! The document model behind [`RichView`](super::RichView): paragraphs of
//! styled runs, tables and inline pictures, with the RTF reader and writer
//! converting to and from it.

use std::rc::Rc;

/// A color as red, green, blue.
pub type Rgb = (u8, u8, u8);

/// The character format of a run.  `None` / `0` mean "the control's".
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CharStyle {
    pub font: Option<String>,
    /// Points; 0: the control's size.
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    /// 1: superscript, -1: subscript.
    pub script: i8,
    pub color: Option<Rgb>,
    /// `\highlight`.
    pub back: Option<Rgb>,
    /// The target of a hyperlink (a field `HYPERLINK`).
    pub link: Option<Rc<str>>,
    pub hidden: bool,
}

/// A picture of the document (`\pict`).
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub format: PicFormat,
    pub data: Vec<u8>,
    /// Display size in twips (0: the picture's own).
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PicFormat {
    Png,
    Jpeg,
    Bitmap,
    /// Metafiles (WMF, EMF, PICT) are not drawn: a placeholder shows.
    Metafile,
}

/// A piece of a paragraph: text (may hold `\t` and `\n`, a line break) or a picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub text: String,
    pub style: CharStyle,
    pub picture: Option<Rc<Picture>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListKind {
    #[default]
    Bullet,
    Decimal,
    LowerAlpha,
    UpperAlpha,
    LowerRoman,
    UpperRoman,
}

/// A paragraph's bullet or number.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListInfo {
    pub kind: ListKind,
    pub level: u8,
    /// The marker the file spelled out (`\listtext`, `\pntext`), else it is made from `kind`.
    pub marker: Option<String>,
}

/// A paragraph's format.  Lengths are twips (1/1440 inch).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParaFormat {
    pub align: TextAlign,
    pub left: i32,
    pub first: i32,
    pub right: i32,
    pub before: i32,
    pub after: i32,
    /// Line spacing as a multiple of single (0: single).
    pub line: f32,
    /// Left tab stops.
    pub tabs: Vec<i32>,
    pub list: Option<ListInfo>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Para {
    pub runs: Vec<Run>,
    pub fmt: ParaFormat,
}

impl Para {
    pub fn text(&self) -> String {
        self.runs
            .iter()
            .filter(|r| r.picture.is_none())
            .map(|r| r.text.as_str())
            .collect()
    }
    pub fn is_empty(&self) -> bool {
        self.runs
            .iter()
            .all(|r| r.text.is_empty() && r.picture.is_none())
    }
    /// Appends text in `style`, joining it to the last run when the style is the same.
    pub fn push_text(&mut self, text: &str, style: &CharStyle) {
        if text.is_empty() {
            return;
        }
        match self.runs.last_mut() {
            Some(r) if r.picture.is_none() && r.style == *style => r.text.push_str(text),
            _ => self.runs.push(Run {
                text: text.to_string(),
                style: style.clone(),
                picture: None,
            }),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    pub paras: Vec<Para>,
    /// The right edge of the cell in twips from the table's left.
    pub right: i32,
    /// Columns covered (merged cells).
    pub span: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub cells: Vec<Cell>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub rows: Vec<Row>,
    /// Whether the file drew borders (`\clbrdr*`).
    pub borders: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Para(Para),
    Table(Table),
}

/// A document.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RtfDoc {
    pub blocks: Vec<Block>,
}

impl RtfDoc {
    /// A document of plain text (a paragraph per line).
    pub fn from_plain(text: &str) -> RtfDoc {
        let style = CharStyle::default();
        let blocks = text
            .replace("\r\n", "\n")
            .split('\n')
            .map(|l| {
                let mut p = Para::default();
                p.push_text(l, &style);
                Block::Para(p)
            })
            .collect();
        RtfDoc { blocks }
    }

    /// The text without formatting: a line per paragraph, table cells apart by tabs.
    pub fn plain_text(&self) -> String {
        let mut out = String::new();
        for (i, b) in self.blocks.iter().enumerate() {
            if i > 0 {
                out.push('\n');
            }
            match b {
                Block::Para(p) => out.push_str(&p.text()),
                Block::Table(t) => {
                    for (ri, r) in t.rows.iter().enumerate() {
                        if ri > 0 {
                            out.push('\n');
                        }
                        let cells: Vec<String> = r
                            .cells
                            .iter()
                            .map(|c| c.paras.iter().map(Para::text).collect::<Vec<_>>().join(" "))
                            .collect();
                        out.push_str(&cells.join("\t"));
                    }
                }
            }
        }
        out
    }

    /// Every paragraph, tables' cell paragraphs included.
    pub fn paragraphs(&self) -> Vec<&Para> {
        let mut out = Vec::new();
        for b in &self.blocks {
            match b {
                Block::Para(p) => out.push(p),
                Block::Table(t) => out.extend(
                    t.rows
                        .iter()
                        .flat_map(|r| r.cells.iter().flat_map(|c| c.paras.iter())),
                ),
            }
        }
        out
    }

    /// The hyperlinks (text, target) in reading order.
    pub fn links(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for p in self.paragraphs() {
            let mut cur: Option<(String, Rc<str>)> = None;
            for r in &p.runs {
                match (&r.style.link, &mut cur) {
                    (Some(l), Some((t, c))) if **l == **c => t.push_str(&r.text),
                    (l, c) => {
                        if let Some((t, u)) = c.take() {
                            out.push((t, u.to_string()));
                        }
                        if let Some(l) = l {
                            *c = Some((r.text.clone(), l.clone()));
                        }
                    }
                }
            }
            if let Some((t, u)) = cur {
                out.push((t, u.to_string()));
            }
        }
        out
    }
}

/// The marker of the `n`th (from 1) paragraph of a list.
pub fn list_marker(kind: ListKind, n: usize) -> String {
    let n = n.max(1);
    let letter = |up: bool| {
        let mut s = String::new();
        let mut k = n - 1;
        loop {
            let c = (b'a' + (k % 26) as u8) as char;
            s.insert(0, if up { c.to_ascii_uppercase() } else { c });
            if k < 26 {
                break;
            }
            k = k / 26 - 1;
        }
        s
    };
    match kind {
        ListKind::Bullet => "\u{2022}".into(),
        ListKind::Decimal => format!("{n}."),
        ListKind::LowerAlpha => format!("{})", letter(false)),
        ListKind::UpperAlpha => format!("{})", letter(true)),
        ListKind::LowerRoman => format!("{}.", roman(n, false)),
        ListKind::UpperRoman => format!("{}.", roman(n, true)),
    }
}

fn roman(mut n: usize, upper: bool) -> String {
    let mut out = String::new();
    for (v, r) in [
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
    ] {
        while n >= v {
            out.push_str(r);
            n -= v;
        }
    }
    if upper { out.to_uppercase() } else { out }
}
