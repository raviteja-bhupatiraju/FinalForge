//! Lays out hover and documentation markdown (parsed with
//! `pulldown-cmark`) into wrapped lines of styled runs for the popups:
//! paragraphs, headings, lists, block quotes, rules, inline code,
//! bold/italic, links as text, and fenced code blocks highlighted in their
//! language (Rust when none is given).

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

use crate::types::Color;

use super::CodeLanguage;
use super::highlight::{TokenKind, snippet_kinds};

/// How a run of hover text is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MdStyle {
    pub bold: bool,
    pub italic: bool,
    /// Inline code (monospace, tinted).
    pub code: bool,
    pub link: bool,
    pub heading: bool,
    /// A highlighted token in a code block.
    pub kind: Option<TokenKind>,
    /// An explicit color (diagnostic messages).
    pub color: Option<Color>,
}

/// A run of text in one style.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MdRun {
    pub text: String,
    pub style: MdStyle,
}

/// One laid-out line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MdLine {
    pub runs: Vec<MdRun>,
    /// Part of a fenced code block (drawn on a tinted background).
    pub code_block: bool,
    /// A horizontal rule.
    pub rule: bool,
}

impl MdLine {
    /// The plain text of the line.
    pub fn text(&self) -> String {
        if self.rule {
            return "---".into();
        }
        self.runs.iter().map(|r| r.text.as_str()).collect()
    }
    /// The width in characters.
    pub fn width(&self) -> usize {
        self.runs.iter().map(|r| r.text.chars().count()).sum()
    }
}

/// A word (or space) with its style, for wrapping.
struct Piece {
    text: String,
    style: MdStyle,
    space: bool,
    /// A forced line break.
    brk: bool,
}

struct Layout {
    width: usize,
    out: Vec<MdLine>,
    /// Inline content of the block being built.
    pieces: Vec<Piece>,
    bold: u32,
    italic: u32,
    link: u32,
    heading: bool,
    /// Ordered list counters (None: bullets).
    lists: Vec<Option<u64>>,
    /// The bullet of the item whose first line comes next.
    item_prefix: Option<String>,
    quote: u32,
    gap: bool,
    code: Option<(String, String)>,
}

impl Layout {
    fn style(&self) -> MdStyle {
        MdStyle {
            bold: self.bold > 0 || self.heading,
            italic: self.italic > 0,
            link: self.link > 0,
            heading: self.heading,
            ..Default::default()
        }
    }

    fn push_text(&mut self, text: &str, style: MdStyle) {
        let mut word = String::new();
        for c in text.chars() {
            if c == ' ' || c == '\n' || c == '\t' {
                if !word.is_empty() {
                    self.pieces.push(Piece {
                        text: std::mem::take(&mut word),
                        style,
                        space: false,
                        brk: false,
                    });
                }
                self.pieces.push(Piece {
                    text: " ".into(),
                    style,
                    space: true,
                    brk: false,
                });
            } else {
                word.push(c);
            }
        }
        if !word.is_empty() {
            self.pieces.push(Piece {
                text: word,
                style,
                space: false,
                brk: false,
            });
        }
    }

    fn indent(&self) -> usize {
        self.lists.len().saturating_sub(1) * 2 + self.quote as usize * 2
    }

    fn start_block(&mut self) {
        if self.gap && !self.out.is_empty() {
            self.out.push(MdLine::default());
        }
        self.gap = false;
    }

    /// Wraps the collected pieces into lines.
    fn flush(&mut self) {
        if self.pieces.is_empty() && self.item_prefix.is_none() {
            return;
        }
        self.start_block();
        let pieces = std::mem::take(&mut self.pieces);
        let base = self.indent();
        let prefix = self.item_prefix.take();
        let first_indent = base;
        let cont_indent = base + prefix.as_ref().map_or(0, |p| p.chars().count());
        let quote = if self.quote > 0 {
            "│ ".repeat(self.quote as usize)
        } else {
            String::new()
        };
        let width = self.width.max(8);
        let mut line = MdLine::default();
        let mut col = 0;
        let start_line = |line: &mut MdLine, col: &mut usize, first: bool| {
            let pad = if first { first_indent } else { cont_indent };
            let mut lead = String::new();
            if !quote.is_empty() {
                lead.push_str(&quote);
            }
            lead.push_str(&" ".repeat(pad.saturating_sub(quote.chars().count())));
            if first && let Some(p) = &prefix {
                lead.push_str(p);
            }
            *col = lead.chars().count();
            if !lead.is_empty() {
                line.runs.push(MdRun {
                    text: lead,
                    style: MdStyle::default(),
                });
            }
        };
        start_line(&mut line, &mut col, true);
        let lead_cols = col;
        let mut at_start = true;
        for p in pieces {
            if p.brk {
                self.out.push(std::mem::take(&mut line));
                let first = false;
                start_line(&mut line, &mut col, first);
                at_start = true;
                continue;
            }
            if p.space {
                if at_start {
                    continue;
                }
                if col + 1 > width {
                    continue;
                }
                push_run(&mut line, " ", p.style);
                col += 1;
                continue;
            }
            let mut w = p.text.chars().count();
            let mut text = p.text;
            if col + w > width && !at_start {
                // Drop the trailing space and wrap.
                trim_trailing_space(&mut line);
                self.out.push(std::mem::take(&mut line));
                let first = false;
                start_line(&mut line, &mut col, first);
            }
            // A word longer than the width is split.
            while col + w > width && w > 0 {
                let room = width.saturating_sub(col).max(1);
                let head: String = text.chars().take(room).collect();
                let tail: String = text.chars().skip(room).collect();
                push_run(&mut line, &head, p.style);
                self.out.push(std::mem::take(&mut line));
                let first = false;
                start_line(&mut line, &mut col, first);
                text = tail;
                w = text.chars().count();
            }
            if !text.is_empty() {
                push_run(&mut line, &text, p.style);
                col += w;
                at_start = false;
            }
        }
        trim_trailing_space(&mut line);
        if line.width() > 0 || lead_cols > 0 {
            self.out.push(line);
        }
        self.gap = self.lists.is_empty();
    }
}

fn push_run(line: &mut MdLine, text: &str, style: MdStyle) {
    match line.runs.last_mut() {
        Some(r) if r.style == style => r.text.push_str(text),
        _ => line.runs.push(MdRun {
            text: text.to_string(),
            style,
        }),
    }
}

fn trim_trailing_space(line: &mut MdLine) {
    let n = line.runs.len();
    if let Some(r) = line.runs.last_mut() {
        let keep = r.text.trim_end_matches(' ').len();
        if keep == 0 && n > 1 {
            line.runs.pop();
            trim_trailing_space(line);
        } else {
            r.text.truncate(keep);
        }
    }
}

/// Code block lines, highlighted in the fence's language (Rust when not
/// given: hovers come from rust-analyzer), hard-wrapped at `width`.
fn code_lines(code: &str, lang: &str, width: usize) -> Vec<MdLine> {
    let code = code.strip_suffix('\n').unwrap_or(code);
    let language = if lang.is_empty() || lang.starts_with("rust") {
        CodeLanguage::Rust
    } else {
        CodeLanguage::from_tag(lang)
    };
    let kinds = language
        .def()
        .map_or_else(Vec::new, |def| snippet_kinds(def, code));
    let mut out = Vec::new();
    for (i, l) in code.split('\n').enumerate() {
        let chars: Vec<char> = l.chars().collect();
        let k = kinds.get(i);
        let mut line = MdLine {
            code_block: true,
            ..Default::default()
        };
        for (j, ch) in chars.iter().enumerate() {
            if j > 0 && j % width.max(8) == 0 {
                out.push(std::mem::replace(
                    &mut line,
                    MdLine {
                        code_block: true,
                        ..Default::default()
                    },
                ));
            }
            let kind = k.and_then(|k| k.get(j)).copied().unwrap_or(TokenKind::Text);
            let style = MdStyle {
                kind: Some(kind),
                ..Default::default()
            };
            let mut buf = [0u8; 4];
            push_run(&mut line, ch.encode_utf8(&mut buf), style);
        }
        out.push(line);
    }
    out
}

/// Lays out `md` in lines of at most `width` characters.
pub fn layout_markdown(md: &str, width: usize) -> Vec<MdLine> {
    let mut l = Layout {
        width,
        out: Vec::new(),
        pieces: Vec::new(),
        bold: 0,
        italic: 0,
        link: 0,
        heading: false,
        lists: Vec::new(),
        item_prefix: None,
        quote: 0,
        gap: false,
        code: None,
    };
    let opts = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES;
    for ev in Parser::new_ext(md, opts) {
        if let Some((lang, buf)) = &mut l.code {
            match ev {
                Event::Text(t) => {
                    buf.push_str(&t);
                    continue;
                }
                Event::End(TagEnd::CodeBlock) => {
                    let (lang, buf) = (lang.clone(), std::mem::take(buf));
                    l.code = None;
                    l.start_block();
                    let w = width.saturating_sub(l.indent()).max(8);
                    l.out.extend(code_lines(&buf, &lang, w));
                    l.gap = true;
                    continue;
                }
                _ => continue,
            }
        }
        match ev {
            Event::Start(tag) => match tag {
                Tag::Paragraph => {}
                Tag::Heading { .. } => {
                    l.flush();
                    l.heading = true;
                }
                Tag::BlockQuote(_) => {
                    l.flush();
                    l.quote += 1;
                }
                Tag::CodeBlock(kind) => {
                    l.flush();
                    let lang = match kind {
                        CodeBlockKind::Fenced(s) => {
                            s.split([',', ' ']).next().unwrap_or("").to_string()
                        }
                        CodeBlockKind::Indented => String::new(),
                    };
                    l.code = Some((lang, String::new()));
                }
                Tag::List(start) => {
                    l.flush();
                    if l.lists.is_empty() {
                        l.start_block();
                    }
                    l.lists.push(start);
                }
                Tag::Item => {
                    l.flush();
                    let p = match l.lists.last_mut() {
                        Some(Some(n)) => {
                            let s = format!("{n}. ");
                            *n += 1;
                            s
                        }
                        _ => "• ".to_string(),
                    };
                    l.item_prefix = Some(p);
                }
                Tag::Emphasis => l.italic += 1,
                Tag::Strong => l.bold += 1,
                Tag::Link { .. } => l.link += 1,
                Tag::TableRow | Tag::TableHead => l.flush(),
                Tag::TableCell => l.push_text(" ", l.style()),
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => l.flush(),
                TagEnd::Heading(_) => {
                    l.flush();
                    l.heading = false;
                }
                TagEnd::BlockQuote(_) => {
                    l.flush();
                    l.quote = l.quote.saturating_sub(1);
                }
                TagEnd::List(_) => {
                    l.flush();
                    l.lists.pop();
                    l.gap = l.lists.is_empty();
                }
                TagEnd::Item => l.flush(),
                TagEnd::Emphasis => l.italic = l.italic.saturating_sub(1),
                TagEnd::Strong => l.bold = l.bold.saturating_sub(1),
                TagEnd::Link => l.link = l.link.saturating_sub(1),
                TagEnd::TableRow | TagEnd::TableHead => l.flush(),
                _ => {}
            },
            Event::Text(t) => {
                let s = l.style();
                l.push_text(&t, s);
            }
            Event::Code(t) => {
                let s = MdStyle {
                    code: true,
                    ..l.style()
                };
                // Inline code keeps its spaces together where it can.
                l.pieces.push(Piece {
                    text: t.to_string(),
                    style: s,
                    space: false,
                    brk: false,
                });
            }
            Event::Html(t) | Event::InlineHtml(t) => {
                let s = l.style();
                l.push_text(&t, s);
            }
            Event::SoftBreak => {
                let s = l.style();
                l.push_text(" ", s);
            }
            Event::HardBreak => l.pieces.push(Piece {
                text: String::new(),
                style: MdStyle::default(),
                space: false,
                brk: true,
            }),
            Event::Rule => {
                l.flush();
                l.start_block();
                l.out.push(MdLine {
                    rule: true,
                    ..Default::default()
                });
                l.gap = true;
            }
            Event::TaskListMarker(done) => {
                let s = l.style();
                l.push_text(if done { "[x] " } else { "[ ] " }, s);
            }
            _ => {}
        }
    }
    l.flush();
    while l.out.last().is_some_and(|x| x.runs.is_empty() && !x.rule) {
        l.out.pop();
    }
    l.out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(md: &str, w: usize) -> Vec<String> {
        layout_markdown(md, w).iter().map(|l| l.text()).collect()
    }

    #[test]
    fn paragraphs_wrap_and_blocks_are_separated() {
        let t = texts("Hello **big** world of `code` here.\n\nSecond.", 14);
        assert_eq!(
            t,
            vec!["Hello big", "world of code", "here.", "", "Second."]
        );
        let l = layout_markdown("a **b** _c_ `d`", 40);
        let styles: Vec<(String, bool, bool, bool)> = l[0]
            .runs
            .iter()
            .map(|r| (r.text.clone(), r.style.bold, r.style.italic, r.style.code))
            .collect();
        assert!(styles.contains(&("b".into(), true, false, false)));
        assert!(styles.contains(&("c".into(), false, true, false)));
        assert!(styles.contains(&("d".into(), false, false, true)));
    }

    #[test]
    fn code_blocks_rules_lists_and_headings() {
        let md = "```rust\nfn main() {}\n```\n\n---\n# Title\n- one\n- two\n\n1. a\n2. b\n\n[link](http://x) text";
        let l = layout_markdown(md, 40);
        let t: Vec<String> = l.iter().map(|x| x.text()).collect();
        assert_eq!(t[0], "fn main() {}");
        assert!(l[0].code_block);
        let kw = l[0].runs.iter().find(|r| r.text == "fn").expect("fn run");
        assert_eq!(kw.style.kind, Some(TokenKind::Keyword));
        assert!(t.contains(&"---".to_string()));
        let title = l.iter().find(|x| x.text() == "Title").unwrap();
        assert!(title.runs[0].style.heading && title.runs[0].style.bold);
        assert!(t.contains(&"• one".to_string()) && t.contains(&"• two".to_string()));
        assert!(t.contains(&"1. a".to_string()) && t.contains(&"2. b".to_string()));
        let link = l.last().unwrap();
        assert_eq!(link.text(), "link text");
        assert!(link.runs[0].style.link);
    }

    #[test]
    fn long_words_and_code_lines_are_split() {
        let t = texts("abcdefghijklmnop", 8);
        assert_eq!(t, vec!["abcdefgh", "ijklmnop"]);
        let l = layout_markdown("```\nlet x = 1234567890;\n```", 8);
        assert_eq!(l.len(), 3);
    }
}
