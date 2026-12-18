//! Keyboard and mouse handling, wheel, idle ticks (caret blink, hover
//! delay, drag auto-scroll).  The key map (`keymap.rs`) comes first, then
//! the built-in caret and editing keys; keys neither uses are not
//! consumed, so they reach the IDE's menu shortcuts.

use std::time::{Duration, Instant};

use super::buffer::*;
use super::completion::COMPLETION_ROWS;
use super::*;

const VK_ALT: VirtualKey = VirtualKey(0x12);
const BLINK_MS: u128 = 530;
/// The pause in typing before folds and find matches are recomputed.
const REFRESH_MS: u64 = 150;

impl CodeEdit {
    /// Moves every cursor to `f(cursor)`; `extend` keeps the anchors.
    fn move_carets(&mut self, extend: bool, f: impl Fn(&Self, &Selection) -> TextPos) {
        let new: Vec<Selection> = self
            .sels()
            .iter()
            .map(|s| {
                let p = f(self, s);
                Selection::new(if extend { s.anchor } else { p }, p)
            })
            .collect();
        self.dm().sels = new;
        self.cursor_moved();
        self.reveal_caret();
    }

    /// A horizontal motion the document makes (it needs no view state);
    /// the view follows the carets.
    fn move_cursor(&mut self, to: CursorMove, extend: bool) {
        self.dm().move_focused(to, extend);
        self.cursor_moved();
        self.reveal_caret();
    }

    /// Up/Down by `n` visible lines, keeping the wanted column.
    fn move_vertically(&mut self, n: isize, extend: bool) {
        if self.word_wrap {
            self.move_vertically_wrapped(n, extend);
            return;
        }
        let new: Vec<Selection> =
            self.sels()
                .iter()
                .map(|s| {
                    // The column to keep is visual (tabs count to their stop).
                    let want = s.want_col.filter(|_| !s.want_px).unwrap_or_else(|| {
                        self.wanted_col(&self.line_text(s.caret.line), s.caret.col)
                    });
                    let mut line = s.caret.line;
                    let mut edge = false;
                    for _ in 0..n.unsigned_abs() {
                        match self.next_visible(line, n < 0) {
                            Some(l) => line = l,
                            None => {
                                edge = true;
                                break;
                            }
                        }
                    }
                    let p = if edge && line == s.caret.line {
                        // VS Code: at the first/last line, go to its start/end.
                        if n < 0 {
                            TextPos::new(line, 0)
                        } else {
                            TextPos::new(line, self.line_len(line))
                        }
                    } else {
                        TextPos::new(line, self.col_at_wanted(&self.line_text(line), want))
                    };
                    let mut ns = Selection::new(if extend { s.anchor } else { p }, p);
                    ns.want_col = Some(want);
                    ns
                })
                .collect();
        self.dm().sels = new;
        let wants: Vec<(Option<usize>, bool)> = self
            .sels()
            .iter()
            .map(|s| (s.want_col, s.want_px))
            .collect();
        self.cursor_moved();
        if self.sels().len() == wants.len() {
            for (s, (w, px)) in self.dm().sels.iter_mut().zip(wants) {
                s.want_col = w;
                s.want_px = px;
            }
        }
        self.reveal_caret();
    }

    /// Up/Down by `n` rows when lines wrap: the caret keeps its x.
    fn move_vertically_wrapped(&mut self, n: isize, extend: bool) {
        let g = self.geom();
        let lh = self.line_h.get().max(1);
        let new: Vec<Selection> = self
            .sels()
            .to_vec()
            .iter()
            .map(|s| {
                let row = self.line_to_row(s.caret.line) + self.wrap_seg_of(s.caret);
                let x = match s.want_col.filter(|_| s.want_px) {
                    Some(w) => w as f64,
                    None => self
                        .pos_to_point(s.caret)
                        .map_or(0.0, |p| (p.x - g.text_x) as f64),
                };
                let mut target = row as isize + n;
                // Rows of virtual lines are skipped.
                let max = self.row_count() as isize - 1;
                loop {
                    if target < 0 || target > max {
                        break;
                    }
                    if matches!(self.row_kind(target as usize), RowKind::Line(_)) {
                        break;
                    }
                    target += n.signum();
                }
                let p = if target < 0 {
                    TextPos::new(0, 0)
                } else if target > max {
                    let l = self.line_count() - 1;
                    TextPos::new(l, self.line_len(l))
                } else {
                    let (line, seg) = self.row_line_seg(target as usize);
                    TextPos::new(line, self.wrapped_col_at_x(line, seg, x))
                };
                let mut ns = Selection::new(if extend { s.anchor } else { p }, p);
                // The wanted x, in pixels, rides in `want_col`.
                ns.want_col = Some(x.max(0.0).round() as usize);
                ns.want_px = true;
                ns
            })
            .collect();
        let _ = lh;
        self.dm().sels = new;
        let wants: Vec<(Option<usize>, bool)> = self
            .sels()
            .iter()
            .map(|s| (s.want_col, s.want_px))
            .collect();
        self.cursor_moved();
        if self.sels().len() == wants.len() {
            for (s, (w, px)) in self.dm().sels.iter_mut().zip(wants) {
                s.want_col = w;
                s.want_px = px;
            }
        }
        self.reveal_caret();
    }

    fn completion_move(&mut self, d: isize) {
        if let Some(c) = &mut self.completion {
            let n = c.filtered.len() as isize;
            if n == 0 {
                return;
            }
            let cur = c.selected as isize;
            let next = if d == isize::MIN {
                0
            } else if d == isize::MAX {
                n - 1
            } else if d.abs() == 1 {
                (cur + d).rem_euclid(n)
            } else {
                (cur + d).clamp(0, n - 1)
            };
            c.selected = next as usize;
            if c.selected < c.top {
                c.top = c.selected;
            } else if c.selected >= c.top + COMPLETION_ROWS {
                c.top = c.selected + 1 - COMPLETION_ROWS;
            }
            self.ctl.invalidate();
        }
    }

    /// Fires `on_completion_selected` when the selected entry changed.
    fn announce_completion(&mut self, app: &mut App) {
        let tag = self.selected_completion();
        let Some(c) = &mut self.completion else {
            return;
        };
        if let Some(mut t) = tag.filter(|_| c.announced != tag) {
            c.announced = tag;
            crate::fire!(self.on_completion_selected, app, self, &mut t);
        }
    }

    /// Handles a key; `true` when it was used.
    pub(crate) fn handle_key(&mut self, app: &mut App, key: VirtualKey, shift: ShiftState) -> bool {
        let ext = shift.contains(ShiftKey::Shift);
        let ctrl = shift.contains(ShiftKey::Ctrl);
        let alt = shift.contains(ShiftKey::Alt);
        self.eat_space = false;
        if key == VirtualKey::CONTROL {
            self.ctrl_down = true;
            self.update_link();
            return false;
        }
        if key == VirtualKey::SHIFT || key == VK_ALT {
            return false;
        }
        self.hide_hover();
        let dismiss_signature = key == VirtualKey::ESCAPE && self.signature.is_some();
        if key == VirtualKey::ESCAPE {
            self.cancel_signature_request();
        }
        // The completion list takes the navigation keys.
        if self.completion_visible() && !alt && !ctrl {
            let used = match key {
                VirtualKey::UP => {
                    self.completion_move(-1);
                    true
                }
                VirtualKey::DOWN => {
                    self.completion_move(1);
                    true
                }
                VirtualKey::PRIOR => {
                    self.completion_move(-(COMPLETION_ROWS as isize - 1));
                    true
                }
                VirtualKey::NEXT => {
                    self.completion_move(COMPLETION_ROWS as isize - 1);
                    true
                }
                VirtualKey::HOME => {
                    self.completion_move(isize::MIN);
                    true
                }
                VirtualKey::END => {
                    self.completion_move(isize::MAX);
                    true
                }
                VirtualKey::RETURN | VirtualKey::TAB if !ext => {
                    self.accept_completion(app);
                    true
                }
                VirtualKey::ESCAPE => {
                    self.hide_completions();
                    true
                }
                _ => false,
            };
            if used {
                self.announce_completion(app);
                return true;
            }
        }
        if dismiss_signature {
            self.hide_signature();
            return true;
        }
        // The key map (chords too), then the built-in keys.
        if let Some(used) = self.map_key(app, key, shift) {
            macros::note_mapped();
            return used;
        }
        let ro = self.read_only;
        match key {
            VirtualKey::LEFT | VirtualKey::RIGHT if alt => return false,
            VirtualKey::LEFT => {
                if !ext && self.sels().iter().any(|s| !s.is_empty()) && !ctrl {
                    self.move_cursor(CursorMove::Left, false);
                } else if ctrl {
                    self.move_carets(ext, |me, s| me.word_left(s.caret));
                } else {
                    self.move_carets(ext, |me, s| me.step_left(s.caret));
                }
            }
            VirtualKey::RIGHT => {
                if !ext && self.sels().iter().any(|s| !s.is_empty()) && !ctrl {
                    self.move_cursor(CursorMove::Right, false);
                } else if ctrl {
                    self.move_carets(ext, |me, s| me.word_right(s.caret));
                } else {
                    self.move_carets(ext, |me, s| me.step_right(s.caret));
                }
            }
            VirtualKey::UP | VirtualKey::DOWN => {
                let up = key == VirtualKey::UP;
                if alt || (ctrl && ext) {
                    return false;
                } else if ctrl {
                    self.scroll_by_rows(if up { -1 } else { 1 });
                } else {
                    self.move_vertically(if up { -1 } else { 1 }, ext);
                }
            }
            VirtualKey::PRIOR | VirtualKey::NEXT => {
                if alt || ctrl {
                    return false;
                }
                let n = self.visible_rows().saturating_sub(1).max(1) as isize;
                let n = if key == VirtualKey::PRIOR { -n } else { n };
                self.scroll_by_rows(n);
                self.move_vertically(n, ext);
            }
            VirtualKey::HOME | VirtualKey::END if alt => return false,
            VirtualKey::HOME if ctrl => self.move_cursor(CursorMove::DocStart, ext),
            VirtualKey::END if ctrl => self.move_cursor(CursorMove::DocEnd, ext),
            VirtualKey::HOME => self.move_cursor(CursorMove::LineStart, ext),
            VirtualKey::END => self.move_cursor(CursorMove::LineEnd, ext),
            VirtualKey::BACK if alt => return false,
            VirtualKey::BACK => {
                if ro {
                    return false;
                }
                self.delete_back(app, ctrl);
            }
            VirtualKey::DELETE if alt => return false,
            VirtualKey::DELETE => {
                if ro {
                    return false;
                }
                self.delete_forward(app, ctrl);
            }
            VirtualKey::RETURN if alt || ctrl => return false,
            VirtualKey::RETURN => {
                if ro {
                    return false;
                }
                self.new_line(app);
            }
            VirtualKey::TAB if ctrl || alt => return false,
            VirtualKey::TAB => {
                if ro {
                    return false;
                }
                if self.snippet.is_some() {
                    if !self.snippet_move(!ext) && ext {
                        return true;
                    }
                    if self.snippet.is_some() || !ext {
                        return true;
                    }
                }
                if ext {
                    self.indent_lines(app, true);
                } else {
                    self.tab(app);
                }
            }
            VirtualKey::ESCAPE => return self.escape(),
            _ => return false,
        }
        true
    }

    // ---- mouse ---------------------------------------------------------------

    /// Re-evaluates the Ctrl+hover link at the mouse.
    fn update_link(&mut self) {
        let new = if self.ctrl_down {
            self.mouse
                .and_then(|p| self.char_pos_at(p))
                .and_then(|pos| {
                    self.word_range_at(pos)
                        .filter(|w| w.start.col <= pos.col && pos.col < w.end.col)
                })
        } else {
            None
        };
        if new != self.link {
            self.link = new;
            self.ctl.set_cursor(if new.is_some() {
                Cursor::HandPoint
            } else {
                Cursor::IBeam
            });
            self.ctl.invalidate();
        }
    }

    pub(crate) fn on_mouse_down(&mut self, app: &mut App, args: &MouseArgs) {
        self.measure_app(app);
        let p = Point::new(
            args.x - self.frame_inset.get().0,
            args.y - self.frame_inset.get().1,
        );
        self.mouse = Some(p);
        let ctrl = args.shift.contains(ShiftKey::Ctrl);
        let alt = args.shift.contains(ShiftKey::Alt);
        let shift = args.shift.contains(ShiftKey::Shift);
        // Popups first.
        if let Some(i) = self.completion_row_at(p) {
            let again = self.completion.as_ref().is_some_and(|c| c.selected == i)
                && self
                    .last_click
                    .is_some_and(|(t, _, _)| t.elapsed() < Duration::from_millis(500));
            if let Some(c) = &mut self.completion {
                c.selected = i;
            }
            self.last_click = Some((Instant::now(), p, 1));
            self.ctl.invalidate();
            if again {
                self.accept_completion(app);
            } else {
                self.announce_completion(app);
            }
            return;
        }
        if self.over_popup(p) {
            return;
        }
        self.hide_hover();
        if self.completion.is_some() {
            self.hide_completions();
        }
        let g = self.geom();
        // The gutter: its owner first (breakpoints).  The whole glyph
        // margin is the target, over the sticky headers too (their own
        // lines); the rest of the gutter there scrolls to the header.
        if p.x >= 0 && p.x < g.text.left && p.y >= 0 && p.y < g.text.bottom {
            let area = if g.glyph.width() > 0 && p.x < g.glyph.right {
                GutterArea::Glyph
            } else if g.fold.width() > 0 && p.x >= g.fold.left {
                GutterArea::Fold
            } else {
                GutterArea::Numbers
            };
            let lh = self.line_h.get().max(1);
            let over_sticky = self.sticky_scroll && p.y < self.sticky_lines().len() as i32 * lh;
            let line = if over_sticky && area != GutterArea::Glyph {
                None
            } else {
                self.gutter_line_at(p)
            };
            if let Some(line) = line {
                let marks = self
                    .gutter_marks_at(line)
                    .into_iter()
                    .map(|(l, m)| (l, m.tag))
                    .collect();
                let mut a = GutterClickArgs {
                    line,
                    button: args.button,
                    area,
                    shift: args.shift,
                    marks,
                    handled: false,
                };
                // A draggable mark (the execution pointer): a drag moves it,
                // a release on the same line is the click.
                if area == GutterArea::Glyph
                    && args.button == MouseButton::Left
                    && let Some((layer, mark)) = self
                        .gutter_marks_at(line)
                        .into_iter()
                        .find(|(_, m)| m.draggable)
                {
                    self.gutter_drag = Some(decorations::GutterDrag {
                        layer,
                        mark,
                        to: line,
                        click: a,
                    });
                    self.drag = Some(Drag::GutterMark);
                    return;
                }
                crate::fire!(self.on_gutter_click, app, self, &mut a);
                if a.handled {
                    self.ctl.invalidate();
                    return;
                }
            }
        }
        // A sticky scroll header: scroll to it.
        // (It covers the rows below it: no gutter or text click there.)
        if self.sticky_scroll && p.y >= 0 && p.x < g.text.right {
            let sticky = self.sticky_lines();
            let i = (p.y / self.line_h.get().max(1)) as usize;
            if let Some(&line) = sticky.get(i) {
                if args.button != MouseButton::Left {
                    return;
                }
                self.set_caret(TextPos::new(line, self.line_len(line)), false);
                self.scroll_to_line(line.saturating_sub(i));
                return;
            }
        }
        if g.text.contains(p) && !self.d().vrows.is_empty() {
            let row = self.top_row + (p.y / self.line_h.get().max(1)) as usize;
            if let RowKind::Virtual { line, index } = self.row_kind(row) {
                if let Some((layer, vl)) = self
                    .virtual_lines_above(line)
                    .get(index)
                    .map(|(l, v)| (l.to_string(), (*v).clone()))
                {
                    // Virtual lines are drawn in the smaller font from the
                    // line's indentation.
                    let x = (p.x - g.text_x) as f64 - self.indent_x(line);
                    let part = if x < 0.0 {
                        None
                    } else {
                        vl.part_at((x / self.small_wf.get()) as usize)
                    };
                    let tag = part.map_or(vl.tag, |k| vl.parts[k].2);
                    let mut a = VirtualLineClickArgs {
                        line,
                        layer,
                        tag,
                        text: vl.text,
                        button: args.button,
                        part,
                    };
                    crate::fire!(self.on_virtual_line_click, app, self, &mut a);
                }
                return;
            }
        }
        if args.button != MouseButton::Left {
            if args.button == MouseButton::Right && g.text.contains(p) {
                let pos = self.point_to_pos(p);
                let r = self.selection();
                if !r.touches(pos) || r.is_empty() {
                    self.set_caret(pos, false);
                }
            }
            return;
        }
        if let Some(mm) = g.minimap.filter(|m| m.contains(p)) {
            let (sy, sh) = self.minimap_slider(mm);
            if p.y >= sy && p.y < sy + sh {
                self.drag = Some(Drag::Minimap { grab: p.y - sy });
            } else {
                // Center the clicked line.
                let row = self.minimap_first_row(mm) + ((p.y - mm.top) / 2).max(0) as usize;
                self.top_row = row
                    .saturating_sub(self.visible_rows() / 2)
                    .min(self.max_top_row());
                let (sy, _) = self.minimap_slider(mm);
                self.drag = Some(Drag::Minimap { grab: p.y - sy });
                self.ctl.invalidate();
            }
            return;
        }
        if let Some(ru) = g.ruler.filter(|r| r.contains(p)) {
            let row = ((p.y - ru.top).max(0) as i64 * self.row_count() as i64
                / ru.height().max(1) as i64) as usize;
            self.top_row = row
                .saturating_sub(self.visible_rows() / 2)
                .min(self.max_top_row());
            self.ctl.invalidate();
            return;
        }
        if p.x < g.text.left && p.y < g.text.bottom {
            let pos = self.point_to_pos(Point::new(g.text.left, p.y));
            if p.x >= g.fold.left
                && self.show_folding
                && self.d().folds.iter().any(|f| f.start == pos.line)
            {
                self.toggle_fold(pos.line);
                return;
            }
            // Line numbers select lines.
            let n = self.line_count();
            let start = if shift {
                TextPos::new(self.psel().anchor.line, 0)
            } else {
                TextPos::new(pos.line, 0)
            };
            let end = if pos.line + 1 < n {
                TextPos::new(pos.line + 1, 0)
            } else {
                TextPos::new(pos.line, self.line_len(pos.line))
            };
            self.select(start, end);
            self.drag = Some(Drag::Lines { origin: start.line });
            return;
        }
        if !g.text.contains(p) {
            return;
        }
        // Click counting (double: word, triple: line).
        let now = Instant::now();
        let count = match self.last_click {
            Some((t, q, n))
                if now.duration_since(t) < Duration::from_millis(500)
                    && (q.x - p.x).abs() <= 4
                    && (q.y - p.y).abs() <= 4 =>
            {
                (n % 3) + 1
            }
            _ => 1,
        };
        self.last_click = Some((now, p, count));
        let pos = self.point_to_pos(p);
        // The folded marker unfolds.
        if self.is_folded(pos.line) && pos.col == self.line_len(pos.line) {
            let text = self.line_text(pos.line);
            let end_x = g.text_x + self.line_geom(pos.line, &text).end_x.round() as i32;
            if p.x > end_x {
                self.unfold(pos.line);
                return;
            }
        }
        // Ghost text after the end of the line is clickable (version hints).
        if !ctrl && !alt && !shift && pos.col == self.line_len(pos.line) && !self.word_wrap {
            let ghosts: Vec<String> = self
                .ghost_texts_at(pos.line)
                .into_iter()
                .filter(|g| g.col.is_none())
                .map(|g| g.text.clone())
                .collect();
            if !ghosts.is_empty() {
                let text = self.line_text(pos.line);
                let end_x = g.text_x + self.line_geom(pos.line, &text).end_x.round() as i32;
                let width = (ghosts.iter().map(|t| t.chars().count()).sum::<usize>() as f64
                    * self.char_wf.get()) as i32
                    + 8;
                if p.x > end_x && p.x < end_x + width {
                    let mut a = GhostClickArgs {
                        line: pos.line,
                        text: ghosts.concat(),
                    };
                    crate::fire!(self.on_ghost_click, app, self, &mut a);
                    return;
                }
            }
        }
        if ctrl && !alt {
            self.set_caret(pos, false);
            if let Some(cp) = self.char_pos_at(p)
                && self.word_range_at(cp).is_some()
            {
                self.link = None;
                let mut at = cp;
                crate::fire!(self.on_definition_request, app, self, &mut at);
            }
            return;
        }
        if alt && shift && !ctrl {
            // A column (box) selection from here.
            let x = (p.x - g.text_x) as f64;
            self.dm().select(pos, pos);
            self.cursor_moved();
            self.drag = Some(Drag::Column { line: pos.line, x });
            return;
        }
        if alt && !shift {
            // Add a cursor (or remove the one clicked).
            let remove = {
                let sels = self.sels();
                (sels.len() > 1)
                    .then(|| sels.iter().position(|s| s.is_empty() && s.caret == pos))
                    .flatten()
            };
            if let Some(i) = remove {
                let mut d = self.dm();
                d.sels.remove(i);
                d.primary = d.sels.len() - 1;
                drop(d);
                self.cursor_moved();
                return;
            }
            {
                let mut d = self.dm();
                d.sels.push(Selection::at(pos));
                d.normalize_sels();
                d.primary = d
                    .sels
                    .iter()
                    .position(|s| s.range().touches(pos))
                    .unwrap_or(0);
            }
            self.cursor_moved();
            self.drag = Some(Drag::Text {
                unit: 1,
                origin: TextRange::empty(pos),
            });
            return;
        }
        // Inside the selection: a drag takes the text along, a click only
        // puts the caret there.
        if count == 1 && !shift && !self.read_only && self.sels().len() == 1 {
            let r = self.sels()[0].range();
            if r.start != r.end && pos >= r.start && pos < r.end {
                self.drag = Some(Drag::MoveText {
                    range: r,
                    from: p,
                    moved: false,
                    to: pos,
                });
                return;
            }
        }
        if shift {
            self.set_caret(pos, true);
            let a = self.psel().anchor;
            self.drag = Some(Drag::Text {
                unit: 1,
                origin: TextRange::empty(a),
            });
            return;
        }
        let origin = match count {
            2 => self.word_at(pos),
            3 => {
                let n = self.line_count();
                let end = if pos.line + 1 < n {
                    TextPos::new(pos.line + 1, 0)
                } else {
                    TextPos::new(pos.line, self.line_len(pos.line))
                };
                TextRange::new(TextPos::new(pos.line, 0), end)
            }
            _ => TextRange::empty(pos),
        };
        self.select(origin.start, origin.end);
        self.drag = Some(Drag::Text {
            unit: count,
            origin,
        });
    }

    /// Extends a drag selection to the client point `p`.
    fn drag_to(&mut self, p: Point) {
        match self.drag {
            Some(Drag::Text { unit, origin }) => {
                let pos = self.point_to_pos(p);
                let (a, c) = match unit {
                    2 => {
                        let w = self.word_at(pos);
                        if pos < origin.start {
                            (origin.end, w.start)
                        } else {
                            (origin.start, w.end.max(origin.end))
                        }
                    }
                    3 => {
                        let n = self.line_count();
                        if pos.line < origin.start.line {
                            (origin.end, TextPos::new(pos.line, 0))
                        } else {
                            let end = if pos.line + 1 < n {
                                TextPos::new(pos.line + 1, 0)
                            } else {
                                TextPos::new(pos.line, self.line_len(pos.line))
                            };
                            (origin.start, end)
                        }
                    }
                    _ => (origin.start, pos),
                };
                let s = self.psel();
                if s.anchor != a || s.caret != c {
                    {
                        let mut d = self.dm();
                        let p = d.primary;
                        d.sels[p] = Selection::new(a, c);
                        d.normalize_sels();
                    }
                    self.reveal_x(c);
                    self.ctl.invalidate();
                }
            }
            Some(Drag::Lines { origin }) => {
                let g = self.geom();
                let pos = self.point_to_pos(Point::new(g.text.left, p.y));
                let n = self.line_count();
                let (a, c) = if pos.line < origin {
                    let e = if origin + 1 < n {
                        TextPos::new(origin + 1, 0)
                    } else {
                        TextPos::new(origin, self.line_len(origin))
                    };
                    (e, TextPos::new(pos.line, 0))
                } else {
                    let e = if pos.line + 1 < n {
                        TextPos::new(pos.line + 1, 0)
                    } else {
                        TextPos::new(pos.line, self.line_len(pos.line))
                    };
                    (TextPos::new(origin, 0), e)
                };
                {
                    let mut d = self.dm();
                    d.sels = vec![Selection::new(a, c)];
                    d.primary = 0;
                }
                self.ctl.invalidate();
            }
            Some(Drag::Column { line, x }) => {
                let g = self.geom();
                let pos = self.point_to_pos(p);
                let x1 = (p.x - g.text_x) as f64;
                let (a, b) = if pos.line < line {
                    (pos.line, line)
                } else {
                    (line, pos.line)
                };
                let mut sels = Vec::new();
                let mut l = a;
                loop {
                    if !self.is_line_hidden(l) {
                        let c0 = self.col_at_x_pub(l, x);
                        let c1 = self.col_at_x_pub(l, x1);
                        sels.push(Selection::new(TextPos::new(l, c0), TextPos::new(l, c1)));
                    }
                    if l >= b {
                        break;
                    }
                    l += 1;
                }
                if !sels.is_empty() {
                    // The caret of the row under the mouse is primary.
                    let prim = if pos.line < line { 0 } else { sels.len() - 1 };
                    {
                        let mut d = self.dm();
                        d.sels = sels;
                        d.primary = prim;
                    }
                    self.reveal_x(pos);
                    self.ctl.invalidate();
                }
            }
            Some(Drag::GutterMark) => {
                // The line under the mouse, wherever it is across.
                let g = self.geom();
                let to = self.gutter_line_at(Point::new(
                    g.glyph.left.max(0),
                    p.y.clamp(0, (g.text.bottom - 1).max(0)),
                ));
                if let (Some(to), Some(d)) = (to, self.gutter_drag.as_mut())
                    && d.to != to
                {
                    d.to = to;
                    self.ctl.invalidate();
                }
            }
            Some(Drag::MoveText {
                range, from, moved, ..
            }) => {
                let to = self.point_to_pos(p);
                let moved = moved || (p.x - from.x).abs() > 4 || (p.y - from.y).abs() > 4;
                self.drag = Some(Drag::MoveText {
                    range,
                    from,
                    moved,
                    to,
                });
                if moved {
                    self.ctl.invalidate();
                }
            }
            Some(Drag::Minimap { grab }) => {
                if let Some(mm) = self.geom().minimap {
                    let row = self.minimap_row_for_slider(mm, p.y - grab);
                    if row != self.top_row {
                        self.top_row = row;
                        self.ctl.invalidate();
                    }
                }
            }
            None => {}
        }
    }

    /// The mouse was released while a gutter mark was pressed: dropped on
    /// another line, [`CodeEdit::on_gutter_drag`]; else the click it was.
    pub(crate) fn end_gutter_drag(&mut self, app: &mut App) {
        let Some(d) = self.gutter_drag.take() else {
            return;
        };
        self.ctl.invalidate();
        if d.to != d.click.line {
            let mut a = GutterDragArgs {
                layer: d.layer,
                tag: d.mark.tag,
                from: d.click.line,
                to: d.to,
            };
            crate::fire!(self.on_gutter_drag, app, self, &mut a);
        } else {
            let mut a = d.click;
            crate::fire!(self.on_gutter_click, app, self, &mut a);
        }
    }

    /// The gutter mark being dragged and the line it would go to (painted
    /// there while the mouse is down).
    pub(crate) fn dragged_mark(&self) -> Option<(usize, &GutterMark)> {
        self.gutter_drag
            .as_ref()
            .filter(|d| d.to != d.click.line)
            .map(|d| (d.to, &d.mark))
    }

    pub(crate) fn on_mouse_move(&mut self, app: &mut App, args: &MouseMoveArgs) {
        self.measure_app(app);
        let p = Point::new(
            args.x - self.frame_inset.get().0,
            args.y - self.frame_inset.get().1,
        );
        let was_in_gutter = self.mouse.is_some_and(|m| m.x < self.geom().text.left);
        let was_hint = self.gutter_hint.as_ref().and(self.glyph_hover_line());
        self.mouse = Some(p);
        let g = self.geom();
        let in_gutter = p.x < g.text.left;
        if in_gutter != was_in_gutter && self.show_folding {
            self.ctl.invalidate();
        }
        // The hint glyph follows the mouse down the glyph margin.
        if self.gutter_hint.is_some() && self.glyph_hover_line() != was_hint {
            self.ctl.invalidate();
        }
        if self.drag.is_some() {
            self.drag_to(p);
            return;
        }
        self.ctrl_down = args.shift.contains(ShiftKey::Ctrl);
        let over_popup = self.over_popup(p);
        let cursor = if over_popup || !g.text.contains(p) {
            Cursor::Arrow
        } else if self.ctrl_down && self.link.is_some() {
            Cursor::HandPoint
        } else {
            Cursor::IBeam
        };
        self.update_link();
        let cursor = if self.link.is_some() && !over_popup {
            Cursor::HandPoint
        } else {
            cursor
        };
        if self.ctl.cursor() != cursor {
            self.ctl.set_cursor(cursor);
        }
        // Hover tracking.
        if over_popup {
            if self.hover_box().is_some_and(|b| b.rect.contains(p)) {
                self.hover_hide_at = None;
            }
            return;
        }
        match self.char_pos_at(p) {
            Some(pos) => {
                let key = self
                    .word_range_at(pos)
                    .filter(|w| w.start.col <= pos.col && pos.col < w.end.col)
                    .map_or(pos, |w| w.start);
                let same = self.hover_track.is_some_and(|(k, _, _)| k == key);
                if !same {
                    self.cancel_hover_request();
                    self.hover_track = Some((key, Instant::now(), false));
                }
                if let Some(h) = &self.hover {
                    let on_it = self
                        .word_range_at(h.pos)
                        .map_or(h.pos == pos, |w| w.touches(pos));
                    if !on_it && self.hover_hide_at.is_none() {
                        self.hover_hide_at = Some(Instant::now() + Duration::from_millis(300));
                    } else if on_it {
                        self.hover_hide_at = None;
                    }
                }
            }
            None => {
                self.cancel_hover_request();
                self.hover_track = None;
                if self.hover.is_some() && self.hover_hide_at.is_none() {
                    self.hover_hide_at = Some(Instant::now() + Duration::from_millis(300));
                }
            }
        }
    }

    pub(crate) fn on_mouse_leave(&mut self) {
        self.cancel_hover_request();
        self.hover_track = None;
        let was_in_gutter = self.mouse.is_some_and(|m| m.x < self.geom().text.left);
        self.mouse = None;
        if self.hover.is_some() {
            self.hover_hide_at = Some(Instant::now() + Duration::from_millis(300));
        }
        if self.link.take().is_some() || was_in_gutter {
            self.ctl.invalidate();
        }
    }

    pub(crate) fn on_dbl_click(&mut self) {
        // The press already selected the word when it counted two clicks.
        let fresh = self
            .last_click
            .is_some_and(|(t, _, n)| n >= 2 && t.elapsed() < Duration::from_millis(500));
        if !fresh {
            let w = self.word_at(self.caret());
            self.select(w.start, w.end);
            if let Some((t, p, _)) = self.last_click {
                self.last_click = Some((t, p, 2));
            }
        }
    }

    pub(crate) fn on_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        self.measure_app(app);
        let notches = (args.delta.abs() / 120).max(1) as isize;
        let down = args.delta < 0;
        // The wheel position is in screen terms on some widgetsets: use the
        // last mouse position for popups.
        let at = self.mouse;
        if let Some(p) = at {
            if self.hover_box().is_some_and(|b| b.rect.contains(p)) {
                self.scroll_hover(if down { notches * 3 } else { -notches * 3 });
                args.handled = true;
                return;
            }
            if self
                .completion_box()
                .is_some_and(|(b, ..)| b.rect.contains(p))
            {
                if let Some(c) = &mut self.completion {
                    let max = c.filtered.len().saturating_sub(COMPLETION_ROWS) as isize;
                    c.top = (c.top as isize + if down { notches * 3 } else { -notches * 3 })
                        .clamp(0, max) as usize;
                    self.ctl.invalidate();
                }
                args.handled = true;
                return;
            }
        }
        self.hide_hover();
        if args.shift.contains(ShiftKey::Ctrl) {
            let mut z = (self.zoom + if down { -1 } else { 1 }).clamp(-8, 32);
            if z != self.zoom {
                self.set_zoom(z);
                crate::fire!(self.on_zoom, app, self, &mut z);
            }
            args.handled = true;
            return;
        }
        if args.shift.contains(ShiftKey::Shift) {
            self.on_scroll(ScrollArgs {
                horizontal: true,
                code: if down {
                    ScrollCode::LineDown
                } else {
                    ScrollCode::LineUp
                },
            });
        } else {
            // (A notch is 120: three rows.  The thumb of the terminal sends 40 for a row.)
            let rows = (args.delta.abs() as isize * 3 / 120).max(1);
            self.scroll_by_rows(if down { rows } else { -rows });
        }
        args.handled = true;
        self.notify(app);
    }

    /// Periodic work: caret blink, hover delay and grace, drag
    /// auto-scroll, stale folds and matches, notifications.
    pub(crate) fn on_idle(&mut self, app: &mut App) {
        let now = Instant::now();
        self.sync_doc(app);
        self.tick_completion_pending(now);
        let (stale, paused, retry) = {
            let d = self.d();
            let paused = now.duration_since(d.last_change) >= Duration::from_millis(REFRESH_MS);
            let retry = d.syntax.as_ref().is_some_and(|s| s.retry_due());
            (d.folds_stale || d.search_stale, paused, retry)
        };
        if stale && paused {
            self.refresh_stale();
            self.ctl.invalidate();
        }
        // A parse that timed out is tried again once typing pauses (EDITOR-14).
        if paused && retry {
            let mut g = self.dm();
            let d = &mut *g;
            if let Some(s) = d.syntax.as_mut() {
                s.retry(&d.rope);
            }
            d.touch();
            d.folds_stale = true;
            drop(g);
            self.ctl.invalidate();
        }
        if self.ctl.focused {
            let on =
                (now.duration_since(self.blink_epoch).as_millis() / BLINK_MS).is_multiple_of(2);
            if on != self.blink_on {
                self.blink_on = on;
                self.ctl.invalidate();
            }
        }
        if let Some((pos, since, fired)) = self.hover_track
            && !fired
            && now.duration_since(since) >= Duration::from_millis(self.hover_delay as u64)
            && self.drag.is_none()
        {
            self.hover_track = Some((pos, since, true));
            let diagnosed =
                self.d().diagnostics_at(pos).next().is_some() || !self.d().marks_at(pos).is_empty();
            if diagnosed && self.hover.as_ref().is_none_or(|h| h.pos != pos) {
                self.show_hover(pos, "");
            }
            let mut at = pos;
            crate::fire!(self.on_hover_request, app, self, &mut at);
        }
        if let Some(t) = self.hover_hide_at
            && now >= t
        {
            self.hide_hover();
        }
        // Dragging past the edge scrolls.
        if let (Some(Drag::Text { .. } | Drag::Column { .. } | Drag::MoveText { .. }), Some(p)) =
            (self.drag, self.mouse)
        {
            let g = self.geom();
            if p.y < 0 {
                self.scroll_by_rows(-1);
                self.drag_to(p);
            } else if p.y >= g.text.bottom {
                self.scroll_by_rows(1);
                self.drag_to(p);
            }
        }
        self.notify(app);
    }
}
