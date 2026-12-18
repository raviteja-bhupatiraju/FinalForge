//! The RTF reader: RTF 1.x as WordPad, Word and the common converters write
//! it.  Groups and destinations, the font and color tables, character and
//! paragraph formatting, lists (`\listtext`, `\pntext`, `\pn`), tables
//! (`\trowd`, `\cell`, `\row`), hyperlink fields, pictures (PNG and JPEG
//! kept; metafiles become placeholders), `\u` with `\uc`, `\'hh` escapes for
//! Windows-1252 (and 1251 letters, and UTF-8 for `\ansicpg65001`) and the
//! special characters.  What it does not do: style sheets (formatting that
//! Word writes only in a style), list tables beyond the fallback text,
//! nested tables, headers and footers, fields other than hyperlinks (their
//! shown result is kept), right-to-left text.

use std::collections::HashMap;
use std::rc::Rc;

use super::model::*;

/// Whether `text` looks like RTF.
pub fn is_rtf(text: &str) -> bool {
    text.trim_start_matches('\u{feff}')
        .trim_start()
        .starts_with("{\\rtf")
}

/// Reads RTF from bytes: UTF-8 when valid, else one byte per character (Windows-1252).
pub fn parse_bytes(b: &[u8]) -> Result<RtfDoc, String> {
    match std::str::from_utf8(b) {
        Ok(s) => parse(s),
        Err(_) => parse(&b.iter().map(|&x| cp1252(x)).collect::<String>()),
    }
}

/// Reads RTF.  `Err` when the text is not RTF.
pub fn parse(rtf: &str) -> Result<RtfDoc, String> {
    if !is_rtf(rtf) {
        return Err("not RTF (no {\\rtf header)".into());
    }
    let mut p = Reader::new(rtf);
    p.run();
    Ok(p.finish())
}

/// Windows-1252 byte to character.
pub fn cp1252(b: u8) -> char {
    const HI: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    match b {
        0x80..=0x9f => HI[(b - 0x80) as usize],
        _ => b as char,
    }
}

fn cp1251(b: u8) -> char {
    match b {
        0xc0..=0xff => char::from_u32(0x410 + (b - 0xc0) as u32).unwrap_or('?'),
        0xa8 => 'Ё',
        0xb8 => 'ё',
        0x80..=0xbf => cp1252(b),
        _ => b as char,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Dest {
    Body,
    FontTable,
    ColorTable,
    Skip,
    FldInst,
    Pict,
    Marker,
    PnDef,
}

#[derive(Clone)]
struct Gs {
    ch: CharStyle,
    pp: ParaFormat,
    intbl: bool,
    uc: usize,
    dest: Dest,
    dest_open: bool,
    sl: i32,
    /// `\ls`: the paragraph is in a list (its marker is the `\listtext`).
    ls: bool,
    ilvl: u8,
}

#[derive(Default)]
struct PictBuf {
    hex: String,
    format: Option<PicFormat>,
    w: i32,
    h: i32,
    goal_w: i32,
    goal_h: i32,
    scale_x: i32,
    scale_y: i32,
}

/// Deepest group nesting kept; real documents nest a few dozen levels.
const MAX_GROUP_DEPTH: usize = 512;

struct Reader {
    c: Vec<char>,
    i: usize,
    gs: Gs,
    stack: Vec<Gs>,
    /// Open braces beyond `MAX_GROUP_DEPTH` (not pushed; CTRLS-20).
    overflow: usize,
    fonts: HashMap<i32, String>,
    colors: Vec<Option<Rgb>>,
    rgb: (u8, u8, u8),
    rgb_set: bool,
    font_num: i32,
    font_buf: String,
    cur: Para,
    blocks: Vec<Block>,
    marker: Option<String>,
    marker_buf: String,
    field_inst: String,
    pending_link: Option<Rc<str>>,
    pict: PictBuf,
    skip: usize,
    high: Option<u16>,
    bytes: Vec<u8>,
    cpg: i32,
    pn_kind: Option<ListKind>,
    // tables
    row_def: Vec<(i32, u8)>,
    pend_merge: u8,
    in_cl_border: bool,
    borders: bool,
    cell_idx: usize,
    cur_cells: Vec<Cell>,
    cell_paras: Vec<Para>,
    rows: Vec<Row>,
}

/// Destinations that hold no document text.
const SKIP: &[&str] = &[
    "stylesheet",
    "info",
    "header",
    "headerl",
    "headerr",
    "headerf",
    "footer",
    "footerl",
    "footerr",
    "footerf",
    "footnote",
    "pgdsctbl",
    "generator",
    "themedata",
    "colorschememapping",
    "datastore",
    "latentstyles",
    "rsidtbl",
    "mmathpr",
    "xmlnstbl",
    "listtable",
    "listoverridetable",
    "revtbl",
    "userprops",
    "fchars",
    "lchars",
    "template",
    "nonshppict",
    "pnseclvl",
    "bkmkstart",
    "bkmkend",
    "objdata",
    "objclass",
    "objname",
    "nonesttables",
    "falt",
    "panose",
    "fname",
    "ftnsep",
    "ftnsepc",
    "aftnsep",
    "aftnsepc",
    "private",
    "filetbl",
    "protusertbl",
    "pnaiu",
    "pnaiud",
    "wgrffmtfilter",
    "xe",
    "tc",
    "txe",
    "rxe",
    "title",
    "subject",
    "author",
    "operator",
    "keywords",
    "comment",
    "doccomm",
    "company",
    "manager",
    "category",
    "hlinkbase",
    "buptim",
    "creatim",
    "revtim",
    "printim",
    "mmath",
    "shpinst",
];

impl Reader {
    fn new(s: &str) -> Reader {
        let gs = Gs {
            ch: CharStyle::default(),
            pp: ParaFormat::default(),
            intbl: false,
            uc: 1,
            dest: Dest::Body,
            dest_open: false,
            sl: 0,
            ls: false,
            ilvl: 0,
        };
        Reader {
            c: s.trim_start_matches('\u{feff}').chars().collect(),
            i: 0,
            gs,
            stack: Vec::new(),
            overflow: 0,
            fonts: HashMap::new(),
            colors: Vec::new(),
            rgb: (0, 0, 0),
            rgb_set: false,
            font_num: 0,
            font_buf: String::new(),
            cur: Para::default(),
            blocks: Vec::new(),
            marker: None,
            marker_buf: String::new(),
            field_inst: String::new(),
            pending_link: None,
            pict: PictBuf::default(),
            skip: 0,
            high: None,
            bytes: Vec::new(),
            cpg: 1252,
            pn_kind: None,
            row_def: Vec::new(),
            pend_merge: 0,
            in_cl_border: false,
            borders: false,
            cell_idx: 0,
            cur_cells: Vec::new(),
            cell_paras: Vec::new(),
            rows: Vec::new(),
        }
    }

    fn finish(mut self) -> RtfDoc {
        self.flush_bytes();
        if !self.cur.is_empty() {
            self.end_para(false);
        }
        self.flush_table();
        RtfDoc {
            blocks: self.blocks,
        }
    }

    fn peek(&self, k: usize) -> Option<char> {
        self.c.get(self.i + k).copied()
    }

    fn run(&mut self) {
        while self.i < self.c.len() {
            let ch = self.c[self.i];
            match ch {
                '{' => {
                    self.i += 1;
                    self.flush_bytes();
                    self.skip = 0;
                    if self.stack.len() >= MAX_GROUP_DEPTH {
                        self.overflow += 1;
                    } else {
                        self.stack.push(self.gs.clone());
                    }
                    self.gs.dest_open = false;
                    if self.peek(0) == Some('\\') && self.peek(1) == Some('*') {
                        self.i += 2;
                        self.ignorable();
                    }
                }
                '}' => {
                    self.i += 1;
                    self.flush_bytes();
                    self.skip = 0;
                    // The last paragraph has no `\par`: it ends with its format, before the group's is dropped.
                    if self.stack.len() == 1 && !self.cur.is_empty() {
                        self.end_para(false);
                    }
                    if self.overflow > 0 {
                        self.overflow -= 1;
                    } else {
                        self.close_group();
                    }
                }
                '\\' => self.control(),
                '\r' | '\n' => self.i += 1,
                _ => {
                    self.i += 1;
                    self.raw(ch);
                }
            }
        }
        // Unclosed groups at the end of a truncated file.
        while !self.stack.is_empty() {
            if self.stack.len() == 1 && !self.cur.is_empty() {
                self.end_para(false);
            }
            self.close_group();
        }
    }

    /// `{\*\word`: a destination to skip unless it is one that is read.
    fn ignorable(&mut self) {
        let mut j = self.i;
        if self.c.get(j) == Some(&'\\') {
            j += 1;
        }
        let name: String = self.c[j..]
            .iter()
            .take_while(|c| c.is_ascii_alphabetic())
            .collect();
        match name.as_str() {
            "shppict" | "fldinst" | "pn" | "listtext" | "pntext" | "pict" | "shpbyte" => {}
            _ => self.set_dest(Dest::Skip),
        }
    }

    fn set_dest(&mut self, d: Dest) {
        if self.gs.dest == Dest::Skip && d != Dest::Skip {
            return; // inside a skipped group everything stays skipped
        }
        self.gs.dest = d;
        self.gs.dest_open = true;
    }

    fn close_group(&mut self) {
        let closing = self.gs.clone();
        let Some(parent) = self.stack.pop() else {
            return;
        };
        self.gs = parent;
        if !closing.dest_open {
            return;
        }
        match closing.dest {
            Dest::Pict => self.end_pict(),
            Dest::Marker => {
                let m = std::mem::take(&mut self.marker_buf);
                let m = normalize_marker(&m);
                if !m.is_empty() {
                    self.marker = Some(m);
                }
            }
            Dest::FldInst => {
                let inst = std::mem::take(&mut self.field_inst);
                self.pending_link = hyperlink_target(&inst).map(Rc::from);
            }
            Dest::PnDef => {
                if let Some(k) = self.pn_kind.take() {
                    let l = self.gs.pp.list.get_or_insert_with(ListInfo::default);
                    l.kind = k;
                }
            }
            _ => {}
        }
    }

    // ---- text ----------------------------------------------------------------

    /// A character of the file (not a control).
    fn raw(&mut self, ch: char) {
        match self.gs.dest {
            Dest::Skip | Dest::PnDef => {}
            Dest::Pict => {
                if ch.is_ascii_hexdigit() {
                    self.pict.hex.push(ch);
                }
            }
            Dest::ColorTable => {
                if ch == ';' {
                    let c = if self.rgb_set { Some(self.rgb) } else { None };
                    self.colors.push(c);
                    self.rgb = (0, 0, 0);
                    self.rgb_set = false;
                }
            }
            Dest::FontTable => {
                if ch == ';' {
                    let name = self.font_buf.trim().to_string();
                    if !name.is_empty() {
                        self.fonts.insert(self.font_num, name);
                    }
                    self.font_buf.clear();
                } else {
                    self.font_buf.push(ch);
                }
            }
            _ => {
                if self.skip > 0 {
                    self.skip -= 1;
                    return;
                }
                self.flush_bytes();
                let mut b = [0u8; 4];
                self.emit(ch.encode_utf8(&mut b));
            }
        }
    }

    /// Text into whatever the current destination collects.
    fn emit(&mut self, s: &str) {
        match self.gs.dest {
            Dest::Body => {
                if self.gs.ch.hidden {
                    return;
                }
                let st = self.gs.ch.clone();
                self.cur.push_text(s, &st);
            }
            Dest::Marker => self.marker_buf.push_str(s),
            Dest::FldInst => self.field_inst.push_str(s),
            _ => {}
        }
    }

    fn flush_bytes(&mut self) {
        if self.bytes.is_empty() {
            return;
        }
        let b = std::mem::take(&mut self.bytes);
        let s: String = if self.cpg == 65001 {
            String::from_utf8_lossy(&b).into_owned()
        } else if self.cpg == 1251 {
            b.iter().map(|&x| cp1251(x)).collect()
        } else {
            b.iter().map(|&x| cp1252(x)).collect()
        };
        self.emit(&s);
    }

    // ---- control words -------------------------------------------------------

    fn control(&mut self) {
        self.i += 1;
        let Some(n) = self.peek(0) else { return };
        if !n.is_ascii_alphabetic() {
            self.i += 1;
            match n {
                '\'' => {
                    let hex: String = self.c[self.i..(self.i + 2).min(self.c.len())]
                        .iter()
                        .collect();
                    self.i = (self.i + 2).min(self.c.len());
                    if let Ok(v) = u8::from_str_radix(&hex, 16) {
                        if matches!(self.gs.dest, Dest::Skip | Dest::PnDef) {
                            return;
                        }
                        if self.skip > 0 {
                            self.skip -= 1;
                        } else if self.cpg == 65001 {
                            self.bytes.push(v);
                        } else {
                            self.bytes.push(v);
                            self.flush_bytes();
                        }
                    }
                }
                '\\' | '{' | '}' => self.raw_text_char(n),
                '~' => self.raw_text_char('\u{a0}'),
                '_' => self.raw_text_char('\u{2011}'),
                '-' | '|' | ':' => {}
                '\r' | '\n' => self.end_para(false),
                _ => {}
            }
            return;
        }
        let start = self.i;
        while self.i < self.c.len() && self.c[self.i].is_ascii_alphabetic() {
            self.i += 1;
        }
        let word: String = self.c[start..self.i].iter().collect();
        let ns = self.i;
        if self.peek(0) == Some('-') {
            self.i += 1;
        }
        while self.i < self.c.len() && self.c[self.i].is_ascii_digit() {
            self.i += 1;
        }
        let num: Option<i32> = if self.i > ns {
            self.c[ns..self.i].iter().collect::<String>().parse().ok()
        } else {
            None
        };
        if self.peek(0) == Some(' ') {
            self.i += 1;
        }
        self.word(&word, num);
    }

    /// A character that a control symbol stands for.
    fn raw_text_char(&mut self, ch: char) {
        match self.gs.dest {
            Dest::Skip | Dest::PnDef | Dest::Pict | Dest::ColorTable => {}
            Dest::FontTable => self.font_buf.push(ch),
            _ => {
                if self.skip > 0 {
                    self.skip -= 1;
                    return;
                }
                self.flush_bytes();
                let mut b = [0u8; 4];
                self.emit(ch.encode_utf8(&mut b));
            }
        }
    }

    fn word(&mut self, w: &str, num: Option<i32>) {
        let on = num != Some(0);
        let n = num.unwrap_or(0);
        // Destinations first.
        if SKIP.contains(&w) {
            self.set_dest(Dest::Skip);
            return;
        }
        if self.gs.dest == Dest::Skip {
            return;
        }
        match w {
            "fonttbl" => self.set_dest(Dest::FontTable),
            "colortbl" => {
                self.set_dest(Dest::ColorTable);
                self.colors.clear();
                self.rgb = (0, 0, 0);
                self.rgb_set = false;
            }
            "pict" => {
                self.pict = PictBuf {
                    scale_x: 100,
                    scale_y: 100,
                    ..Default::default()
                };
                self.set_dest(Dest::Pict);
            }
            "fldinst" => self.set_dest(Dest::FldInst),
            "field" => self.pending_link = None,
            "fldrslt" => self.gs.ch.link = self.pending_link.clone(),
            "listtext" | "pntext" => {
                self.marker_buf.clear();
                self.set_dest(Dest::Marker);
            }
            "pn" => {
                self.set_dest(Dest::PnDef);
            }
            "shppict" | "shp" | "result" | "object" => {}
            "ansicpg" => self.cpg = n,
            "ansi" => self.cpg = 1252,
            "utf8" => self.cpg = 65001,
            "uc" => self.gs.uc = n.max(0) as usize,
            "bin" => self.i = (self.i + n.max(0) as usize).min(self.c.len()),
            _ => {}
        }
        match self.gs.dest {
            Dest::FontTable => {
                if w == "f" {
                    self.font_num = n;
                    self.font_buf.clear();
                }
                return;
            }
            Dest::ColorTable => {
                match w {
                    "red" => (self.rgb.0, self.rgb_set) = (n.clamp(0, 255) as u8, true),
                    "green" => (self.rgb.1, self.rgb_set) = (n.clamp(0, 255) as u8, true),
                    "blue" => (self.rgb.2, self.rgb_set) = (n.clamp(0, 255) as u8, true),
                    _ => {}
                }
                return;
            }
            Dest::Pict => {
                match w {
                    "pngblip" => self.pict.format = Some(PicFormat::Png),
                    "jpegblip" => self.pict.format = Some(PicFormat::Jpeg),
                    "dibitmap" | "wbitmap" => self.pict.format = Some(PicFormat::Bitmap),
                    "emfblip" | "wmetafile" | "macpict" | "pmmetafile" => {
                        self.pict.format = Some(PicFormat::Metafile)
                    }
                    "picw" => self.pict.w = n,
                    "pich" => self.pict.h = n,
                    "picwgoal" => self.pict.goal_w = n,
                    "pichgoal" => self.pict.goal_h = n,
                    "picscalex" => self.pict.scale_x = n,
                    "picscaley" => self.pict.scale_y = n,
                    _ => {}
                }
                return;
            }
            Dest::PnDef => {
                match w {
                    "pnlvlblt" => self.pn_kind = Some(ListKind::Bullet),
                    "pndec" => self.pn_kind = Some(ListKind::Decimal),
                    "pnlcltr" => self.pn_kind = Some(ListKind::LowerAlpha),
                    "pnucltr" => self.pn_kind = Some(ListKind::UpperAlpha),
                    "pnlcrm" => self.pn_kind = Some(ListKind::LowerRoman),
                    "pnucrm" => self.pn_kind = Some(ListKind::UpperRoman),
                    _ => {}
                }
                return;
            }
            _ => {}
        }
        match w {
            // character format
            "plain" => {
                self.gs.ch = CharStyle {
                    link: self.gs.ch.link.clone(),
                    ..CharStyle::default()
                }
            }
            "b" => self.gs.ch.bold = on,
            "i" => self.gs.ch.italic = on,
            "ul" | "uld" | "uldb" | "ulw" | "ulth" | "uldash" | "uldashd" | "uldashdd"
            | "ulwave" | "ulhwave" | "ululdbwave" => self.gs.ch.underline = on,
            "ulnone" => self.gs.ch.underline = false,
            "strike" | "striked" => self.gs.ch.strike = on,
            "super" => self.gs.ch.script = if on { 1 } else { 0 },
            "sub" => self.gs.ch.script = if on { -1 } else { 0 },
            "nosupersub" => self.gs.ch.script = 0,
            "v" => self.gs.ch.hidden = on,
            "fs" => self.gs.ch.size = if n > 0 { n as f32 / 2.0 } else { 0.0 },
            "f" => self.gs.ch.font = self.fonts.get(&n).cloned(),
            "cf" => self.gs.ch.color = self.colors.get(n.max(0) as usize).copied().flatten(),
            "highlight" | "cb" | "chcbpat" => {
                self.gs.ch.back = self.colors.get(n.max(0) as usize).copied().flatten()
            }
            // paragraph format
            "pard" => {
                self.gs.pp = ParaFormat::default();
                self.gs.intbl = false;
                self.gs.ls = false;
                self.gs.ilvl = 0;
            }
            "ql" => self.gs.pp.align = TextAlign::Left,
            "qc" => self.gs.pp.align = TextAlign::Center,
            "qr" => self.gs.pp.align = TextAlign::Right,
            "qj" => self.gs.pp.align = TextAlign::Justify,
            "li" | "lin" => self.gs.pp.left = n,
            "ri" | "rin" => self.gs.pp.right = n,
            "fi" => self.gs.pp.first = n,
            "sb" => self.gs.pp.before = n.max(0),
            "sa" => self.gs.pp.after = n.max(0),
            "sl" => {
                self.gs.sl = n;
                self.gs.pp.line = 0.0;
            }
            "slmult" => {
                if on && self.gs.sl > 0 {
                    self.gs.pp.line = self.gs.sl as f32 / 240.0;
                }
            }
            "tx" => {
                if n > 0 && !self.gs.pp.tabs.contains(&n) {
                    self.gs.pp.tabs.push(n);
                    self.gs.pp.tabs.sort_unstable();
                }
            }
            "intbl" => self.gs.intbl = true,
            "ilvl" => self.gs.ilvl = n.clamp(0, 8) as u8,
            "ls" => self.gs.ls = n > 0,
            // tables
            "trowd" => {
                self.row_def.clear();
                self.cell_idx = 0;
                self.cur_cells.clear();
                self.pend_merge = 0;
                self.in_cl_border = false;
            }
            "clmgf" => self.pend_merge = 1,
            "clmrg" => self.pend_merge = 2,
            "clbrdrt" | "clbrdrl" | "clbrdrb" | "clbrdrr" => self.in_cl_border = true,
            "brdrs" | "brdrth" | "brdrdb" | "brdrdot" | "brdrdash" => {
                if self.in_cl_border {
                    self.borders = true;
                }
            }
            "cellx" => {
                self.row_def.push((n, self.pend_merge));
                self.pend_merge = 0;
                self.in_cl_border = false;
            }
            "cell" | "nestcell" => self.end_cell(),
            "row" | "nestrow" => self.end_row(),
            // breaks and special characters
            "par" | "sect" => self.end_para(false),
            "line" => self.text_char('\n'),
            "tab" => self.text_char('\t'),
            "emdash" => self.text_char('\u{2014}'),
            "endash" => self.text_char('\u{2013}'),
            "emspace" => self.text_char('\u{2003}'),
            "enspace" => self.text_char('\u{2002}'),
            "qmspace" => self.text_char('\u{2005}'),
            "bullet" => self.text_char('\u{2022}'),
            "lquote" => self.text_char('\u{2018}'),
            "rquote" => self.text_char('\u{2019}'),
            "ldblquote" => self.text_char('\u{201c}'),
            "rdblquote" => self.text_char('\u{201d}'),
            "zwj" => self.text_char('\u{200d}'),
            "zwnj" => self.text_char('\u{200c}'),
            "u" => self.unicode(n),
            _ => {}
        }
    }

    /// A character the file spells with a control word.
    fn text_char(&mut self, ch: char) {
        if matches!(self.gs.dest, Dest::Marker | Dest::Body) {
            self.flush_bytes();
            let mut b = [0u8; 4];
            self.emit(ch.encode_utf8(&mut b));
        }
    }

    fn unicode(&mut self, n: i32) {
        let u = if n < 0 { (n + 65536) as u32 } else { n as u32 };
        let skip = self.gs.uc;
        if matches!(self.gs.dest, Dest::Body | Dest::Marker | Dest::FldInst) {
            self.flush_bytes();
            let ch = match u {
                0xd800..=0xdbff => {
                    self.high = Some(u as u16);
                    None
                }
                0xdc00..=0xdfff => self
                    .high
                    .take()
                    .and_then(|h| char::decode_utf16([h, u as u16]).next()?.ok()),
                _ => char::from_u32(u),
            };
            if let Some(c) = ch {
                let mut b = [0u8; 4];
                self.emit(c.encode_utf8(&mut b));
            }
        }
        self.skip = skip;
    }

    // ---- paragraphs, tables, pictures -------------------------------------------

    fn end_para(&mut self, force_cell: bool) {
        self.flush_bytes();
        if self.gs.dest != Dest::Body {
            return;
        }
        let mut p = std::mem::take(&mut self.cur);
        p.fmt = self.gs.pp.clone();
        match (self.marker.take(), p.fmt.list.is_some()) {
            (Some(m), _) => {
                let l = p.fmt.list.get_or_insert_with(|| ListInfo {
                    kind: guess_kind(&m),
                    level: 0,
                    marker: None,
                });
                l.marker = Some(m);
            }
            (None, false) if self.gs.ls => p.fmt.list = Some(ListInfo::default()),
            _ => {}
        }
        if let Some(l) = p.fmt.list.as_mut() {
            l.level = self.gs.ilvl;
        }
        if force_cell || self.gs.intbl {
            self.cell_paras.push(p);
        } else {
            self.flush_table();
            self.blocks.push(Block::Para(p));
        }
    }

    fn end_cell(&mut self) {
        if !self.cur.is_empty() || self.cell_paras.is_empty() {
            self.end_para(true);
        }
        let (right, merge) = self
            .row_def
            .get(self.cell_idx)
            .copied()
            .unwrap_or_else(|| (self.cur_cells.last().map_or(0, |c| c.right) + 1440, 0));
        self.cell_idx += 1;
        let paras = std::mem::take(&mut self.cell_paras);
        match self.cur_cells.last_mut() {
            Some(prev) if merge == 2 => {
                prev.span += 1;
                prev.right = right;
            }
            _ => self.cur_cells.push(Cell {
                paras,
                right,
                span: 1,
            }),
        }
    }

    fn end_row(&mut self) {
        if !self.cell_paras.is_empty() || !self.cur.is_empty() {
            self.end_cell();
        }
        let cells = std::mem::take(&mut self.cur_cells);
        self.cell_idx = 0;
        if !cells.is_empty() {
            self.rows.push(Row { cells });
        }
    }

    fn flush_table(&mut self) {
        if !self.rows.is_empty() {
            let rows = std::mem::take(&mut self.rows);
            self.blocks.push(Block::Table(Table {
                rows,
                borders: self.borders,
            }));
            self.borders = false;
        }
    }

    fn end_pict(&mut self) {
        let pb = std::mem::take(&mut self.pict);
        let hex = pb.hex.as_bytes();
        let mut data = Vec::with_capacity(hex.len() / 2);
        for &[h, l] in hex.as_chunks::<2>().0 {
            let v =
                u8::from_str_radix(std::str::from_utf8(&[h, l]).unwrap_or("0"), 16).unwrap_or(0);
            data.push(v);
        }
        let mut format = pb.format.unwrap_or(PicFormat::Metafile);
        // Trust the bytes over the keyword.
        if data.starts_with(b"\x89PNG") {
            format = PicFormat::Png;
        } else if data.starts_with(&[0xff, 0xd8]) {
            format = PicFormat::Jpeg;
        }
        let (mut w, mut h) = (pb.goal_w, pb.goal_h);
        if w == 0 && pb.w > 0 {
            w = pb.w * 15;
        }
        if h == 0 && pb.h > 0 {
            h = pb.h * 15;
        }
        if pb.scale_x > 0 && pb.scale_x != 100 {
            w = w * pb.scale_x / 100;
        }
        if pb.scale_y > 0 && pb.scale_y != 100 {
            h = h * pb.scale_y / 100;
        }
        if data.is_empty() {
            return;
        }
        self.cur.runs.push(Run {
            text: String::new(),
            style: self.gs.ch.clone(),
            picture: Some(Rc::new(Picture {
                format,
                data,
                width: w,
                height: h,
            })),
        });
    }
}

fn guess_kind(m: &str) -> ListKind {
    let t = m.trim();
    let Some(c) = t.chars().next() else {
        return ListKind::Bullet;
    };
    if c.is_ascii_digit() {
        ListKind::Decimal
    } else if c.is_ascii_alphabetic()
        && t.chars().count() <= 4
        && (t.ends_with('.') || t.ends_with(')'))
    {
        let roman = t
            .trim_end_matches(['.', ')'])
            .chars()
            .all(|x| "ivxlcdm".contains(x));
        let upper_roman = t
            .trim_end_matches(['.', ')'])
            .chars()
            .all(|x| "IVXLCDM".contains(x));
        if t.chars().count() > 2 && roman {
            ListKind::LowerRoman
        } else if t.chars().count() > 2 && upper_roman {
            ListKind::UpperRoman
        } else if c.is_ascii_lowercase() {
            ListKind::LowerAlpha
        } else {
            ListKind::UpperAlpha
        }
    } else {
        ListKind::Bullet
    }
}

/// A list marker as it should be drawn: the Symbol and Wingdings bullets as Unicode.
fn normalize_marker(m: &str) -> String {
    let t = m
        .trim_matches(|c: char| c == '\t' || c == ' ' || c == '\u{a0}')
        .to_string();
    let mut chars = t.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return match c as u32 {
            0xb7 | 0xf0b7 => "\u{2022}".into(),
            0xa7 | 0xf0a7 => "\u{25aa}".into(),
            0xd8 | 0xf0d8 => "\u{27a2}".into(),
            0xfc | 0xf0fc => "\u{2713}".into(),
            0x6f => "\u{25e6}".into(), // `o` of Courier New
            0x2d => "\u{2013}".into(),
            _ => t,
        };
    }
    t
}

/// The target of a `HYPERLINK "url"` (or `\l "bookmark"`) field instruction.
pub(crate) fn hyperlink_target(inst: &str) -> Option<String> {
    let t = inst.trim();
    let rest = t
        .strip_prefix("HYPERLINK")
        .or_else(|| t.strip_prefix("hyperlink"))?
        .trim();
    let (local, rest) = match rest.strip_prefix("\\l") {
        Some(r) => (true, r.trim()),
        None => (false, rest),
    };
    let target = if let Some(q) = rest.strip_prefix('"') {
        q.split('"').next().unwrap_or("").to_string()
    } else {
        rest.split_whitespace().next().unwrap_or("").to_string()
    };
    if target.is_empty() {
        return None;
    }
    Some(if local { format!("#{target}") } else { target })
}
