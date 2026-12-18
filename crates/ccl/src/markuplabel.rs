//! `MarkupLabel` and `LinkLabel`: a label whose caption is a small HTML
//! subset (VCL `TLinkLabel`, JVCL `TJvLinkLabel` / `TJvHTLabel` /
//! `TJvMarkupLabel`).
//!
//! Tags: `<b>`, `<i>`, `<u>`, `<s>`, `<br>`, `<a href="...">`,
//! `<font color="..." size="..." face="...">` (color as `#RRGGBB`, `clRed`
//! or `red`) and `<color=...>`; entities `&lt; &gt; &amp; &quot; &nbsp;`.
//! Unknown tags are dropped.  A click on a link fires `OnLinkClick` with its
//! `href` (or its text when there is none).

use std::cell::RefCell;

use crate::app::App;
use crate::component::{ClassRegistry, Component};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, PenStyle, TextMetrics};
use crate::messages::*;
use crate::types::*;

// ---------------------------------------------------------------------------
// Parser
// ---------------------------------------------------------------------------

/// A piece of text with one style.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MarkupRun {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub color: Option<Color>,
    /// Point size.
    pub size: Option<i32>,
    pub face: Option<String>,
    /// Index into [`Markup::links`].
    pub link: Option<usize>,
    /// A line break (`<br>` or a newline); `text` is empty.
    pub line_break: bool,
}

/// A parsed caption: styled runs and the links' targets.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Markup {
    pub runs: Vec<MarkupRun>,
    /// The `href` of each link (its text when it has none).
    pub links: Vec<String>,
}

/// A color from markup: `#RRGGBB`, `clRed`, `red`, `$00BBGGRR`.
pub fn parse_markup_color(s: &str) -> Option<Color> {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix('#') {
        let v = u32::from_str_radix(hex, 16).ok()?;
        return match hex.len() {
            6 => Some(Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)),
            3 => Some(Color::Rgb(
                ((v >> 8) & 15) as u8 * 17,
                ((v >> 4) & 15) as u8 * 17,
                (v & 15) as u8 * 17,
            )),
            _ => None,
        };
    }
    Color::from_rfm(s).or_else(|| Color::from_rfm(&format!("cl{s}")))
}

/// `name="value"` / `name='value'` / `name=value` attributes of a tag body.
fn tag_attrs(body: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let b = body.as_bytes();
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let start = i;
        while i < b.len() && b[i] != b'=' && !b[i].is_ascii_whitespace() {
            i += 1;
        }
        let name = body[start..i].to_ascii_lowercase();
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < b.len() && b[i] == b'=' {
            i += 1;
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            let value = if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
                let q = b[i];
                i += 1;
                let vs = i;
                while i < b.len() && b[i] != q {
                    i += 1;
                }
                let v = &body[vs..i];
                i += 1;
                v
            } else {
                let vs = i;
                while i < b.len() && !b[i].is_ascii_whitespace() {
                    i += 1;
                }
                &body[vs..i]
            };
            if !name.is_empty() {
                out.push((name, value.to_string()));
            }
        } else if !name.is_empty() {
            out.push((name, String::new()));
        }
    }
    out
}

fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        // The longest is `&#1114111;` (and `&#x10FFFF;`).
        let Some(end) = rest.find(';').filter(|e| *e <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let ent = &rest[1..end];
        let ch = match ent {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some('\u{a0}'),
            _ => ent
                .strip_prefix('#')
                .and_then(|n| match n.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok(),
                    None => n.parse::<u32>().ok(),
                })
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Parses a markup caption.
pub fn parse_markup(src: &str) -> Markup {
    #[derive(Clone, Default)]
    struct Style {
        bold: u32,
        italic: u32,
        underline: u32,
        strike: u32,
        fonts: Vec<(Option<Color>, Option<i32>, Option<String>)>,
        link: Option<usize>,
    }
    let mut m = Markup::default();
    let mut st = Style::default();
    // The text of the open link (its target when it has no href).
    let mut link_text = String::new();
    let mut link_has_href = false;
    let push = |m: &mut Markup, st: &Style, text: &str| {
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                m.runs.push(MarkupRun {
                    line_break: true,
                    ..Default::default()
                });
            }
            if line.is_empty() {
                continue;
            }
            let color = st.fonts.iter().rev().find_map(|f| f.0);
            let size = st.fonts.iter().rev().find_map(|f| f.1);
            let face = st.fonts.iter().rev().find_map(|f| f.2.clone());
            m.runs.push(MarkupRun {
                text: line.trim_end_matches('\r').to_string(),
                bold: st.bold > 0,
                italic: st.italic > 0,
                underline: st.underline > 0,
                strike: st.strike > 0,
                color,
                size,
                face,
                link: st.link,
                line_break: false,
            });
        }
    };
    let mut rest = src;
    while !rest.is_empty() {
        let Some(lt) = rest.find('<') else {
            let t = decode_entities(rest);
            if st.link.is_some() {
                link_text.push_str(&t);
            }
            push(&mut m, &st, &t);
            break;
        };
        if lt > 0 {
            let t = decode_entities(&rest[..lt]);
            if st.link.is_some() {
                link_text.push_str(&t);
            }
            push(&mut m, &st, &t);
        }
        let Some(gt) = rest[lt..].find('>') else {
            // A lone `<`: text.
            push(&mut m, &st, &rest[lt..]);
            break;
        };
        let tag = rest[lt + 1..lt + gt].trim();
        rest = &rest[lt + gt + 1..];
        let closing = tag.starts_with('/');
        let tag = tag.trim_start_matches('/').trim_end_matches('/').trim();
        let (name, body) = match tag.find(|c: char| c.is_ascii_whitespace() || c == '=') {
            Some(i) => (&tag[..i], &tag[i..]),
            None => (tag, ""),
        };
        let name = name.to_ascii_lowercase();
        let dec = |n: &mut u32| *n = n.saturating_sub(1);
        match (name.as_str(), closing) {
            ("b" | "strong", false) => st.bold += 1,
            ("b" | "strong", true) => dec(&mut st.bold),
            ("i" | "em", false) => st.italic += 1,
            ("i" | "em", true) => dec(&mut st.italic),
            ("u", false) => st.underline += 1,
            ("u", true) => dec(&mut st.underline),
            ("s" | "strike", false) => st.strike += 1,
            ("s" | "strike", true) => dec(&mut st.strike),
            ("br", _) => m.runs.push(MarkupRun {
                line_break: true,
                ..Default::default()
            }),
            ("font", false) => {
                let attrs = tag_attrs(body);
                let get = |k: &str| attrs.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
                st.fonts.push((
                    get("color").and_then(parse_markup_color),
                    get("size").and_then(|v| v.trim().parse().ok()),
                    get("face").map(str::to_string),
                ));
            }
            ("color", false) => {
                let v = body
                    .trim()
                    .trim_start_matches('=')
                    .trim()
                    .trim_matches(|c| c == '"' || c == '\'');
                st.fonts.push((parse_markup_color(v), None, None));
            }
            ("font" | "color", true) => {
                st.fonts.pop();
            }
            ("a", false) => {
                let attrs = tag_attrs(body);
                let href = attrs
                    .iter()
                    .find(|(n, _)| n == "href")
                    .map(|(_, v)| v.clone());
                link_has_href = href.is_some();
                m.links.push(href.unwrap_or_default());
                st.link = Some(m.links.len() - 1);
                link_text.clear();
            }
            ("a", true) => {
                if let Some(l) = st.link.take()
                    && !link_has_href
                {
                    m.links[l] = std::mem::take(&mut link_text);
                }
            }
            _ => {}
        }
    }
    if let Some(l) = st.link
        && !link_has_href
    {
        m.links[l] = link_text;
    }
    m
}

/// The caption without its tags (what a screen reader or a hint shows).
pub fn markup_plain_text(src: &str) -> String {
    parse_markup(src)
        .runs
        .iter()
        .map(|r| if r.line_break { "\n" } else { r.text.as_str() })
        .collect()
}

// ---------------------------------------------------------------------------
// Layout
// ---------------------------------------------------------------------------

/// A laid-out piece of a markup caption.
#[derive(Clone, Debug, PartialEq)]
pub struct MarkupFragment {
    pub rect: Rect,
    pub text: String,
    pub font: Font,
    pub color: Option<Color>,
    pub link: Option<usize>,
}

fn run_font(base: &Font, r: &MarkupRun) -> Font {
    let mut f = base.clone();
    if r.bold {
        f.style.include(FontStyle::Bold);
    }
    if r.italic {
        f.style.include(FontStyle::Italic);
    }
    if r.underline || r.link.is_some() {
        f.style.include(FontStyle::Underline);
    }
    if r.strike {
        f.style.include(FontStyle::StrikeOut);
    }
    if let Some(s) = r.size {
        f.size = s;
    }
    if let Some(face) = &r.face {
        f.name = face.clone();
    }
    f
}

/// Lays `m` out in `r` (wrapping at its width when `wrap`), aligned.
/// Returns the fragments and the size of the text.
pub fn layout_markup(
    m: &Markup,
    metrics: &dyn TextMetrics,
    font: &Font,
    r: Rect,
    wrap: bool,
    alignment: Alignment,
    layout: TextLayout,
) -> (Vec<MarkupFragment>, Size) {
    let mut lines: Vec<(Vec<MarkupFragment>, i32, i32)> = Vec::new(); // fragments, width, height
    let mut cur: Vec<MarkupFragment> = Vec::new();
    let mut x = 0;
    let base_h = metrics.text_height(font);
    let mut line_h = 0;
    let finish = |lines: &mut Vec<(Vec<MarkupFragment>, i32, i32)>,
                  cur: &mut Vec<MarkupFragment>,
                  x: &mut i32,
                  line_h: &mut i32| {
        // Trailing blanks do not count for alignment.
        while cur.last().is_some_and(|f| f.text.trim().is_empty()) && cur.len() > 1 {
            cur.pop();
        }
        let w = cur.last().map_or(0, |f| f.rect.right);
        lines.push((
            std::mem::take(cur),
            w,
            if *line_h > 0 { *line_h } else { base_h },
        ));
        *x = 0;
        *line_h = 0;
    };
    for run in &m.runs {
        if run.line_break {
            finish(&mut lines, &mut cur, &mut x, &mut line_h);
            continue;
        }
        let f = run_font(font, run);
        let h = metrics.text_height(&f);
        // Words with the blanks after them.
        let mut tokens: Vec<&str> = Vec::new();
        let mut start = 0;
        let bytes = run.text.as_bytes();
        for i in 0..bytes.len() {
            if bytes[i] == b' ' && (i + 1 == bytes.len() || bytes[i + 1] != b' ') {
                tokens.push(&run.text[start..=i]);
                start = i + 1;
            }
        }
        if start < run.text.len() {
            tokens.push(&run.text[start..]);
        }
        for tok in tokens {
            let w = metrics.text_width(tok, &f);
            let word_w = metrics.text_width(tok.trim_end(), &f);
            if wrap && x > 0 && x + word_w > r.width() {
                finish(&mut lines, &mut cur, &mut x, &mut line_h);
                if tok.trim().is_empty() {
                    continue;
                }
            }
            line_h = line_h.max(h);
            // One fragment per token keeps the hit test exact; consecutive
            // tokens of a run are merged.
            match cur.last_mut() {
                Some(last)
                    if last.link == run.link
                        && last.font == f
                        && last.color == run.color
                        && last.rect.right == x =>
                {
                    last.text.push_str(tok);
                    last.rect.right = x + w;
                    last.rect.bottom = last.rect.top + h;
                }
                _ => cur.push(MarkupFragment {
                    rect: Rect::new(x, 0, x + w, h),
                    text: tok.to_string(),
                    font: f.clone(),
                    color: run.color,
                    link: run.link,
                }),
            }
            x += w;
        }
    }
    if !cur.is_empty() || lines.is_empty() {
        finish(&mut lines, &mut cur, &mut x, &mut line_h);
    }
    let total_h: i32 = lines.iter().map(|l| l.2).sum();
    let total_w = lines.iter().map(|l| l.1).max().unwrap_or(0);
    let mut y = match layout {
        TextLayout::Top => r.top,
        TextLayout::Center => r.top + (r.height() - total_h) / 2,
        TextLayout::Bottom => r.bottom - total_h,
    };
    let mut out = Vec::new();
    for (frags, w, h) in lines {
        let dx = r.left
            + match alignment {
                Alignment::LeftJustify => 0,
                Alignment::Center => (r.width() - w) / 2,
                Alignment::RightJustify => r.width() - w,
            };
        for mut f in frags {
            let fh = f.rect.height();
            // Bottom-aligned in the line: a common baseline for mixed sizes.
            f.rect = Rect::new(f.rect.left + dx, y + h - fh, f.rect.right + dx, y + h);
            out.push(f);
        }
        y += h;
    }
    (out, Size::new(total_w, total_h))
}

// ---------------------------------------------------------------------------
// The controls
// ---------------------------------------------------------------------------

/// `OnLinkClick`: the link's target (`href`, or its text without one).
#[derive(Clone, Debug, PartialEq)]
pub struct LinkClickArgs {
    pub link: String,
    /// The link's index in the caption, from 0.
    pub index: usize,
}

/// The default color of links.
pub const LINK_COLOR: Color = Color::Rgb(0, 102, 204);

/// A link color left at its default follows a dark style (`clHotLight`).
fn themed_link(c: Color, default: Color) -> Color {
    // High contrast: links are `clHotLight`, whatever color was asked for.
    if crate::visuals::hc() {
        return Color::System(SystemColor::HotLight);
    }
    if c == default {
        crate::graphics::themed_color(
            c,
            Color::System(SystemColor::HotLight),
            Color::WINDOW_TEXT,
            0.0,
        )
    } else {
        c
    }
}
/// The color of the link under the mouse.
pub const LINK_HOT_COLOR: Color = Color::Rgb(0, 51, 153);

/// What `MarkupLabel` and `LinkLabel` share.
#[derive(Debug)]
pub struct MarkupCore {
    pub(crate) alignment: Alignment,
    pub(crate) layout: TextLayout,
    pub(crate) word_wrap: bool,
    pub(crate) transparent: bool,
    pub(crate) link_color: Color,
    pub(crate) hot_link_color: Color,
    parsed: RefCell<Option<(String, Markup)>>,
    /// The fragments of the last paint (for hit testing).
    painted: RefCell<Vec<MarkupFragment>>,
    hot: Option<usize>,
    down_link: Option<usize>,
    /// The link with the keyboard focus (when the label has it: `TabStop`).
    focus_link: usize,
}

impl Default for MarkupCore {
    fn default() -> Self {
        MarkupCore {
            alignment: Alignment::LeftJustify,
            layout: TextLayout::Top,
            word_wrap: false,
            transparent: true,
            link_color: LINK_COLOR,
            hot_link_color: LINK_HOT_COLOR,
            parsed: RefCell::new(None),
            painted: RefCell::new(Vec::new()),
            hot: None,
            down_link: None,
            focus_link: 0,
        }
    }
}

impl MarkupCore {
    /// The parsed caption (cached until it changes).
    pub fn markup(&self, caption: &str) -> Markup {
        let mut p = self.parsed.borrow_mut();
        match &*p {
            Some((src, m)) if src == caption => m.clone(),
            _ => {
                let m = parse_markup(caption);
                *p = Some((caption.to_string(), m.clone()));
                m
            }
        }
    }
    fn fragments(&self, ctl: &ControlBase, metrics: &dyn TextMetrics) -> Vec<MarkupFragment> {
        let painted = self.painted.borrow();
        if !painted.is_empty() {
            return painted.clone();
        }
        let r = Rect::bounds(0, 0, ctl.width(), ctl.height());
        layout_markup(
            &self.markup(ctl.caption()),
            metrics,
            ctl.font(),
            r,
            self.word_wrap,
            self.alignment,
            self.layout,
        )
        .0
    }
    /// The link at `p` (client coordinates).
    pub fn link_at(&self, ctl: &ControlBase, metrics: &dyn TextMetrics, p: Point) -> Option<usize> {
        self.fragments(ctl, metrics)
            .into_iter()
            .find(|f| f.link.is_some() && f.rect.contains(p))
            .and_then(|f| f.link)
    }
    fn preferred(&self, ctl: &ControlBase, m: &dyn TextMetrics) -> Size {
        let w = if self.word_wrap && ctl.width() > 0 {
            ctl.width()
        } else {
            i32::MAX / 4
        };
        let (_, s) = layout_markup(
            &self.markup(ctl.caption()),
            m,
            ctl.font(),
            Rect::new(0, 0, w, 0),
            self.word_wrap,
            Alignment::LeftJustify,
            TextLayout::Top,
        );
        Size::new(
            if self.word_wrap && ctl.width() > 0 {
                ctl.width()
            } else {
                s.cx
            },
            s.cy,
        )
    }
    fn paint(&self, ctl: &ControlBase, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, ctl.width(), ctl.height());
        if !self.transparent {
            c.fill_rect(r, info.color);
        }
        let base = if info.enabled {
            info.font.color
        } else {
            Color::GRAY_TEXT
        };
        let base = if base == Color::DEFAULT {
            Color::WINDOW_TEXT
        } else {
            base
        };
        let (frags, _) = layout_markup(
            &self.markup(ctl.caption()),
            c,
            &info.font,
            r,
            self.word_wrap,
            self.alignment,
            self.layout,
        );
        let coarse = c.character_cell().is_some();
        for f in &frags {
            let color = match (f.link, info.enabled) {
                (Some(l), true) if self.hot == Some(l) => {
                    themed_link(self.hot_link_color, LINK_HOT_COLOR)
                }
                (Some(_), true) => themed_link(self.link_color, LINK_COLOR),
                // High contrast: no colors of the text's own.
                _ => f
                    .color
                    .filter(|_| info.enabled && !crate::visuals::hc())
                    .unwrap_or(base),
            };
            c.text_out(f.rect.top_left(), &f.text, &f.font, color);
            // Canvases that ignore the font's underline still mark links.
            if coarse && f.link.is_some() {
                continue;
            }
            if f.font.style.contains(FontStyle::StrikeOut) {
                let y = (f.rect.top + f.rect.bottom) / 2;
                c.line(
                    Point::new(f.rect.left, y),
                    Point::new(f.rect.left + c.text_width(f.text.trim_end(), &f.font), y),
                    color,
                    PenStyle::Solid,
                );
            }
        }
        // The keyboard focus: a ring round the focused link.
        if crate::visuals::focus_visible(info) && !coarse {
            let link = self
                .focus_link
                .min(self.markup(ctl.caption()).links.len().saturating_sub(1));
            let mut area: Option<Rect> = None;
            for f in frags.iter().filter(|f| f.link == Some(link)) {
                let fr = Rect::new(
                    f.rect.left,
                    f.rect.top,
                    f.rect.left + c.text_width(f.text.trim_end(), &f.font),
                    f.rect.bottom,
                );
                area = Some(area.map_or(fr, |a| a.union(&fr)));
            }
            if let Some(a) = area {
                crate::visuals::draw_focus_ring(c, a.inflate(3, 1).intersect(&r), 2);
            }
        }
        *self.painted.borrow_mut() = frags;
    }
}

macro_rules! markup_label {
    ($(#[$m:meta])* $name:ident, $class:literal, $wrap:expr) => {
        $(#[$m])*
        #[derive(Debug)]
        pub struct $name {
            pub ctl: ControlBase,
            pub(crate) core: MarkupCore,
            /// `OnLinkClick`: a link was clicked.
            pub on_link_click: Event<LinkClickArgs>,
        }

        impl Default for $name {
            fn default() -> Self {
                let mut ctl = ControlBase::with_size(65, 17);
                ctl.auto_size = true;
                $name { ctl, core: MarkupCore { word_wrap: $wrap, ..Default::default() }, on_link_click: Event::new() }
            }
        }

        impl $name {
            pub fn caption(&self) -> &str {
                self.ctl.caption()
            }
            /// `Caption`: the markup text.
            pub fn set_caption(&mut self, s: impl Into<String>) {
                self.ctl.set_caption(s);
                self.core.painted.borrow_mut().clear();
            }
            /// `Alignment`: horizontal placement of each line.
            pub fn alignment(&self) -> Alignment {
                self.core.alignment
            }
            pub fn set_alignment(&mut self, v: Alignment) {
                self.core.alignment = v;
                self.changed();
            }
            /// `Layout`: vertical placement of the text.
            pub fn layout(&self) -> TextLayout {
                self.core.layout
            }
            pub fn set_layout(&mut self, v: TextLayout) {
                self.core.layout = v;
                self.changed();
            }
            /// `WordWrap`: wrap at the control's width.
            pub fn word_wrap(&self) -> bool {
                self.core.word_wrap
            }
            pub fn set_word_wrap(&mut self, v: bool) {
                self.core.word_wrap = v;
                self.ctl.mark_dirty(Dirty::LAYOUT);
                self.changed();
            }
            /// `Transparent`: show the parent through the label.
            pub fn transparent(&self) -> bool {
                self.core.transparent
            }
            pub fn set_transparent(&mut self, v: bool) {
                self.core.transparent = v;
                self.changed();
            }
            /// `LinkColor`: the color of links.
            pub fn link_color(&self) -> Color {
                self.core.link_color
            }
            pub fn set_link_color(&mut self, v: Color) {
                self.core.link_color = v;
                self.changed();
            }
            /// `HotLinkColor`: the color of the link under the mouse.
            pub fn hot_link_color(&self) -> Color {
                self.core.hot_link_color
            }
            pub fn set_hot_link_color(&mut self, v: Color) {
                self.core.hot_link_color = v;
                self.changed();
            }
            fn changed(&mut self) {
                self.core.painted.borrow_mut().clear();
                self.ctl.mark_dirty(Dirty::PAINT);
            }
            /// The parsed caption.
            pub fn markup(&self) -> Markup {
                self.core.markup(self.ctl.caption())
            }
            /// The link under `p` (client coordinates), if any.
            pub fn link_at(&self, metrics: &dyn TextMetrics, p: Point) -> Option<usize> {
                self.core.link_at(&self.ctl, metrics, p)
            }
            /// The caption without tags.
            pub fn plain_text(&self) -> String {
                markup_plain_text(self.ctl.caption())
            }
            /// Fires `OnLinkClick` for link `index`.
            pub fn click_link(&mut self, app: &mut App, index: usize) {
                let Some(link) = self.markup().links.get(index).cloned() else { return };
                let mut args = LinkClickArgs { link, index };
                crate::fire!(self.on_link_click, app, self, &mut args);
            }
        }

        crate::impl_component!($name, class = $class, control = ctl);
        impl Component for $name {}

        impl Control for $name {
            fn accepts_children(&self) -> bool {
                false
            }
            fn data_value(&self) -> Option<String> {
                Some(self.caption().to_string())
            }
            fn set_data_value(&mut self, value: &str) {
                self.set_caption(value);
            }
            fn text_changed(&mut self, _app: &mut App) {
                self.core.painted.borrow_mut().clear();
            }
            fn resize(&mut self, app: &mut App) {
                self.core.painted.borrow_mut().clear();
                if !self.ctl.base.is_loading() {
                    crate::fire!(self.ctl.on_resize, app, self, &mut ());
                }
            }
            fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
                Some(self.core.preferred(&self.ctl, m))
            }
            fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
                crate::fire!(self.ctl.on_mouse_move, app, self, args);
                let hot = self.core.link_at(&self.ctl, app.metrics(), Point::new(args.x, args.y));
                if hot != self.core.hot {
                    self.core.hot = hot;
                    self.ctl.invalidate();
                }
            }
            fn mouse_leave(&mut self, app: &mut App) {
                if self.core.hot.take().is_some() {
                    self.ctl.invalidate();
                }
                crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
            }
            fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
                self.core.down_link = if args.button == MouseButton::Left { self.core.link_at(&self.ctl, app.metrics(), Point::new(args.x, args.y)) } else { None };
                crate::fire!(self.ctl.on_mouse_down, app, self, args);
            }
            fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
                // Arrows move between links while there are several.
                matches!(key, VirtualKey::LEFT | VirtualKey::RIGHT | VirtualKey::UP | VirtualKey::DOWN) && self.markup().links.len() > 1
            }
            fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
                crate::fire!(self.ctl.on_key_down, app, self, args);
                let n = self.markup().links.len();
                if n == 0 {
                    return;
                }
                let cur = self.core.focus_link.min(n - 1);
                match args.key {
                    Some(VirtualKey::RETURN) | Some(VirtualKey::SPACE) => {
                        args.key = None;
                        self.click_link(app, cur);
                    }
                    Some(VirtualKey::LEFT) | Some(VirtualKey::UP) => {
                        args.key = None;
                        self.core.focus_link = cur.saturating_sub(1);
                        self.ctl.invalidate();
                    }
                    Some(VirtualKey::RIGHT) | Some(VirtualKey::DOWN) => {
                        args.key = None;
                        self.core.focus_link = (cur + 1).min(n - 1);
                        self.ctl.invalidate();
                    }
                    _ => {}
                }
            }
            fn click(&mut self, app: &mut App) {
                match self.core.down_link.take() {
                    Some(l) => self.click_link(app, l),
                    None => crate::fire!(self.ctl.on_click, app, self, &mut ()),
                }
            }
            fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
                self.core.paint(&self.ctl, c, info);
            }
        }

        crate::published! {
            impl $name {
                @base ctl;
                Caption: Str { get(s) s.ctl.caption().to_string(); set(s, v) s.set_caption(v); }
                Alignment: Ident { get(s) s.core.alignment; set(s, v) s.set_alignment(v); }
                Layout: Ident { get(s) s.core.layout; set(s, v) s.set_layout(v); }
                WordWrap: Bool { get(s) s.core.word_wrap; set(s, v) s.set_word_wrap(v); }
                Transparent: Bool { get(s) s.core.transparent; set(s, v) s.set_transparent(v); }
                LinkColor: Color { get(s) s.core.link_color; set(s, v) s.set_link_color(v); }
                HotLinkColor: Color { get(s) s.core.hot_link_color; set(s, v) s.set_hot_link_color(v); }
                OnLinkClick: Event (on_link_click);
            }
        }
    };
}

markup_label!(
    /// `MarkupLabel`: a label with bold/italic/color/size markup and links.
    MarkupLabel,
    "MarkupLabel",
    false
);
markup_label!(
    /// `LinkLabel` (VCL `TLinkLabel`): the same control under the VCL name,
    /// used for `<a href="...">` captions.
    LinkLabel,
    "LinkLabel",
    false
);

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<MarkupLabel>();
    classes.register::<LinkLabel>();
    crate::event::register_args_type::<LinkClickArgs>("ccl::markuplabel::LinkClickArgs");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphics::MonospaceMetrics;

    #[test]
    fn parses_styles_links_and_entities() {
        let m = parse_markup(
            "Hi <b>bold <i>both</i></b> &amp; <a href=\"x:1\">go</a><br><font color=\"#FF0000\" size=14>red</font> <a>me</a>",
        );
        let texts: Vec<_> = m
            .runs
            .iter()
            .map(|r| (r.text.as_str(), r.bold, r.italic, r.link, r.line_break))
            .collect();
        assert_eq!(texts[0], ("Hi ", false, false, None, false));
        assert_eq!(texts[1], ("bold ", true, false, None, false));
        assert_eq!(texts[2], ("both", true, true, None, false));
        assert_eq!(texts[3], (" & ", false, false, None, false));
        assert_eq!(texts[4], ("go", false, false, Some(0), false));
        assert!(m.runs[5].line_break);
        assert_eq!(
            (m.runs[6].color, m.runs[6].size),
            (Some(Color::Rgb(255, 0, 0)), Some(14))
        );
        assert_eq!(m.links, vec!["x:1".to_string(), "me".to_string()]);
        assert_eq!(markup_plain_text("a<b>b</b>&lt;"), "ab<");
        assert_eq!(
            decode_entities("&#128512;&#x41;&#X42;&bogus"),
            "\u{1F600}AB&bogus"
        );
        assert_eq!(parse_markup_color("red"), Some(Color::Rgb(255, 0, 0)));
        assert_eq!(parse_markup_color("clBlue"), Some(Color::Rgb(0, 0, 255)));
    }

    #[test]
    fn wraps_and_aligns() {
        let mm = MonospaceMetrics {
            cell: Size::new(8, 16),
        };
        let m = parse_markup("one two three");
        let (frags, size) = layout_markup(
            &m,
            &mm,
            &Font::default(),
            Rect::new(0, 0, 80, 100),
            true,
            Alignment::LeftJustify,
            TextLayout::Top,
        );
        // "one two " fits in 10 cells; "three" goes on line 2.
        assert_eq!(size, Size::new(64, 32));
        assert_eq!(frags.last().unwrap().rect.top, 16);
        let (frags, _) = layout_markup(
            &m,
            &mm,
            &Font::default(),
            Rect::new(0, 0, 200, 16),
            false,
            Alignment::RightJustify,
            TextLayout::Top,
        );
        assert_eq!(frags.last().unwrap().rect.right, 200);
    }
}
