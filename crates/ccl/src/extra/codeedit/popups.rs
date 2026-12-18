//! The popups drawn inside the editor's client area: the completion list
//! (with its documentation pane), the hover and signature help.  They are
//! painted last, clipped to the control, placed below (completion) or
//! above (hover, signature) their line, flipped when there is no room and
//! shifted to fit.

use crate::graphics::{Canvas, PenStyle};
use crate::types::*;

use super::completion::COMPLETION_ROWS;
use super::markdown::{MdLine, MdRun, MdStyle, layout_markdown};
use super::render::Geom;
use super::*;

/// Hover text columns at most.
const HOVER_COLS: usize = 72;
/// Hover rows shown at most (more scroll with the wheel).
const HOVER_ROWS: usize = 16;
const DOC_COLS: usize = 52;
/// The widest the completion list's detail column grows (longer details end in an ellipsis; the
/// selected row's documentation pane shows them whole).
const DETAIL_COLS: usize = 60;
const DOC_ROWS: usize = 16;

/// The hover being shown.
#[derive(Clone, Debug)]
pub(crate) struct HoverState {
    pub pos: TextPos,
    pub lines: Vec<MdLine>,
    pub scroll: usize,
}

fn plain_wrapped(text: &str, width: usize, style: MdStyle) -> Vec<MdLine> {
    let mut out = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split(' ') {
            let wl = word.chars().count();
            let ll = line.chars().count();
            if ll > 0 && ll + 1 + wl > width {
                out.push(MdLine {
                    runs: vec![MdRun {
                        text: std::mem::take(&mut line),
                        style,
                    }],
                    ..Default::default()
                });
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        out.push(MdLine {
            runs: vec![MdRun { text: line, style }],
            ..Default::default()
        });
    }
    out
}

impl HoverState {
    /// Diagnostics at `pos` first, then the range marks' hover texts, then the markdown.
    pub fn new(ed: &CodeEdit, pos: TextPos, markdown: &str) -> Self {
        let mut lines = Vec::new();
        for d in ed.diagnostics_at(pos) {
            let style = MdStyle {
                color: Some(ed.theme.severity_color(d.severity)),
                ..Default::default()
            };
            let mut msg = d.message.clone();
            match (&d.source, &d.code) {
                (Some(s), Some(c)) => msg.push_str(&format!(" ({s} {c})")),
                (Some(s), None) => msg.push_str(&format!(" ({s})")),
                (None, Some(c)) => msg.push_str(&format!(" ({c})")),
                _ => {}
            }
            lines.extend(plain_wrapped(&msg, HOVER_COLS, style));
        }
        for (_, m) in ed.range_marks_at(pos) {
            let style = MdStyle {
                color: Some(ed.effective_theme().mark_color(m.color)),
                ..Default::default()
            };
            lines.extend(plain_wrapped(&m.hover, HOVER_COLS, style));
        }
        let md = layout_markdown(markdown, HOVER_COLS);
        if !lines.is_empty() && !md.is_empty() {
            lines.push(MdLine {
                rule: true,
                ..Default::default()
            });
        }
        lines.extend(md);
        HoverState {
            pos,
            lines,
            scroll: 0,
        }
    }
}

/// Signature help being shown.
#[derive(Clone, Debug)]
pub(crate) struct SignatureState {
    pub label: String,
    pub active: Option<(usize, usize)>,
    pub overloads: (usize, usize),
    pub doc: Vec<MdLine>,
}

impl SignatureState {
    pub fn new(
        label: &str,
        documentation: Option<&str>,
        active: Option<(usize, usize)>,
        overloads: (usize, usize),
    ) -> Self {
        let mut doc = documentation
            .map(|d| layout_markdown(d, 80))
            .unwrap_or_default();
        doc.truncate(8);
        SignatureState {
            label: label.to_string(),
            active,
            overloads,
            doc,
        }
    }
}

/// Placement of a popup.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PopupBox {
    pub rect: Rect,
    /// Where the content starts (inside border and padding).
    pub inner: Point,
}

impl CodeEdit {
    /// (border, padding) widths horizontally and vertically.
    fn popup_insets(&self) -> (i32, i32) {
        if self.coarse.get() {
            (self.char_w.get(), self.line_h.get())
        } else {
            (4, 3)
        }
    }

    /// Places a `cols` x `rows` popup at `anchor` (the top-left of a text
    /// line): below the line (or above when `above` is preferred), flipped
    /// when it does not fit, shifted to stay inside.
    fn place(
        &self,
        g: &Geom,
        anchor: Point,
        cols: usize,
        rows: usize,
        above: bool,
        dx: i32,
    ) -> PopupBox {
        let (cw, lh) = (self.char_w.get(), self.line_h.get());
        let (ix, iy) = self.popup_insets();
        let w = cols as i32 * cw + 2 * ix;
        let h = rows as i32 * lh + 2 * iy;
        let bottom = g.text.bottom;
        let below_y = anchor.y + lh;
        let above_y = anchor.y - h;
        let fits_below = below_y + h <= bottom;
        let fits_above = above_y >= 0;
        let y = if above {
            if fits_above || !fits_below && anchor.y > bottom - below_y {
                above_y.max(0)
            } else {
                below_y
            }
        } else if fits_below || !fits_above && bottom - below_y >= anchor.y {
            below_y
        } else {
            above_y.max(0)
        };
        let maxx = (self.inner_size().0 - w).max(0);
        let x = (anchor.x - dx).clamp(0, maxx);
        PopupBox {
            rect: Rect::new(x, y, x + w, y + h),
            inner: Point::new(x + ix, y + iy),
        }
    }

    fn popup_frame(&self, c: &mut dyn Canvas, r: Rect) {
        c.fill_rect(r, self.paint_theme().popup_background);
        c.frame_rect(r, self.paint_theme().popup_border);
    }

    // ---- completion -----------------------------------------------------------

    /// The list's box, its visible rows and column widths (label, detail).
    pub(crate) fn completion_box(&self) -> Option<(PopupBox, usize, usize, usize)> {
        let c = self.completion.as_ref()?;
        if c.filtered.is_empty() {
            return None;
        }
        let g = self.geom();
        let rows = c.filtered.len().min(COMPLETION_ROWS);
        let (label_w, detail_w) = match c.cache.widths.get() {
            Some(w) => w,
            None => {
                let label_w = c
                    .filtered
                    .iter()
                    .map(|(i, _)| {
                        let e = &c.entries[*i];
                        e.label.chars().count()
                            + e.label_detail.as_ref().map_or(0, |d| d.chars().count())
                    })
                    .max()
                    .unwrap_or(0)
                    .min(50);
                let detail_w = c
                    .filtered
                    .iter()
                    .filter_map(|(i, _)| c.entries[*i].detail.as_ref())
                    .map(|d| d.split('\n').next().unwrap_or("").chars().count())
                    .max()
                    .unwrap_or(0)
                    .min(DETAIL_COLS);
                c.cache.widths.set(Some((label_w, detail_w)));
                (label_w, detail_w)
            }
        };
        let cols = (2 + label_w + if detail_w > 0 { 2 + detail_w } else { 0 } + 1).clamp(16, 110);
        let anchor = self
            .pos_to_point(c.anchor)
            .or_else(|| self.pos_to_point(self.caret()))?;
        let (ix, _) = self.popup_insets();
        let dx = 2 * self.char_w.get() + ix;
        Some((
            self.place(&g, anchor, cols, rows, false, dx),
            rows,
            label_w,
            detail_w,
        ))
    }

    /// The filtered index of the row at `p`.
    pub(crate) fn completion_row_at(&self, p: Point) -> Option<usize> {
        let (b, rows, ..) = self.completion_box()?;
        if !b.rect.contains(p) {
            return None;
        }
        let c = self.completion.as_ref()?;
        let r = ((p.y - b.inner.y).max(0) / self.line_h.get().max(1)) as usize;
        (r < rows)
            .then(|| c.top + r)
            .filter(|i| *i < c.filtered.len())
    }

    /// A code fence tag the markdown view maps back to this editor's language
    /// (`text`, which has no grammar, for none).
    fn fence_tag(&self) -> &'static str {
        const TAGS: &[&str] = &[
            "rust", "sh", "bat", "c", "cpp", "cs", "cmake", "css", "dart", "diff", "ex", "go",
            "hs", "html", "ini", "java", "js", "json", "lua", "make", "md", "nim", "pas", "php",
            "ps1", "proto", "py", "r", "rb", "scala", "sql", "swift", "toml", "ts", "tsx", "xml",
            "yaml", "zig", "ml", "mli", "rfm",
        ];
        TAGS.iter()
            .copied()
            .find(|t| CodeLanguage::from_tag(t) == self.language())
            .unwrap_or("text")
    }

    /// The documentation pane of the selected entry.
    pub(crate) fn completion_doc(&self) -> Option<(PopupBox, Vec<MdLine>)> {
        let (lb, _, _, detail_w) = self.completion_box()?;
        let c = self.completion.as_ref()?;
        let (idx, _) = c.filtered.get(c.selected)?;
        let e = &c.entries[*idx];
        let tag = self.fence_tag();
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (&e.detail, &e.documentation, tag).hash(&mut h);
            h.finish()
        };
        let cached = c
            .cache
            .doc
            .borrow()
            .as_ref()
            .filter(|(i, k, _)| i == idx && *k == key)
            .map(|(_, _, l)| l.clone());
        let mut lines = cached.unwrap_or_else(|| {
            let mut lines = Vec::new();
            if let Some(d) = &e.detail {
                lines.extend(layout_markdown(&format!("```{tag}\n{d}\n```"), DOC_COLS));
            }
            if let Some(doc) = &e.documentation {
                if !lines.is_empty() {
                    lines.push(MdLine::default());
                }
                lines.extend(layout_markdown(doc, DOC_COLS));
            }
            *c.cache.doc.borrow_mut() = Some((*idx, key, lines.clone()));
            lines
        });
        // The detail column cuts long details short: the pane then shows the whole text.
        if lines.is_empty()
            || e.documentation.is_none()
                && e.detail
                    .as_ref()
                    .is_some_and(|d| !d.contains('\n') && d.chars().count() <= detail_w)
        {
            return None;
        }
        lines.truncate(DOC_ROWS);
        let (cw, lh) = (self.char_w.get(), self.line_h.get());
        let (ix, iy) = self.popup_insets();
        let cols = lines
            .iter()
            .map(|l| l.width())
            .max()
            .unwrap_or(1)
            .clamp(10, DOC_COLS);
        let w = cols as i32 * cw + 2 * ix;
        let h = lines.len() as i32 * lh + 2 * iy;
        let x = if lb.rect.right + w <= self.inner_size().0 {
            lb.rect.right
        } else if lb.rect.left - w >= 0 {
            lb.rect.left - w
        } else {
            return None;
        };
        let y = lb.rect.top.min((self.geom().text.bottom - h).max(0));
        Some((
            PopupBox {
                rect: Rect::new(x, y, x + w, y + h),
                inner: Point::new(x + ix, y + iy),
            },
            lines,
        ))
    }

    fn paint_completion(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let Some((b, rows, label_w, detail_w)) = self.completion_box() else {
            return;
        };
        let Some(st) = self.completion.as_ref() else {
            return;
        };
        let t = self.paint_theme();
        let (cw, lh) = (self.char_w.get(), self.line_h.get());
        let coarse = self.coarse.get();
        self.popup_frame(c, b.rect);
        let mut bold = info.font.clone();
        bold.style.include(FontStyle::Bold);
        let dy = if coarse {
            0
        } else {
            (lh - c.text_height(&info.font)) / 2
        };
        let inner_right = b.rect.right - (b.inner.x - b.rect.left);
        // Long labels or details never spill out of the box.
        let old_clip = c.set_clip(Some(Rect::new(
            b.rect.left + 1,
            b.rect.top + 1,
            b.rect.right - 1,
            b.rect.bottom - 1,
        )));
        for r in 0..rows {
            let fi = st.top + r;
            let Some((ei, idx)) = st.filtered.get(fi) else {
                break;
            };
            let e = &st.entries[*ei];
            let y = b.inner.y + r as i32 * lh;
            let selected = fi == st.selected;
            let fg = if selected {
                t.popup_selected_foreground
            } else {
                t.popup_foreground
            };
            if selected {
                c.fill_rect(
                    Rect::new(b.rect.left + 1, y, b.rect.right - 1, y + lh),
                    t.popup_selected_background,
                );
            }
            let x = b.inner.x;
            let kind_color = t.completion_kind_color(e.kind);
            if c.character_cell().is_some() {
                c.text_out(
                    Point::new(x, y + dy),
                    &e.kind.icon().to_string(),
                    &bold,
                    if selected {
                        t.popup_selected_foreground
                    } else {
                        kind_color
                    },
                );
            } else {
                #[cfg(feature = "icons")]
                {
                    let side = (lh - 4).clamp(8, 2 * cw);
                    let ir =
                        Rect::new(x, y + (lh - side) / 2, x + side, y + (lh - side) / 2 + side);
                    crate::icons::draw(
                        c,
                        ir,
                        e.kind.icon_data(),
                        if selected {
                            t.popup_selected_foreground
                        } else {
                            kind_color
                        },
                        true,
                    );
                }
                #[cfg(not(feature = "icons"))]
                c.text_out(
                    Point::new(x, y + dy),
                    &e.kind.icon().to_string(),
                    &bold,
                    kind_color,
                );
            }
            let lx = x + 2 * cw;
            // The detail column starts after the widest label; a longer label stops at it.
            let detail_x = lx + (label_w as f64 * self.char_wf.get()).round() as i32 + 2 * cw;
            let has_detail_col = detail_w > 0;
            let label_clip = if has_detail_col {
                detail_x - cw
            } else {
                b.rect.right - 1
            };
            let row_clip = c.set_clip(Some(Rect::new(
                b.rect.left + 1,
                y,
                label_clip.min(b.rect.right - 1),
                y + lh,
            )));
            let label: Vec<char> = e.label.chars().collect();
            let mut i = 0;
            while i < label.len() {
                let hit = idx.contains(&(i as u32));
                let mut j = i + 1;
                while j < label.len() && idx.contains(&(j as u32)) == hit {
                    j += 1;
                }
                let piece: String = label[i..j].iter().collect();
                let px = lx + (i as f64 * self.char_wf.get()).round() as i32;
                if hit {
                    c.text_out(
                        Point::new(px, y + dy),
                        &piece,
                        if coarse { &info.font } else { &bold },
                        t.popup_match,
                    );
                } else {
                    c.text_out(Point::new(px, y + dy), &piece, &info.font, fg);
                }
                i = j;
            }
            let mut end = lx + (label.len() as f64 * self.char_wf.get()).round() as i32;
            if let Some(ld) = &e.label_detail {
                c.text_out(Point::new(end, y + dy), ld, &info.font, t.popup_detail);
                end += (ld.chars().count() as f64 * self.char_wf.get()).round() as i32;
            }
            if e.deprecated && !coarse {
                c.line(
                    Point::new(lx, y + lh / 2),
                    Point::new(end.min(label_clip), y + lh / 2),
                    fg,
                    PenStyle::Solid,
                );
            }
            c.set_clip(row_clip);
            // The detail: its own left-aligned column, cut with an ellipsis where the box ends.
            if let Some(d) = &e.detail {
                let room = ((inner_right - detail_x) as f64 / self.char_wf.get())
                    .floor()
                    .max(0.0) as usize;
                if room >= 4 {
                    let d1: String = d.split('\n').next().unwrap_or("").to_string();
                    let multi = d.contains('\n');
                    let shown: String =
                        if d1.chars().count() > room || multi && d1.chars().count() == room {
                            d1.chars()
                                .take(room - 1)
                                .chain(std::iter::once('…'))
                                .collect()
                        } else {
                            d1
                        };
                    c.text_out(
                        Point::new(detail_x, y + dy),
                        &shown,
                        &info.font,
                        if selected {
                            t.popup_selected_foreground
                        } else {
                            t.popup_detail
                        },
                    );
                }
            }
        }
        c.set_clip(old_clip);
        // The scroll thumb.
        if st.filtered.len() > rows && !coarse {
            let track = Rect::new(
                b.rect.right - 5,
                b.inner.y,
                b.rect.right - 1,
                b.inner.y + rows as i32 * lh,
            );
            let total = st.filtered.len() as i32;
            let th = (track.height() * rows as i32 / total).max(6);
            let ty =
                track.top + (track.height() - th) * st.top as i32 / (total - rows as i32).max(1);
            c.fill_rect(
                Rect::new(track.left, ty, track.right, ty + th),
                t.popup_border,
            );
        }
        if let Some((db, lines)) = self.completion_doc() {
            self.popup_frame(c, db.rect);
            self.paint_md_lines(c, info, db, &lines, 0, lines.len());
        }
    }

    // ---- hover ---------------------------------------------------------------

    pub(crate) fn hover_box(&self) -> Option<PopupBox> {
        let h = self.hover.as_ref()?;
        let g = self.geom();
        let anchor = self.pos_to_point(h.pos)?;
        let cols = h
            .lines
            .iter()
            .map(|l| l.width())
            .max()
            .unwrap_or(1)
            .clamp(8, HOVER_COLS);
        let rows = h.lines.len().min(HOVER_ROWS);
        Some(self.place(&g, anchor, cols, rows, true, 0))
    }

    fn paint_hover(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (Some(b), Some(h)) = (self.hover_box(), self.hover.as_ref()) else {
            return;
        };
        self.popup_frame(c, b.rect);
        let rows = h.lines.len().min(HOVER_ROWS);
        self.paint_md_lines(c, info, b, &h.lines, h.scroll, rows);
        if h.lines.len() > rows && !self.coarse.get() {
            let lh = self.line_h.get();
            let track = Rect::new(
                b.rect.right - 5,
                b.inner.y,
                b.rect.right - 1,
                b.inner.y + rows as i32 * lh,
            );
            let total = h.lines.len() as i32;
            let th = (track.height() * rows as i32 / total).max(6);
            let ty =
                track.top + (track.height() - th) * h.scroll as i32 / (total - rows as i32).max(1);
            c.fill_rect(
                Rect::new(track.left, ty, track.right, ty + th),
                self.paint_theme().popup_border,
            );
        }
    }

    /// Scrolls the hover by `n` lines.
    pub(crate) fn scroll_hover(&mut self, n: isize) {
        if let Some(h) = &mut self.hover {
            let max = h.lines.len().saturating_sub(HOVER_ROWS);
            h.scroll = (h.scroll as isize + n).clamp(0, max as isize) as usize;
            self.ctl.invalidate();
        }
    }

    // ---- signature -------------------------------------------------------------

    pub(crate) fn signature_box(&self) -> Option<PopupBox> {
        let s = self.signature.as_ref()?;
        let g = self.geom();
        let caret = self.caret();
        let anchor = self.pos_to_point(caret)?;
        let prefix = if s.overloads.1 > 1 {
            format!("{}/{} ", s.overloads.0 + 1, s.overloads.1)
                .chars()
                .count()
        } else {
            0
        };
        let label_cols = s.label.chars().count() + prefix;
        let cols = label_cols
            .max(s.doc.iter().map(|l| l.width()).max().unwrap_or(0))
            .clamp(8, 100);
        let rows = 1 + if s.doc.is_empty() { 0 } else { s.doc.len() + 1 };
        let caret_x = anchor.x;
        let line_start = self
            .pos_to_point(TextPos::new(caret.line, 0))
            .map_or(caret_x, |p| p.x);
        Some(self.place(
            &g,
            Point::new(
                line_start.max(caret_x - label_cols as i32 * self.char_w.get() / 2),
                anchor.y,
            ),
            cols,
            rows,
            true,
            0,
        ))
    }

    fn paint_signature(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (Some(b), Some(s)) = (self.signature_box(), self.signature.as_ref()) else {
            return;
        };
        let t = self.paint_theme();
        let lh = self.line_h.get();
        let coarse = self.coarse.get();
        let dy = if coarse {
            0
        } else {
            (lh - c.text_height(&info.font)) / 2
        };
        self.popup_frame(c, b.rect);
        let mut bold = info.font.clone();
        bold.style.include(FontStyle::Bold);
        let mut x = b.inner.x;
        let cwf = self.char_wf.get();
        if s.overloads.1 > 1 {
            let p = format!("{}/{} ", s.overloads.0 + 1, s.overloads.1);
            c.text_out(
                Point::new(x, b.inner.y + dy),
                &p,
                &info.font,
                t.popup_detail,
            );
            x += (p.chars().count() as f64 * cwf).round() as i32;
        }
        let chars: Vec<char> = s.label.chars().collect();
        let (a, e) = s
            .active
            .map_or((0, 0), |(a, e)| (a.min(chars.len()), e.min(chars.len())));
        let parts = [(0, a, false), (a, e, true), (e, chars.len(), false)];
        for (p0, p1, active) in parts {
            if p1 <= p0 {
                continue;
            }
            let piece: String = chars[p0..p1].iter().collect();
            let px = x + (p0 as f64 * cwf).round() as i32;
            c.text_out(
                Point::new(px, b.inner.y + dy),
                &piece,
                if active && !coarse { &bold } else { &info.font },
                if active {
                    t.popup_match
                } else {
                    t.popup_foreground
                },
            );
            if active && !coarse {
                let x1 = x + (p1 as f64 * cwf).round() as i32;
                c.line(
                    Point::new(px, b.inner.y + lh - 2),
                    Point::new(x1, b.inner.y + lh - 2),
                    t.popup_match,
                    PenStyle::Solid,
                );
            }
        }
        if !s.doc.is_empty() {
            let inner = PopupBox {
                rect: b.rect,
                inner: Point::new(b.inner.x, b.inner.y + 2 * lh),
            };
            if !coarse {
                c.line(
                    Point::new(b.rect.left + 1, b.inner.y + lh + lh / 2),
                    Point::new(b.rect.right - 1, b.inner.y + lh + lh / 2),
                    t.popup_border,
                    PenStyle::Solid,
                );
            }
            self.paint_md_lines(c, info, inner, &s.doc, 0, s.doc.len());
        }
    }

    // ---- shared ---------------------------------------------------------------

    /// Draws laid-out markdown lines `from..from + rows` at `b.inner`.
    fn paint_md_lines(
        &self,
        c: &mut dyn Canvas,
        info: &PaintInfo,
        b: PopupBox,
        lines: &[MdLine],
        from: usize,
        rows: usize,
    ) {
        let t = self.paint_theme();
        let lh = self.line_h.get();
        let cwf = self.char_wf.get();
        let coarse = self.coarse.get();
        let dy = if coarse {
            0
        } else {
            (lh - c.text_height(&info.font)) / 2
        };
        let mut bold = info.font.clone();
        bold.style.include(FontStyle::Bold);
        let mut italic = info.font.clone();
        italic.style.include(FontStyle::Italic);
        let inner_right = b.rect.right - (b.inner.x - b.rect.left);
        let old = c.set_clip(Some(b.rect));
        for (r, line) in lines.iter().skip(from).take(rows).enumerate() {
            let y = b.inner.y + r as i32 * lh;
            if line.rule {
                if !coarse {
                    c.line(
                        Point::new(b.rect.left + 1, y + lh / 2),
                        Point::new(b.rect.right - 1, y + lh / 2),
                        t.popup_border,
                        PenStyle::Solid,
                    );
                } else {
                    c.text_out(
                        Point::new(b.inner.x, y),
                        &"-".repeat(((inner_right - b.inner.x) as f64 / cwf) as usize),
                        &info.font,
                        t.popup_border,
                    );
                }
                continue;
            }
            if line.code_block && !coarse {
                c.fill_rect(
                    Rect::new(b.rect.left + 1, y, b.rect.right - 1, y + lh),
                    t.code_block_background,
                );
            }
            let mut col = 0usize;
            for run in &line.runs {
                let st = run.style;
                let (color, font) = if let Some(k) = st.kind {
                    let ts = t.token_style(k);
                    (ts.color, if ts.bold { &bold } else { &info.font })
                } else if let Some(cl) = st.color {
                    (cl, &info.font)
                } else if st.link {
                    (t.link, &info.font)
                } else if st.code {
                    (t.token_style(TokenKind::String).color, &info.font)
                } else {
                    (
                        t.popup_foreground,
                        if st.bold && !coarse {
                            &bold
                        } else if st.italic && !coarse {
                            &italic
                        } else {
                            &info.font
                        },
                    )
                };
                let x = b.inner.x + (col as f64 * cwf).round() as i32;
                let n = run.text.chars().count();
                if st.code && !coarse {
                    c.fill_rect(
                        Rect::new(x, y + 1, x + (n as f64 * cwf).round() as i32, y + lh - 1),
                        t.code_block_background,
                    );
                }
                c.text_out(Point::new(x, y + dy), &run.text, font, color);
                if st.link && !coarse {
                    c.line(
                        Point::new(x, y + lh - 2),
                        Point::new(x + (n as f64 * cwf).round() as i32, y + lh - 2),
                        t.link,
                        PenStyle::Solid,
                    );
                }
                col += n;
            }
        }
        c.set_clip(old);
    }

    pub(crate) fn paint_popups(&self, c: &mut dyn Canvas, info: &PaintInfo, _g: &Geom) {
        let (iw, ih) = self.inner_size();
        let old = c.set_clip(Some(Rect::new(0, 0, iw, ih)));
        self.paint_signature(c, info);
        self.paint_hover(c, info);
        self.paint_completion(c, info);
        c.set_clip(old);
    }

    /// Whether `p` is over any popup.
    pub(crate) fn over_popup(&self, p: Point) -> bool {
        self.completion_box()
            .is_some_and(|(b, ..)| b.rect.contains(p))
            || self
                .completion_doc()
                .is_some_and(|(b, _)| b.rect.contains(p))
            || self.hover_box().is_some_and(|b| b.rect.contains(p))
            || self.signature_box().is_some_and(|b| b.rect.contains(p))
    }
}
