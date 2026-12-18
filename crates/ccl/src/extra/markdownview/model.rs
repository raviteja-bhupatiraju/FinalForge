//! The markdown model of the view: a document is a list of top-level
//! blocks (each with its source range), parsed with `pulldown-cmark`.  A
//! streamed reply is re-parsed from the start of its last block only, so
//! the finished blocks keep their parsed form and their layout.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use pulldown_cmark::{
    Alignment, BlockQuoteKind, CodeBlockKind, Event, Options, Parser, Tag, TagEnd,
};

use crate::types::Color;

use super::layout::Laid;

/// How deep containers (quotes, lists) nest before they are flattened.
pub const MAX_DEPTH: usize = 12;

/// A run of inline text in one style.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<Rc<str>>,
    pub image: bool,
}

impl Span {
    fn same_style(&self, o: &Span) -> bool {
        self.bold == o.bold
            && self.italic == o.italic
            && self.strike == o.strike
            && self.code == o.code
            && self.link == o.link
            && self.image == o.image
    }
}

/// The plain text of `spans`.
pub fn spans_text(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

/// A GitHub-style alert (or a quote that starts with `Note:` ...).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alert {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

impl Alert {
    pub fn label(self) -> &'static str {
        match self {
            Alert::Note => "Note",
            Alert::Tip => "Tip",
            Alert::Important => "Important",
            Alert::Warning => "Warning",
            Alert::Caution => "Caution",
        }
    }
    /// The Lucide icon.
    pub fn icon(self) -> &'static str {
        match self {
            Alert::Note => "info",
            Alert::Tip => "lightbulb",
            Alert::Important => "message-square-warning",
            Alert::Warning => "triangle-alert",
            Alert::Caution => "octagon-alert",
        }
    }
    fn from_word(w: &str) -> Option<Alert> {
        Some(match w.to_ascii_lowercase().as_str() {
            "note" => Alert::Note,
            "tip" => Alert::Tip,
            "important" => Alert::Important,
            "warning" => Alert::Warning,
            "caution" => Alert::Caution,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub task: Option<bool>,
    pub kids: Vec<Block>,
}

/// The glyph in the gutter of a [`RowSpec`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowGlyph {
    Dot,
    Diamond,
    Ring,
    Square,
    Run,
    Char(char),
}

/// A line of the host's own (a header, a tool call card, an error): text
/// in a tinted band with an optional glyph in the gutter.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RowSpec {
    pub text: String,
    pub bg: Option<Color>,
    pub fg: Option<Color>,
    pub bold: bool,
    pub italic: bool,
    pub mono: bool,
    pub glyph: Option<(RowGlyph, Color)>,
    /// What a click on the row means to the host (0: nothing).
    pub tag: u64,
    pub tip: String,
    /// A blank row of this height (px at 100 %) when `text` is empty.
    pub spacer: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Para(Vec<Span>),
    Heading(u8, Vec<Span>),
    Code {
        lang: String,
        path: Option<String>,
        text: String,
    },
    Rule,
    Quote {
        alert: Option<Alert>,
        kids: Vec<Block>,
    },
    List {
        start: Option<u64>,
        items: Vec<Item>,
    },
    Table {
        align: Vec<Align>,
        head: Vec<Vec<Span>>,
        rows: Vec<Vec<Vec<Span>>>,
    },
    Html(String),
    Footnote(String, Vec<Block>),
    Row(RowSpec),
}

enum Frame {
    Quote {
        alert: Option<Alert>,
        kids: Vec<Block>,
    },
    Item {
        task: Option<bool>,
        kids: Vec<Block>,
    },
    List {
        start: Option<u64>,
        items: Vec<Item>,
    },
    Foot {
        name: String,
        kids: Vec<Block>,
    },
}

struct TableB {
    align: Vec<Align>,
    head: Vec<Vec<Span>>,
    rows: Vec<Vec<Vec<Span>>>,
    cur: Vec<Vec<Span>>,
    in_head: bool,
}

struct Builder {
    root: Vec<(Block, Range<usize>)>,
    stack: Vec<Frame>,
    skipped: Vec<bool>,
    spans: Vec<Span>,
    bold: u32,
    italic: u32,
    strike: u32,
    links: Vec<Rc<str>>,
    heading: Option<u8>,
    code: Option<(String, Option<String>, String)>,
    html: Option<String>,
    table: Option<TableB>,
    image: Option<(usize, Rc<str>)>,
    top_start: Option<usize>,
}

impl Builder {
    fn push_text(&mut self, text: &str, code: bool) {
        if text.is_empty() {
            return;
        }
        let s = Span {
            text: text.to_string(),
            bold: self.bold > 0,
            italic: self.italic > 0,
            strike: self.strike > 0,
            code,
            link: self.links.last().cloned(),
            image: false,
        };
        match self.spans.last_mut() {
            Some(l) if l.same_style(&s) => l.text.push_str(&s.text),
            _ => self.spans.push(s),
        }
    }

    fn take_spans(&mut self) -> Vec<Span> {
        let mut v = std::mem::take(&mut self.spans);
        while v
            .last()
            .is_some_and(|s| s.text.trim_end().is_empty() && !s.code)
        {
            v.pop();
        }
        if let Some(l) = v.last_mut()
            && !l.code
        {
            let t = l.text.trim_end_matches([' ', '\n']).len();
            l.text.truncate(t);
        }
        v
    }

    fn start_root(&mut self, at: usize) {
        if self.stack.is_empty() && self.top_start.is_none() {
            self.top_start = Some(at);
        }
    }

    fn emit(&mut self, b: Block, r: &Range<usize>) {
        match self.stack.last_mut() {
            None => {
                let start = self.top_start.take().unwrap_or(r.start);
                self.root.push((b, start..r.end.max(start)));
            }
            Some(
                Frame::Quote { kids, .. } | Frame::Item { kids, .. } | Frame::Foot { kids, .. },
            ) => kids.push(b),
            Some(Frame::List { .. }) => {}
        }
    }

    /// Loose inline text (a tight list item's) becomes a paragraph.
    fn flush_inline(&mut self, r: &Range<usize>) {
        if self.heading.is_some() || self.table.is_some() || self.image.is_some() {
            return;
        }
        if !self.spans.is_empty() {
            let v = self.take_spans();
            if !v.is_empty() {
                self.emit(Block::Para(v), r);
            }
        }
    }

    fn container(&mut self, deep: bool) -> bool {
        // Past the depth limit the container is flattened into its parent.
        let flat = deep && self.stack.len() >= MAX_DEPTH;
        self.skipped.push(flat);
        !flat
    }
}

fn alert_of(k: BlockQuoteKind) -> Alert {
    match k {
        BlockQuoteKind::Note => Alert::Note,
        BlockQuoteKind::Tip => Alert::Tip,
        BlockQuoteKind::Important => Alert::Important,
        BlockQuoteKind::Warning => Alert::Warning,
        BlockQuoteKind::Caution => Alert::Caution,
    }
}

/// The alert a quote's first paragraph announces (`Note:`, `**Warning:**`).
fn alert_from_text(kids: &[Block]) -> Option<Alert> {
    let Some(Block::Para(spans)) = kids.first() else {
        return None;
    };
    let t = spans.first()?.text.trim_start();
    let word = t.split(':').next()?;
    if t.len() > word.len() && word.len() <= 9 && word.chars().all(|c| c.is_ascii_alphabetic()) {
        return Alert::from_word(word);
    }
    None
}

fn code_info(info: &str) -> (String, Option<String>) {
    let mut it = info.split([' ', ',', '\t']).filter(|s| !s.is_empty());
    let lang = it.next().unwrap_or("").to_string();
    // `rust src/main.rs`, `rust title="src/main.rs"`, `src/main.rs`.
    let mut path = None;
    for tok in info.split([' ', '\t']).filter(|s| !s.is_empty()) {
        let t = tok
            .trim_start_matches("title=")
            .trim_start_matches("file=")
            .trim_matches('"');
        if (t.contains('/')
            || t.contains('\\')
            || t.rsplit_once('.').is_some_and(|(a, b)| {
                !a.is_empty()
                    && !b.is_empty()
                    && b.len() <= 5
                    && b.chars().all(|c| c.is_ascii_alphanumeric())
            }))
            && !t.starts_with("http")
        {
            path = Some(t.to_string());
            break;
        }
    }
    if path.is_some() && path.as_deref() == Some(lang.as_str()) {
        return (String::new(), path);
    }
    (lang, path)
}

/// Parses `text` into top-level blocks with their source ranges.
pub fn parse(text: &str) -> Vec<(Block, Range<usize>)> {
    let opts = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_MATH
        | Options::ENABLE_GFM;
    let mut b = Builder {
        root: Vec::new(),
        stack: Vec::new(),
        skipped: Vec::new(),
        spans: Vec::new(),
        bold: 0,
        italic: 0,
        strike: 0,
        links: Vec::new(),
        heading: None,
        code: None,
        html: None,
        table: None,
        image: None,
        top_start: None,
    };
    for (ev, r) in Parser::new_ext(text, opts).into_offset_iter() {
        if let Some((_, _, buf)) = &mut b.code {
            match ev {
                Event::Text(t) => buf.push_str(&t),
                Event::End(TagEnd::CodeBlock) => {
                    let (lang, path, buf) = b.code.take().unwrap_or_default();
                    b.emit(
                        Block::Code {
                            lang,
                            path,
                            text: buf,
                        },
                        &r,
                    );
                }
                _ => {}
            }
            continue;
        }
        if let Some(buf) = &mut b.html {
            match ev {
                Event::Html(t) | Event::Text(t) => buf.push_str(&t),
                Event::End(TagEnd::HtmlBlock) => {
                    let h = b.html.take().unwrap_or_default();
                    b.emit(Block::Html(h.trim_end().to_string()), &r);
                }
                _ => {}
            }
            continue;
        }
        match ev {
            Event::Start(tag) => match tag {
                Tag::Paragraph => {
                    b.flush_inline(&r);
                    b.start_root(r.start);
                }
                Tag::Heading { level, .. } => {
                    b.flush_inline(&r);
                    b.start_root(r.start);
                    b.heading = Some(level as u8);
                }
                Tag::BlockQuote(kind) => {
                    b.flush_inline(&r);
                    b.start_root(r.start);
                    if b.container(true) {
                        b.stack.push(Frame::Quote {
                            alert: kind.map(alert_of),
                            kids: Vec::new(),
                        });
                    }
                }
                Tag::CodeBlock(kind) => {
                    b.flush_inline(&r);
                    b.start_root(r.start);
                    let (lang, path) = match kind {
                        CodeBlockKind::Fenced(s) => code_info(&s),
                        CodeBlockKind::Indented => (String::new(), None),
                    };
                    b.code = Some((lang, path, String::new()));
                }
                Tag::HtmlBlock => {
                    b.flush_inline(&r);
                    b.start_root(r.start);
                    b.html = Some(String::new());
                }
                Tag::List(start) => {
                    b.flush_inline(&r);
                    b.start_root(r.start);
                    if b.container(true) {
                        b.stack.push(Frame::List {
                            start,
                            items: Vec::new(),
                        });
                    }
                }
                Tag::Item => {
                    b.flush_inline(&r);
                    if b.container(false) && matches!(b.stack.last(), Some(Frame::List { .. })) {
                        b.stack.push(Frame::Item {
                            task: None,
                            kids: Vec::new(),
                        });
                    } else if let Some(l) = b.skipped.last_mut() {
                        *l = true;
                    }
                }
                Tag::FootnoteDefinition(name) => {
                    b.flush_inline(&r);
                    b.start_root(r.start);
                    if b.container(true) {
                        b.stack.push(Frame::Foot {
                            name: name.to_string(),
                            kids: Vec::new(),
                        });
                    }
                }
                Tag::Table(al) => {
                    b.flush_inline(&r);
                    b.start_root(r.start);
                    let align = al
                        .iter()
                        .map(|a| match a {
                            Alignment::Center => Align::Center,
                            Alignment::Right => Align::Right,
                            _ => Align::Left,
                        })
                        .collect();
                    b.table = Some(TableB {
                        align,
                        head: Vec::new(),
                        rows: Vec::new(),
                        cur: Vec::new(),
                        in_head: false,
                    });
                }
                Tag::TableHead => {
                    if let Some(t) = &mut b.table {
                        t.in_head = true;
                        t.cur.clear();
                    }
                }
                Tag::TableRow => {
                    if let Some(t) = &mut b.table {
                        t.cur.clear();
                    }
                }
                Tag::TableCell => b.spans.clear(),
                Tag::Emphasis => b.italic += 1,
                Tag::Strong => b.bold += 1,
                Tag::Strikethrough => b.strike += 1,
                Tag::Link { dest_url, .. } => b.links.push(Rc::from(dest_url.as_ref())),
                Tag::Image { dest_url, .. } => {
                    b.image = Some((b.spans.len(), Rc::from(dest_url.as_ref())));
                    b.links.push(Rc::from(dest_url.as_ref()));
                }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => {
                    let v = b.take_spans();
                    if !v.is_empty() {
                        b.emit(Block::Para(v), &r);
                    } else {
                        b.top_start = None;
                    }
                }
                TagEnd::Heading(_) => {
                    let v = b.take_spans();
                    let lvl = b.heading.take().unwrap_or(1);
                    b.emit(Block::Heading(lvl, v), &r);
                }
                TagEnd::BlockQuote(_) => {
                    b.flush_inline(&r);
                    if !b.skipped.pop().unwrap_or(false)
                        && let Some(Frame::Quote { alert, kids }) = b.stack.pop()
                    {
                        let alert = alert.or_else(|| alert_from_text(&kids));
                        b.emit(Block::Quote { alert, kids }, &r);
                    }
                }
                TagEnd::List(_) => {
                    if !b.skipped.pop().unwrap_or(false)
                        && let Some(Frame::List { start, items }) = b.stack.pop()
                    {
                        b.emit(Block::List { start, items }, &r);
                    }
                }
                TagEnd::Item => {
                    b.flush_inline(&r);
                    if !b.skipped.pop().unwrap_or(false)
                        && let Some(Frame::Item { task, kids }) = b.stack.pop()
                        && let Some(Frame::List { items, .. }) = b.stack.last_mut()
                    {
                        items.push(Item { task, kids });
                    }
                }
                TagEnd::FootnoteDefinition => {
                    b.flush_inline(&r);
                    if !b.skipped.pop().unwrap_or(false)
                        && let Some(Frame::Foot { name, kids }) = b.stack.pop()
                    {
                        b.emit(Block::Footnote(name, kids), &r);
                    }
                }
                TagEnd::Table => {
                    if let Some(t) = b.table.take() {
                        b.emit(
                            Block::Table {
                                align: t.align,
                                head: t.head,
                                rows: t.rows,
                            },
                            &r,
                        );
                    }
                }
                TagEnd::TableHead => {
                    if let Some(t) = &mut b.table {
                        t.head = std::mem::take(&mut t.cur);
                        t.in_head = false;
                    }
                }
                TagEnd::TableRow => {
                    if let Some(t) = &mut b.table {
                        let row = std::mem::take(&mut t.cur);
                        t.rows.push(row);
                    }
                }
                TagEnd::TableCell => {
                    let v = b.take_spans();
                    if let Some(t) = &mut b.table {
                        t.cur.push(v);
                    }
                }
                TagEnd::Emphasis => b.italic = b.italic.saturating_sub(1),
                TagEnd::Strong => b.bold = b.bold.saturating_sub(1),
                TagEnd::Strikethrough => b.strike = b.strike.saturating_sub(1),
                TagEnd::Link => {
                    b.links.pop();
                }
                TagEnd::Image => {
                    b.links.pop();
                    if let Some((from, url)) = b.image.take() {
                        for s in b.spans.iter_mut().skip(from) {
                            s.image = true;
                            s.link = Some(url.clone());
                        }
                        if b.spans.len() == from {
                            b.spans.push(Span {
                                text: "image".into(),
                                link: Some(url.clone()),
                                image: true,
                                ..Default::default()
                            });
                        }
                    }
                }
                _ => {}
            },
            Event::Text(t) => b.push_text(&t, false),
            Event::Code(t) => b.push_text(&t, true),
            Event::InlineMath(t) => b.push_text(&format!("${t}$"), true),
            Event::DisplayMath(t) => b.push_text(&format!("$${t}$$"), true),
            Event::Html(t) | Event::InlineHtml(t) => b.push_text(&t, false),
            Event::SoftBreak => b.push_text(" ", false),
            Event::HardBreak => b.push_text("\n", false),
            Event::FootnoteReference(n) => b.push_text(&format!("[{n}]"), false),
            Event::Rule => {
                b.flush_inline(&r);
                b.emit(Block::Rule, &r);
            }
            Event::TaskListMarker(done) => {
                if let Some(Frame::Item { task, .. }) = b.stack.last_mut() {
                    *task = Some(done);
                }
            }
        }
    }
    // A stream cut inside a container: close what is open.
    b.flush_inline(&(text.len()..text.len()));
    while let Some(f) = b.stack.pop() {
        let end = text.len()..text.len();
        match f {
            Frame::Quote { alert, kids } => {
                let alert = alert.or_else(|| alert_from_text(&kids));
                b.emit(Block::Quote { alert, kids }, &end)
            }
            Frame::Item { task, kids } => {
                if let Some(Frame::List { items, .. }) = b.stack.last_mut() {
                    items.push(Item { task, kids });
                }
            }
            Frame::List { start, items } => b.emit(Block::List { start, items }, &end),
            Frame::Foot { name, kids } => b.emit(Block::Footnote(name, kids), &end),
        }
    }
    b.root
}

/// A top-level block with its source range and cached layout.
pub struct TopBlock {
    pub block: Rc<Block>,
    pub range: Range<usize>,
    pub laid: Option<Rc<Laid>>,
    /// How many code lines or table rows show (0: the default cap).
    pub shown: usize,
    pub weight: (usize, usize),
}

/// A document: the text and its blocks.
pub struct DocData {
    pub text: String,
    pub blocks: Vec<TopBlock>,
    stable_blocks: usize,
    stable_end: usize,
    /// `text[..stable_end]` has a definition line ([`is_definition`]).
    defs_before: bool,
    /// The text is parsed into `blocks` (a document that is not in view
    /// stays text: loading a long chat parses nothing).
    pub parsed: bool,
    /// Bytes and newlines of the text, for the height estimate.
    pub weight: (usize, usize),
    /// Bumped whenever the blocks change.
    pub rev: u64,
    /// The sum of the blocks' heights as last computed (key, rev, px).
    pub height_cache: Option<(i64, u64, i32)>,
}

impl DocData {
    /// Parses `text` from the byte `from` on, after the first
    /// `stable_blocks` blocks; sets where the next parse starts.
    fn parse_slice(&mut self, text: &str, from: usize) {
        let parsed = parse(&text[from..]);
        for (b, r) in parsed {
            let range = r.start + from..r.end + from;
            let weight = weigh(&text[range.clone()]);
            self.blocks.push(TopBlock {
                block: Rc::new(b),
                range,
                laid: None,
                shown: 0,
                weight,
            });
        }
        let n = self.blocks.len();
        self.stable_blocks = n.saturating_sub(1);
        self.stable_end = if n == 0 || self.stable_blocks == 0 {
            0
        } else {
            // The start of the last block's line.
            let s = self.blocks[n - 1].range.start;
            text[..s].rfind('\n').map_or(0, |i| i + 1)
        };
        // `defs_before` was about `text[..from]`: only the rest is scanned.
        self.defs_before = if from > 0 && self.stable_end >= from {
            self.defs_before || text[from..self.stable_end].lines().any(is_definition)
        } else {
            text[..self.stable_end].lines().any(is_definition)
        };
    }

    fn parse_from(&mut self, text: &str) {
        self.parse_slice(text, 0);
    }
}

/// Whether a line may be a link reference or footnote definition (`[x]:
/// url`, `[^x]: note`, also in a quote or list item): one changes how the
/// blocks before it parse, so a streamed one needs a full parse.
fn is_definition(line: &str) -> bool {
    let t = line.trim_start_matches([' ', '\t', '>', '-', '*', '+']);
    t.starts_with('[') && t.contains("]:")
}

/// The definition lines of `text`, each with the line after it (where a
/// definition's destination or title may continue).
fn definitions(text: &str) -> Vec<&str> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        if is_definition(l) {
            out.push(*l);
            out.push(lines.get(i + 1).copied().unwrap_or(""));
        }
    }
    out
}

/// A shared handle to a document (the host keeps one per message and
/// hands it to the view).
#[derive(Clone)]
pub struct MdDoc(pub Rc<RefCell<DocData>>);

impl std::fmt::Debug for MdDoc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MdDoc({} bytes)", self.0.borrow().text.len())
    }
}

fn weigh(text: &str) -> (usize, usize) {
    (text.len(), text.bytes().filter(|b| *b == b'\n').count())
}

impl MdDoc {
    pub fn new(text: &str) -> MdDoc {
        let d = MdDoc(Rc::new(RefCell::new(DocData {
            text: String::new(),
            blocks: Vec::new(),
            stable_blocks: 0,
            stable_end: 0,
            defs_before: false,
            parsed: false,
            weight: (0, 0),
            rev: 0,
            height_cache: None,
        })));
        d.set_text(text);
        d
    }

    /// A one-row document of the host's own.
    pub fn row(spec: RowSpec) -> MdDoc {
        let d = MdDoc::new("");
        {
            let mut i = d.0.borrow_mut();
            i.text = spec.text.clone();
            i.blocks = vec![TopBlock {
                block: Rc::new(Block::Row(spec)),
                range: 0..0,
                laid: None,
                shown: 0,
                weight: (1, 0),
            }];
            i.stable_blocks = 1;
            i.parsed = true;
            i.weight = (1, 0);
            i.rev = 1;
        }
        d
    }

    pub fn text(&self) -> String {
        self.0.borrow().text.clone()
    }

    pub fn is_row(&self) -> bool {
        let d = self.0.borrow();
        d.parsed && matches!(d.blocks.first().map(|b| &*b.block), Some(Block::Row(_)))
    }

    /// Parses the text now if it is not yet.
    pub fn ensure_parsed(&self) {
        if self.0.borrow().parsed {
            return;
        }
        let mut d = self.0.borrow_mut();
        let text = std::mem::take(&mut d.text);
        d.blocks.clear();
        d.stable_blocks = 0;
        d.stable_end = 0;
        d.parse_from(&text);
        d.text = text;
        d.parsed = true;
        d.rev += 1;
        d.height_cache = None;
    }

    /// Sets the text.  When it extends the old text (a streamed reply)
    /// only the blocks from the last one on are parsed again, unless a
    /// link or footnote definition is new or changed there, or lies in
    /// the finished part (the finished blocks may depend on it): then all
    /// of it is.  Returns whether anything changed.
    pub fn set_text(&self, text: &str) -> bool {
        let mut d = self.0.borrow_mut();
        if d.text == text && d.rev > 0 {
            return false;
        }
        if !d.parsed {
            d.text = text.to_string();
            d.weight = weigh(text);
            d.rev += 1;
            d.height_cache = None;
            return true;
        }
        let incremental = d.stable_blocks > 0
            && d.stable_end <= d.text.len()
            && text.len() >= d.stable_end
            && text
                .as_bytes()
                .starts_with(&d.text.as_bytes()[..d.stable_end])
            && !d.defs_before
            && definitions(&d.text[d.stable_end..]) == definitions(&text[d.stable_end..]);
        let (keep, from) = if incremental {
            (d.stable_blocks, d.stable_end)
        } else {
            (0, 0)
        };
        d.blocks.truncate(keep);
        d.stable_blocks = keep;
        d.parse_slice(text, from);
        d.text = text.to_string();
        d.rev += 1;
        d.height_cache = None;
        true
    }

    pub fn block_count(&self) -> usize {
        self.ensure_parsed();
        self.0.borrow().blocks.len()
    }

    /// The markdown source of block `i`.
    pub fn source(&self, i: usize) -> String {
        self.ensure_parsed();
        let d = self.0.borrow();
        match d.blocks.get(i) {
            Some(b) if matches!(&*b.block, Block::Row(r) if !r.text.is_empty()) => d.text.clone(),
            Some(b) if b.range.end <= d.text.len() => d.text[b.range.clone()]
                .trim_end_matches(['\n', '\r'])
                .to_string(),
            _ => String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(md: &str) -> Vec<String> {
        parse(md)
            .iter()
            .map(|(b, _)| match b {
                Block::Para(_) => "p".into(),
                Block::Heading(n, _) => format!("h{n}"),
                Block::Code { lang, .. } => format!("code:{lang}"),
                Block::Rule => "rule".into(),
                Block::Quote { alert, .. } => format!("quote:{:?}", alert),
                Block::List { start, items } => format!("list:{:?}:{}", start, items.len()),
                Block::Table { rows, .. } => format!("table:{}", rows.len()),
                Block::Html(_) => "html".into(),
                Block::Footnote(..) => "foot".into(),
                Block::Row(_) => "row".into(),
            })
            .collect()
    }

    #[test]
    fn each_element_parses() {
        let md = "# T\n\npara **b** *i* ~~s~~ `c` [l](http://x)\n\n```rust src/a.rs\nfn a() {}\n```\n\n---\n\n> [!WARNING]\n> careful\n\n- a\n- [x] b\n  - nested\n\n3. x\n4. y\n\n| a | b |\n|:-|-:|\n| 1 | 2 |\n\n<div>x</div>\n\n    indented\n\ntext[^1]\n\n[^1]: note\n";
        let k = kinds(md);
        assert_eq!(k[0], "h1");
        assert_eq!(k[1], "p");
        assert_eq!(k[2], "code:rust");
        assert_eq!(k[3], "rule");
        assert_eq!(k[4], "quote:Some(Warning)");
        assert_eq!(k[5], "list:None:2");
        assert_eq!(k[6], "list:Some(3):2");
        assert_eq!(k[7], "table:1");
        assert_eq!(k[8], "html");
        assert_eq!(k[9], "code:");
        assert!(k.contains(&"foot".to_string()), "{k:?}");
        let (Block::Para(spans), _) = &parse("para **b** *i* ~~s~~ `c` [l](http://x)")[0] else {
            panic!()
        };
        assert!(spans.iter().any(|s| s.bold && s.text == "b"));
        assert!(spans.iter().any(|s| s.italic && s.text == "i"));
        assert!(spans.iter().any(|s| s.strike && s.text == "s"));
        assert!(spans.iter().any(|s| s.code && s.text == "c"));
        assert!(
            spans
                .iter()
                .any(|s| s.link.as_deref() == Some("http://x") && s.text == "l")
        );
    }

    #[test]
    fn code_info_finds_the_file() {
        assert_eq!(
            code_info("rust src/main.rs"),
            ("rust".into(), Some("src/main.rs".into()))
        );
        assert_eq!(code_info("python"), ("python".into(), None));
        assert_eq!(
            code_info("toml title=\"Cargo.toml\""),
            ("toml".into(), Some("Cargo.toml".into()))
        );
        assert_eq!(
            code_info("main.rs"),
            (String::new(), Some("main.rs".into()))
        );
    }

    #[test]
    fn note_prefix_makes_an_alert() {
        assert_eq!(kinds("> Note: be careful"), vec!["quote:Some(Note)"]);
        assert_eq!(kinds("> **Warning:** hot"), vec!["quote:Some(Warning)"]);
        assert_eq!(kinds("> plain quote"), vec!["quote:None"]);
    }

    #[test]
    fn task_items_and_nesting_depth_are_kept() {
        let (Block::List { items, .. }, _) = &parse("- [x] done\n- [ ] todo")[0] else {
            panic!()
        };
        assert_eq!(items[0].task, Some(true));
        assert_eq!(items[1].task, Some(false));
        let deep = "> ".repeat(80) + "deep";
        let b = parse(&deep);
        assert_eq!(b.len(), 1);
        let mut d = 0;
        let mut cur = &b[0].0;
        while let Block::Quote { kids, .. } = cur {
            d += 1;
            match kids.first() {
                Some(k) => cur = k,
                None => break,
            }
        }
        assert!(d <= MAX_DEPTH + 1, "{d}");
    }

    #[test]
    fn streaming_keeps_finished_blocks() {
        let d = MdDoc::new("");
        let full = "# Title\n\nFirst paragraph.\n\n```rust\nfn main() {\n    println!(\"x\");\n}\n```\n\n- one\n- two\n\nLast.";
        let mut prev_first: Option<Rc<Block>> = None;
        for i in 0..=full.len() {
            if !full.is_char_boundary(i) {
                continue;
            }
            d.set_text(&full[..i]);
            let b = d.0.borrow();
            if b.blocks.len() > 2 {
                let first = b.blocks[0].block.clone();
                if let Some(p) = &prev_first {
                    assert!(
                        Rc::ptr_eq(p, &first),
                        "the finished first block was parsed again at {i}"
                    );
                }
                prev_first = Some(first);
            }
        }
        // The same blocks as a fresh parse.
        let fresh = MdDoc::new(full);
        let (a, b) = (d.0.borrow(), fresh.0.borrow());
        assert_eq!(a.blocks.len(), b.blocks.len());
        for (x, y) in a.blocks.iter().zip(&b.blocks) {
            assert_eq!(*x.block, *y.block);
            assert_eq!(x.range, y.range);
        }
    }

    #[test]
    fn streamed_definitions_reach_earlier_blocks() {
        let full =
            "See [x].\n\nMore text.\n\n[x]: http://a\n\nAfter [x] and [y].\n\n[y]: http://b\n";
        // Parsed from the start (an unparsed document only keeps text).
        let d = MdDoc::new("");
        d.ensure_parsed();
        for i in 0..=full.len() {
            d.set_text(&full[..i]);
        }
        let fresh = MdDoc::new(full);
        fresh.ensure_parsed();
        assert!(!fresh.0.borrow().blocks.is_empty());
        let (a, b) = (d.0.borrow(), fresh.0.borrow());
        assert_eq!(a.blocks.len(), b.blocks.len());
        for (x, y) in a.blocks.iter().zip(&b.blocks) {
            assert_eq!(*x.block, *y.block);
        }
        let (Block::Para(spans), _) = &parse(full)[0] else {
            panic!()
        };
        assert!(
            spans.iter().any(|s| s.link.as_deref() == Some("http://a")),
            "{spans:?}"
        );
    }

    #[test]
    fn garbage_and_truncations_never_panic() {
        let rich = "# H\n> [!NOTE]\n> n **b\n\n| a | b |\n|--|--|\n| `x | y\n\n- [ ] t\n  1. n\n     ```py\n     x\n\n![alt](u) [l](http://a \"t\") $x^2$ <b>h</b> [^f]\n[^f]: d\n\n    code\n\n***\n\u{1F600} \u{4e2d}\u{6587}\n";
        for i in 0..=rich.len() {
            if rich.is_char_boundary(i) {
                let _ = parse(&rich[..i]);
                let d = MdDoc::new(&rich[..i]);
                d.set_text(rich);
            }
        }
        let mut seed = 0x1234_5678_u64;
        let alphabet: Vec<char> = "#*_`[]()>|-+~!$<>\\\n \t0a1.:x^".chars().collect();
        for _ in 0..300 {
            let mut s = String::new();
            for _ in 0..200 {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                s.push(alphabet[(seed >> 33) as usize % alphabet.len()]);
            }
            let _ = parse(&s);
        }
    }
}
