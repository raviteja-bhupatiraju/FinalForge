//! Decorations: marks an IDE puts on lines without touching the text.
//!
//! * gutter marks: a glyph per line in the glyph margin (breakpoints, the
//!   execution pointer, test status, run glyphs) or a bar at its right edge
//!   (source control changes); clicks in the gutter fire
//!   [`CodeEdit::on_gutter_click`](super::CodeEdit::on_gutter_click), and
//!   a draggable mark (the execution pointer) dragged to another line fires
//!   [`CodeEdit::on_gutter_drag`](super::CodeEdit::on_gutter_drag);
//! * line backgrounds: the whole row tinted (the current execution line,
//!   coverage, diff);
//! * ghost text: dimmed text after the end of a line (blame, inline values,
//!   error lens, AI suggestions);
//! * virtual lines: rows of text above a line that are not part of the
//!   document (code lens); clicks fire
//!   [`CodeEdit::on_virtual_line_click`](super::CodeEdit::on_virtual_line_click);
//! * overview marks: ticks on the overview ruler beside the scroll bar.
//!
//! Decorations come in named layers (`"debug"`, `"git"`, `"tests"`, ...):
//! each owner replaces or clears its own layer with
//! [`CodeEdit::set_decorations`](super::CodeEdit::set_decorations), so
//! features never overwrite each other.  Lines follow edits like the other
//! markers (a breakpoint stays on its statement when lines are inserted
//! above it).  Painting is deliberately simple; nothing is painted on
//! character widgetsets except virtual lines, ghost text and backgrounds.

use crate::types::*;

/// The shape of a gutter mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum GutterGlyph {
    /// A filled circle (a breakpoint).
    #[default]
    Dot,
    /// A circle outline (a disabled breakpoint).
    Ring,
    /// A filled diamond (a logpoint, a conditional breakpoint).
    Diamond,
    /// A right-pointing arrow (the execution pointer).
    Arrow,
    /// A right-pointing triangle (run a test or a `main`).
    Run,
    /// A filled square.
    Square,
    /// A vertical bar at the right edge of the margin (a changed line).
    Bar,
    /// A short horizontal wedge at the bottom of the line (deleted lines
    /// below).
    Wedge,
    /// One character.
    Char(char),
}

/// A glyph in the gutter on one line.
#[derive(Clone, Debug, PartialEq)]
pub struct GutterMark {
    pub line: usize,
    pub glyph: GutterGlyph,
    pub color: Color,
    /// What the mark means (for tooltips and tests).
    pub tooltip: String,
    /// The owner's own id of the mark (a breakpoint id, a test index).
    pub tag: u64,
    /// The mouse can drag it to another line (the execution pointer: Set
    /// Next Statement); see [`GutterDragArgs`].
    pub draggable: bool,
}

impl GutterMark {
    pub fn new(line: usize, glyph: GutterGlyph, color: Color) -> Self {
        GutterMark {
            line,
            glyph,
            color,
            tooltip: String::new(),
            tag: 0,
            draggable: false,
        }
    }
    pub fn with_tooltip(mut self, t: impl Into<String>) -> Self {
        self.tooltip = t.into();
        self
    }
    pub fn with_tag(mut self, tag: u64) -> Self {
        self.tag = tag;
        self
    }
    /// The mouse can drag it to another line ([`GutterDragArgs`]).
    pub fn draggable(mut self) -> Self {
        self.draggable = true;
        self
    }
}

/// A tinted line.
#[derive(Clone, Debug, PartialEq)]
pub struct LineBackground {
    pub line: usize,
    pub color: Color,
}

/// Text shown after the end of a line, or inside it (an inline
/// completion: the rest of the line moves right to make room).
#[derive(Clone, Debug, PartialEq)]
pub struct GhostText {
    pub line: usize,
    pub text: String,
    /// `None`: the inlay hint color.
    pub color: Option<Color>,
    pub italic: bool,
    /// `None`: after the end of the line; `Some(col)`: before column
    /// `col` (the caret stays before it).
    pub col: Option<usize>,
}

impl GhostText {
    pub fn new(line: usize, text: impl Into<String>) -> Self {
        GhostText {
            line,
            text: text.into(),
            color: None,
            italic: true,
            col: None,
        }
    }
    /// Ghost text inside `line`, before column `col`.
    pub fn at(line: usize, col: usize, text: impl Into<String>) -> Self {
        GhostText {
            col: Some(col),
            ..GhostText::new(line, text)
        }
    }
}

/// A row of text above `line` that is not part of the document.
#[derive(Clone, Debug, PartialEq)]
pub struct VirtualLine {
    pub line: usize,
    pub text: String,
    /// `None`: the inlay hint color.
    pub color: Option<Color>,
    pub tag: u64,
    /// Clickable parts (`Run | 3 references`): character ranges of `text`
    /// with their own tags; a click on one reports its tag.
    pub parts: Vec<(usize, usize, u64)>,
}

impl VirtualLine {
    pub fn new(line: usize, text: impl Into<String>) -> Self {
        VirtualLine {
            line,
            text: text.into(),
            color: None,
            tag: 0,
            parts: Vec::new(),
        }
    }
    pub fn with_tag(mut self, tag: u64) -> Self {
        self.tag = tag;
        self
    }
    /// A row of parts joined by ` | `, each clickable with its tag.
    pub fn from_parts(line: usize, parts: &[(String, u64)]) -> Self {
        let mut v = VirtualLine::new(line, "");
        for (i, (t, tag)) in parts.iter().enumerate() {
            if i > 0 {
                v.text.push_str(" | ");
            }
            let a = v.text.chars().count();
            v.text.push_str(t);
            v.parts.push((a, a + t.chars().count(), *tag));
        }
        v.tag = parts.first().map_or(0, |p| p.1);
        v
    }
    /// The tag of the part at character `i` (the line's tag between parts
    /// or without any).
    pub fn tag_at(&self, i: usize) -> u64 {
        self.part_at(i).map_or(self.tag, |k| self.parts[k].2)
    }
    /// The index (in `parts`) of the part at character `i`.
    pub fn part_at(&self, i: usize) -> Option<usize> {
        self.parts.iter().position(|(a, b, _)| i >= *a && i < *b)
    }
}

/// Where on the overview ruler a mark goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum OverviewLane {
    Left,
    #[default]
    Center,
    Right,
    Full,
}

/// A tick on the overview ruler.
#[derive(Clone, Debug, PartialEq)]
pub struct OverviewMark {
    pub line: usize,
    pub color: Color,
    pub lane: OverviewLane,
}

/// How a range mark's underline is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MarkStyle {
    #[default]
    Solid,
    Wavy,
    Dotted,
}

/// What a range mark means; the theme gives each role its color.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MarkRole {
    Live,
    BorrowShared,
    BorrowMut,
    Moved,
    Conflict,
    Related,
}

/// A range mark's color: a role the theme colors, or a fixed color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MarkColor {
    Role(MarkRole),
    Rgb(Color),
}

/// A colored underline over a text range, with optional hover text.  Where marks overlap the highest `priority`
/// wins; on a tie the later layer, then the later mark in its layer.
#[derive(Clone, Debug, PartialEq)]
pub struct RangeMark {
    pub range: TextRange,
    pub color: MarkColor,
    pub style: MarkStyle,
    pub hover: String,
    pub priority: i32,
}

impl RangeMark {
    /// A mark of `role` over `range`, without hover text, priority 0.
    pub fn new(range: TextRange, role: MarkRole, style: MarkStyle) -> Self {
        RangeMark {
            range,
            color: MarkColor::Role(role),
            style,
            hover: String::new(),
            priority: 0,
        }
    }
    pub fn with_hover(mut self, h: impl Into<String>) -> Self {
        self.hover = h.into();
        self
    }
    pub fn with_priority(mut self, p: i32) -> Self {
        self.priority = p;
        self
    }
}

/// The part of one line a range mark wins: columns `start..end`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarkSegment {
    pub start: usize,
    pub end: usize,
    pub color: MarkColor,
    pub style: MarkStyle,
}

/// One layer of decorations.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Decorations {
    pub gutter: Vec<GutterMark>,
    pub backgrounds: Vec<LineBackground>,
    pub ghost: Vec<GhostText>,
    pub virtual_lines: Vec<VirtualLine>,
    pub overview: Vec<OverviewMark>,
    /// Colored underlines over text ranges (moved with edits by position, not by line).
    pub marks: Vec<RangeMark>,
}

impl Decorations {
    pub fn is_empty(&self) -> bool {
        self.gutter.is_empty()
            && self.backgrounds.is_empty()
            && self.ghost.is_empty()
            && self.virtual_lines.is_empty()
            && self.overview.is_empty()
            && self.marks.is_empty()
    }

    /// Calls `f` on every line number held.
    pub(crate) fn lines_mut(&mut self, mut f: impl FnMut(&mut usize)) {
        self.gutter.iter_mut().for_each(|m| f(&mut m.line));
        self.backgrounds.iter_mut().for_each(|m| f(&mut m.line));
        self.ghost.iter_mut().for_each(|m| f(&mut m.line));
        self.virtual_lines.iter_mut().for_each(|m| f(&mut m.line));
        self.overview.iter_mut().for_each(|m| f(&mut m.line));
    }
}

/// The part of the gutter clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GutterArea {
    /// The glyph margin (breakpoints).
    Glyph,
    Numbers,
    /// The fold chevrons.
    Fold,
}

/// A click in the gutter.  Setting `handled` skips the editor's own
/// action (selecting the line, toggling a fold).
#[derive(Clone, Debug)]
pub struct GutterClickArgs {
    pub line: usize,
    pub button: MouseButton,
    pub area: GutterArea,
    pub shift: ShiftState,
    /// The marks on the line: `(layer, tag)`.
    pub marks: Vec<(String, u64)>,
    pub handled: bool,
}

/// A draggable gutter mark was dragged from line `from` to line `to` (a
/// press and release on the same line is a click instead).  The editor
/// moves nothing itself: the owner moves the mark (or not) in its layer.
#[derive(Clone, Debug)]
pub struct GutterDragArgs {
    pub layer: String,
    pub tag: u64,
    pub from: usize,
    pub to: usize,
}

/// A press on a draggable mark, until the mouse is released.
#[derive(Clone, Debug)]
pub(crate) struct GutterDrag {
    pub layer: String,
    pub mark: GutterMark,
    /// The line under the mouse now.
    pub to: usize,
    /// The click it is if the mouse is released on the same line.
    pub click: GutterClickArgs,
}

/// A click on a virtual line.
#[derive(Clone, Debug)]
pub struct VirtualLineClickArgs {
    /// The line it stands above.
    pub line: usize,
    pub layer: String,
    pub tag: u64,
    pub text: String,
    pub button: MouseButton,
    /// The part clicked (an index in [`VirtualLine::parts`]); `None`:
    /// between parts, or a line without any.
    pub part: Option<usize>,
}

/// A click on the ghost text at the end of a line (a "newer version" hint).
#[derive(Clone, Debug)]
pub struct GhostClickArgs {
    pub line: usize,
    /// The text of the ghost texts after the end of the line, joined.
    pub text: String,
}

/// What a display row shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    /// A document line.
    Line(usize),
    /// The `index`-th virtual line above `line`.
    Virtual { line: usize, index: usize },
}

use std::cell::Ref;

use super::*;

impl CodeDoc {
    /// Replaces the decorations of `layer` (an empty set removes it);
    /// `false` when nothing changed (an empty set for a layer not set).
    pub fn set_decorations(&mut self, layer: &str, d: Decorations) -> bool {
        if let Some((_, generation)) = self
            .tracked_layers
            .iter_mut()
            .find(|(name, _)| name == layer)
        {
            *generation = generation.wrapping_add(1);
        }
        let i = self.decorations.iter().position(|(n, _)| n == layer);
        match (i, d.is_empty()) {
            (Some(i), true) => {
                self.decorations.remove(i);
            }
            (Some(i), false) => self.decorations[i].1 = d,
            (None, false) => self.decorations.push((layer.to_string(), d)),
            (None, true) => return false,
        }
        self.touch();
        self.refresh_virtual_rows();
        true
    }

    /// The decorations of `layer`.
    pub fn decorations(&self, layer: &str) -> Option<&Decorations> {
        self.decorations
            .iter()
            .find(|(n, _)| n == layer)
            .map(|(_, d)| d)
    }

    /// Moves every layer's range marks through an edit (`sp..ep` became `sp..ne`); a mark whose text is gone is
    /// dropped.  Nothing to do (and no work) when no layer has marks.
    pub(super) fn shift_range_marks(&mut self, sp: TextPos, ep: TextPos, ne: TextPos) {
        if self.decorations.iter().all(|(_, d)| d.marks.is_empty()) {
            return;
        }
        let map = |p: TextPos| super::doc::map_pos(p, sp, ep, ne);
        for (_, d) in &mut self.decorations {
            d.marks.retain_mut(|m| {
                let was_empty = m.range.start == m.range.end;
                m.range = TextRange::new(map(m.range.start), map(m.range.end));
                was_empty || m.range.start != m.range.end
            });
        }
    }

    /// The range marks' segments on `line` (`len` characters long): at every column the winning mark, adjacent
    /// columns with the same look merged, sorted by column.
    pub(super) fn mark_segments(&self, line: usize, len: usize) -> Vec<MarkSegment> {
        // (start, end, priority, order, color, style); `order` grows with the layer and the mark in it.
        let mut cands = Vec::new();
        for (order, m) in self
            .decorations
            .iter()
            .flat_map(|(_, d)| &d.marks)
            .enumerate()
        {
            let (s, e) = (m.range.start, m.range.end);
            if line < s.line || line > e.line {
                continue;
            }
            let (a, b) = if s == e {
                let a = s.col.min(len);
                (a, a + 1)
            } else {
                let a = if line == s.line { s.col } else { 0 };
                let b = if line == e.line { e.col } else { len };
                (a.min(len), b.min(len))
            };
            if a < b {
                cands.push((a, b, m.priority, order, m.color, m.style));
            }
        }
        if cands.is_empty() {
            return Vec::new();
        }
        let mut cuts: Vec<usize> = cands.iter().flat_map(|c| [c.0, c.1]).collect();
        cuts.sort_unstable();
        cuts.dedup();
        let mut out: Vec<MarkSegment> = Vec::new();
        for w in cuts.windows(2) {
            let (a, b) = (w[0], w[1]);
            let Some(c) = cands
                .iter()
                .filter(|c| c.0 <= a && b <= c.1)
                .max_by_key(|c| (c.2, c.3))
            else {
                continue;
            };
            match out.last_mut() {
                Some(last) if last.end == a && last.color == c.4 && last.style == c.5 => {
                    last.end = b
                }
                _ => out.push(MarkSegment {
                    start: a,
                    end: b,
                    color: c.4,
                    style: c.5,
                }),
            }
        }
        out
    }

    /// The range marks with hover text at `p`, every layer, highest priority first: `(layer, mark)`.
    pub(super) fn marks_at(&self, p: TextPos) -> Vec<(&str, &RangeMark)> {
        let mut v: Vec<(&str, &RangeMark)> = self
            .decorations
            .iter()
            .flat_map(|(n, d)| d.marks.iter().map(move |m| (n.as_str(), m)))
            .filter(|(_, m)| {
                let (s, e) = (m.range.start, m.range.end);
                !m.hover.is_empty() && if s == e { p == s } else { s <= p && p < e }
            })
            .collect();
        v.sort_by_key(|(_, m)| std::cmp::Reverse(m.priority));
        v
    }

    /// The gutter marks on `line`, every layer: `(layer, mark)`.
    pub(super) fn gutter_marks_at(&self, line: usize) -> Vec<(&str, &GutterMark)> {
        self.decorations
            .iter()
            .flat_map(|(n, d)| {
                d.gutter
                    .iter()
                    .filter(move |m| m.line == line)
                    .map(move |m| (n.as_str(), m))
            })
            .collect()
    }

    /// The background of `line` (the last layer's wins).
    pub(super) fn line_background(&self, line: usize) -> Option<Color> {
        self.decorations.iter().rev().find_map(|(_, d)| {
            d.backgrounds
                .iter()
                .rev()
                .find(|b| b.line == line)
                .map(|b| b.color)
        })
    }

    /// The ghost texts of `line`, every layer, in layer order.
    pub(super) fn ghost_texts_at(&self, line: usize) -> impl Iterator<Item = &GhostText> {
        self.decorations
            .iter()
            .flat_map(move |(_, d)| d.ghost.iter().filter(move |g| g.line == line))
    }

    /// The ghost texts inside `line` (with a column).
    pub(super) fn inline_ghosts_at(&self, line: usize) -> impl Iterator<Item = &GhostText> {
        self.ghost_texts_at(line).filter(|g| g.col.is_some())
    }

    /// How much inline ghost text there is (word wrap's cache key).
    pub(super) fn inline_ghost_weight(&self) -> usize {
        self.decorations
            .iter()
            .flat_map(|(_, d)| d.ghost.iter())
            .filter(|g| g.col.is_some())
            .map(|g| g.line.wrapping_mul(31) ^ g.text.len())
            .fold(0, usize::wrapping_add)
    }

    /// The virtual lines above `line`, top to bottom: `(layer, line)`.
    pub(super) fn virtual_lines_above(&self, line: usize) -> Vec<(&str, &VirtualLine)> {
        self.decorations
            .iter()
            .flat_map(|(n, d)| {
                d.virtual_lines
                    .iter()
                    .filter(move |v| v.line == line)
                    .map(move |v| (n.as_str(), v))
            })
            .collect()
    }

    /// The number of virtual lines above `line` (0 when hidden).
    pub(super) fn virtual_count(&self, line: usize) -> usize {
        match self.vrows.binary_search_by_key(&line, |v| v.0) {
            Ok(i) if !self.is_line_hidden(line) => self.vrows[i].1,
            _ => 0,
        }
    }

    /// The virtual rows above shown lines up to and including `line`.
    pub(super) fn virtual_rows_through(&self, line: usize) -> usize {
        self.vrows
            .iter()
            .take_while(|v| v.0 <= line)
            .filter(|v| !self.is_line_hidden(v.0))
            .map(|v| v.1)
            .sum()
    }

    /// Recounts the virtual lines per line.
    pub(super) fn refresh_virtual_rows(&mut self) {
        let mut v: Vec<(usize, usize)> = Vec::new();
        let n = self.line_count();
        for (_, d) in &self.decorations {
            for vl in &d.virtual_lines {
                if vl.line < n {
                    v.push((vl.line, 1));
                }
            }
        }
        v.sort_unstable();
        v.dedup_by(|b, a| {
            if a.0 == b.0 {
                a.1 += b.1;
                true
            } else {
                false
            }
        });
        self.vrows = v;
    }

    /// Moves decoration lines through the replacement of `sp..ep` (now
    /// `sp..ne`): a line counts as its start, so text inserted at the start
    /// of a line pushes its marks down.
    pub(super) fn shift_decorations(&mut self, sp: TextPos, ep: TextPos, ne: TextPos) {
        if self.decorations.is_empty() || (sp.line == ep.line && ne.line == ep.line) {
            return;
        }
        let map = |l: usize| -> usize {
            let p = TextPos::new(l, 0);
            if p < sp {
                l
            } else if p >= ep {
                l - ep.line + ne.line
            } else {
                sp.line
            }
        };
        for (_, d) in &mut self.decorations {
            d.lines_mut(|l| *l = map(*l));
        }
        self.refresh_virtual_rows();
    }
}

impl CodeEdit {
    // ---- the API ------------------------------------------------------------

    /// Replaces the decorations of `layer` (an empty set removes it).
    pub fn set_decorations(&mut self, layer: &str, d: Decorations) {
        if !self.dm().set_decorations(layer, d) {
            return;
        }
        self.top_row = self.top_row.min(self.max_top_row());
        self.ctl.invalidate();
    }

    /// Removes the decorations of `layer`.
    pub fn clear_decorations(&mut self, layer: &str) {
        self.set_decorations(layer, Decorations::default());
    }

    /// The decorations of `layer`.
    pub fn decorations(&self, layer: &str) -> Option<Ref<'_, Decorations>> {
        Ref::filter_map(self.d(), |d| d.decorations(layer)).ok()
    }

    /// The layers set, in the order they were first set (later layers
    /// paint over earlier ones).
    pub fn decoration_layers(&self) -> Vec<String> {
        self.d()
            .decorations
            .iter()
            .map(|(n, _)| n.clone())
            .collect()
    }

    /// The range marks' segments on `line`: which mark wins each column (see [`RangeMark`]).
    pub fn mark_segments(&self, line: usize) -> Vec<MarkSegment> {
        let len = self.line_text(line).chars().count();
        self.d().mark_segments(line, len)
    }

    /// The range marks with hover text at `p`, highest priority first: `(layer, mark)`.
    pub fn range_marks_at(&self, p: TextPos) -> Vec<(String, RangeMark)> {
        self.d()
            .marks_at(p)
            .into_iter()
            .map(|(n, m)| (n.to_string(), m.clone()))
            .collect()
    }

    /// The gutter marks on `line`, every layer: `(layer, mark)`.
    pub fn gutter_marks_at(&self, line: usize) -> Vec<(String, GutterMark)> {
        self.d()
            .gutter_marks_at(line)
            .into_iter()
            .map(|(l, m)| (l.to_string(), m.clone()))
            .collect()
    }

    /// A faint glyph drawn in the glyph margin of the line under the mouse
    /// when that line has no glyph of its own: a hint that a click there
    /// adds one (a breakpoint).  Its `line` is ignored; `None` (the
    /// default) shows none.
    pub fn set_gutter_hint(&mut self, hint: Option<GutterMark>) {
        if self.gutter_hint != hint {
            self.gutter_hint = hint;
            self.ctl.invalidate();
        }
    }

    pub fn gutter_hint(&self) -> Option<&GutterMark> {
        self.gutter_hint.as_ref()
    }

    /// The line whose gutter row is at client point `p`: over the sticky
    /// headers, the header's own line; `None` outside the gutter, over a
    /// virtual line or below the last line.
    pub fn gutter_line_at(&self, p: Point) -> Option<usize> {
        let g = self.geom();
        if p.x < 0 || p.x >= g.text.left || p.y < 0 || p.y >= g.text.bottom {
            return None;
        }
        let i = (p.y / self.line_h.get().max(1)) as usize;
        if self.sticky_scroll
            && let Some(&line) = self.sticky_lines().get(i)
        {
            return Some(line);
        }
        let row = self.top_row + i;
        if row >= self.row_count() {
            return None;
        }
        match self.row_kind(row) {
            RowKind::Line(_) => Some(self.point_to_pos(Point::new(g.text.left, p.y)).line),
            RowKind::Virtual { .. } => None,
        }
    }

    /// The line whose glyph margin the mouse is over (for the hint).
    pub(crate) fn glyph_hover_line(&self) -> Option<usize> {
        let p = self.mouse?;
        let g = self.geom();
        if self.drag.is_some() || g.glyph.width() <= 0 || p.x < g.glyph.left || p.x >= g.glyph.right
        {
            return None;
        }
        self.gutter_line_at(p)
    }

    /// The line the hint glyph shows on: the mouse is over its glyph
    /// margin and no glyph (other than a change bar) is there.
    pub fn gutter_hint_line(&self) -> Option<usize> {
        self.gutter_hint.as_ref()?;
        let line = self.glyph_hover_line()?;
        let taken = self
            .d()
            .gutter_marks_at(line)
            .iter()
            .any(|(_, m)| !matches!(m.glyph, GutterGlyph::Bar | GutterGlyph::Wedge));
        (!taken).then_some(line)
    }

    /// The background of `line` (the last layer's wins).
    pub fn line_background(&self, line: usize) -> Option<Color> {
        self.d().line_background(line)
    }

    /// The ghost texts of `line` (after its end and inside it), every
    /// layer, in layer order.
    pub fn ghost_texts_at(&self, line: usize) -> Vec<GhostText> {
        self.d().ghost_texts_at(line).cloned().collect()
    }

    /// The virtual lines above `line`, top to bottom: `(layer, line)`.
    pub fn virtual_lines_above(&self, line: usize) -> Vec<(String, VirtualLine)> {
        self.d()
            .virtual_lines_above(line)
            .into_iter()
            .map(|(l, v)| (l.to_string(), v.clone()))
            .collect()
    }

    /// How many characters of a virtual line above `line` show: a virtual line is one row drawn from the line's
    /// indentation in the smaller font, never wrapped, so a longer text is cut at the text area's edge.
    pub fn virtual_line_room(&self, line: usize) -> usize {
        let pad = if self.coarse.get() { 0 } else { 4 } + self.cell_phase.get();
        let room = (self.geom().text.width() - pad) as f64 - self.indent_x(line);
        (room / self.small_wf.get()).floor().max(0.0) as usize
    }

    /// What display row `row` shows.
    pub fn row_kind(&self, row: usize) -> RowKind {
        let d = self.d();
        let mut acc = 0;
        for &(l, k) in &d.vrows {
            if d.is_line_hidden(l) {
                continue;
            }
            let start = self.base_line_to_row(l) + acc;
            if row < start {
                break;
            }
            if row < start + k {
                return RowKind::Virtual {
                    line: l,
                    index: row - start,
                };
            }
            acc += k;
        }
        RowKind::Line(self.base_row_to_line(row - acc))
    }

    /// The line display row `row` shows and its wrapped row (for a virtual
    /// line: the line below it, row 0).
    pub(crate) fn row_line_seg(&self, row: usize) -> (usize, usize) {
        let d = self.d();
        let mut acc = 0;
        for &(l, k) in &d.vrows {
            if d.is_line_hidden(l) {
                continue;
            }
            let start = self.base_line_to_row(l) + acc;
            if row < start {
                break;
            }
            if row < start + k {
                return (l, 0);
            }
            acc += k;
        }
        self.base_row_to_line_seg(row - acc)
    }

    /// The display row of the first virtual line above `line` (its own row
    /// when it has none).
    pub fn first_row_of(&self, line: usize) -> usize {
        self.line_to_row(line) - self.virtual_count(line)
    }

    // ---- internals -------------------------------------------------------------

    /// The number of virtual lines above `line` (0 when hidden).
    pub(crate) fn virtual_count(&self, line: usize) -> usize {
        self.d().virtual_count(line)
    }

    /// The virtual rows above shown lines up to and including `line`.
    pub(crate) fn virtual_rows_through(&self, line: usize) -> usize {
        self.d().virtual_rows_through(line)
    }

    /// The x where a line's text starts (its indentation), for virtual
    /// lines.
    pub(crate) fn indent_x(&self, line: usize) -> f64 {
        let text = self.line_text(line);
        let n = text.chars().take_while(|c| c.is_whitespace()).count();
        visual_col(&text, n, self.tab_width) as f64 * self.char_wf.get()
    }

    /// Paints a gutter glyph centered in `r`.
    pub(crate) fn paint_gutter_glyph(
        c: &mut dyn crate::graphics::Canvas,
        r: Rect,
        m: &GutterMark,
        font: &Font,
    ) {
        let sz = (r.height() - 4).clamp(4, 12).min(r.width().max(4));
        let x = r.left + (r.width() - sz) / 2;
        let y = r.top + (r.height() - sz) / 2;
        let b = Rect::new(x, y, x + sz, y + sz);
        let col = m.color;
        match m.glyph {
            GutterGlyph::Dot => c.fill_ellipse(b, col),
            GutterGlyph::Ring => c.ellipse(b, col),
            GutterGlyph::Diamond => {
                let (cx, cy, h) = (x + sz / 2, y + sz / 2, sz / 2);
                c.fill_polygon(
                    &[
                        Point::new(cx, cy - h),
                        Point::new(cx + h, cy),
                        Point::new(cx, cy + h),
                        Point::new(cx - h, cy),
                    ],
                    col,
                );
            }
            GutterGlyph::Arrow => {
                let cy = y + sz / 2;
                c.fill_polygon(
                    &[
                        Point::new(x, cy - sz / 4),
                        Point::new(x + sz / 2, cy - sz / 4),
                        Point::new(x + sz / 2, y),
                        Point::new(x + sz, cy),
                        Point::new(x + sz / 2, y + sz),
                        Point::new(x + sz / 2, cy + sz / 4),
                        Point::new(x, cy + sz / 4),
                    ],
                    col,
                );
            }
            GutterGlyph::Run => c.fill_polygon(
                &[
                    Point::new(x + 1, y),
                    Point::new(x + sz, y + sz / 2),
                    Point::new(x + 1, y + sz),
                ],
                col,
            ),
            GutterGlyph::Square => c.fill_rect(b, col),
            GutterGlyph::Bar => c.fill_rect(Rect::new(r.right - 3, r.top, r.right, r.bottom), col),
            GutterGlyph::Wedge => c.fill_polygon(
                &[
                    Point::new(r.right - 4, r.bottom - 3),
                    Point::new(r.right, r.bottom),
                    Point::new(r.right - 4, r.bottom + 3),
                ],
                col,
            ),
            GutterGlyph::Char(ch) => {
                let s = ch.to_string();
                let w = c.text_width(&s, font);
                let h = c.text_height(font);
                c.text_out(
                    Point::new(r.left + (r.width() - w) / 2, r.top + (r.height() - h) / 2),
                    &s,
                    font,
                    col,
                );
            }
        }
    }
}
