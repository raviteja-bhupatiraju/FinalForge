//! Text selection on a touch screen: the floating Cut / Copy / Paste / Select all bar that a long
//! press or a double tap on an edit brings up, and the two teardrop handles at the ends of the
//! selection that the finger drags.  The widgetset draws them over the form (like the ripples) and
//! turns touches on them into key presses (the shortcuts) and mouse drags on the edit.

use super::*;
use crate::controls::EditCommand;
use crate::stdctrls::Edit;
use crate::types::Font;

/// What the selection UI shows: the bar's buttons (rect, label), the bar's own rect, and the handles' tips.
type SelLayout = (Vec<(Rect, String)>, Option<Rect>, Vec<Point>);

pub(super) struct SelUi {
    pub id: ComponentId,
    pub form: ComponentId,
    pub w: usize,
    /// The bar's buttons as last drawn (window space) and what they do.
    pub items: Vec<(Rect, EditCommand)>,
    /// The handles' tips (window space): selection start and end.
    pub handles: Vec<Point>,
    /// A handle being dragged: 0 start, 1 end.
    pub drag: Option<usize>,
    /// The bar is shown (a selection exists or the field is empty and can take a paste).
    pub bar: bool,
    /// The text when the bar came up (typing hides the bar) and whether a selection was seen.
    pub text: String,
    pub had_sel: bool,
}

const BAR_H: i32 = 44;
const HANDLE_R: i32 = 11;

fn label(c: EditCommand) -> &'static str {
    match c {
        EditCommand::Cut => "Cut",
        EditCommand::Copy => "Copy",
        EditCommand::Paste => "Paste",
        EditCommand::SelectAll => "Select all",
        _ => "",
    }
}

impl SkiaWidgetset {
    /// Whether `id` is an edit the bar works on.
    fn selectable(app: &App, id: ComponentId) -> bool {
        app.get::<Edit>(id).is_some()
    }

    /// The bar and handles for the edit at `cp` (form client space): after a long press or a double tap.
    pub(super) fn show_selection(&mut self, app: &App, w: usize, form: ComponentId, cp: Point) {
        let Some((mut id, _)) = app.control_at_pos(form, cp) else {
            return;
        };
        for _ in 0..3 {
            if Self::selectable(app, id) {
                let text = app
                    .get::<Edit>(id)
                    .map(|e| e.text().to_string())
                    .unwrap_or_default();
                self.sel = Some(selection::SelUi {
                    id,
                    form,
                    w,
                    items: Vec::new(),
                    handles: Vec::new(),
                    drag: None,
                    bar: true,
                    text,
                    had_sel: false,
                });
                self.mark_dirty_fx(w);
                return;
            }
            match app.control(id).and_then(|c| c.ctl().parent()) {
                Some(p) => id = p,
                None => return,
            }
        }
    }

    pub(super) fn hide_selection(&mut self) {
        if let Some(s) = self.sel.take() {
            self.mark_dirty_fx(s.w);
        }
    }

    /// A touch at `p` (window space): on the bar or a handle it is taken here.
    pub(super) fn selection_down(&mut self, app: &App, w: usize, p: Point) -> bool {
        let Some(s) = self.sel.as_mut() else {
            return false;
        };
        if s.w != w {
            return false;
        }
        if let Some((_, cmd)) = s.items.iter().find(|(r, _)| r.contains(p)).copied() {
            let (id, form) = (s.id, s.form);
            let _ = (id, form);
            let ctrl = ShiftState::of(&[ShiftKey::Ctrl]);
            let key = match cmd {
                EditCommand::Cut => VirtualKey(0x58),
                EditCommand::Copy => VirtualKey(0x43),
                EditCommand::Paste => VirtualKey(0x56),
                _ => VirtualKey(0x41),
            };
            self.pending.push(InputEvent::KeyDown { key, shift: ctrl });
            self.pending.push(InputEvent::KeyUp { key, shift: ctrl });
            if cmd == EditCommand::SelectAll {
                // The bar stays for the whole text.
                self.mark_dirty_fx(w);
            } else {
                self.hide_selection();
            }
            return true;
        }
        if let Some(i) = s
            .handles
            .iter()
            .position(|h| (h.x - p.x).abs() <= 22 && (p.y - h.y).abs() <= 28)
        {
            // Dragging a handle: a press at the other end, then moves.
            let (id, form) = (s.id, s.form);
            let other = s.handles.get(1 - i).copied().unwrap_or_default();
            s.drag = Some(i);
            s.bar = false;
            let org = self
                .client_rect(app, form)
                .map(|r| r.top_left())
                .unwrap_or_default();
            let mid = Self::control_rect(app, id)
                .map(|r| r.top + r.height() / 2)
                .unwrap_or(0);
            let at = Point::new(other.x - org.x, mid);
            self.pending.push(InputEvent::MouseMove {
                form,
                shift: self.shift,
                pos: at,
            });
            // (A plain press: two presses close together are not a double click here.)
            self.pending.push(InputEvent::MouseDown {
                form,
                button: MouseButton::Left,
                shift: self.shift,
                pos: at,
            });
            self.pointer.pressed = Some((form, MouseButton::Left));
            self.pointer.last_click = None;
            self.mark_dirty_fx(w);
            return true;
        }
        // Anywhere else the bar goes away (the touch goes on).
        self.hide_selection();
        false
    }

    pub(super) fn selection_dragging(&self) -> bool {
        self.sel.as_ref().is_some_and(|s| s.drag.is_some())
    }

    pub(super) fn selection_move(&mut self, app: &App, p: Point) {
        let Some(s) = self.sel.as_ref() else { return };
        let (id, form) = (s.id, s.form);
        let org = self
            .client_rect(app, form)
            .map(|r| r.top_left())
            .unwrap_or_default();
        let mid = Self::control_rect(app, id)
            .map(|r| r.top + r.height() / 2)
            .unwrap_or(0);
        self.pending.push(InputEvent::MouseMove {
            form,
            shift: self.shift,
            pos: Point::new(p.x - org.x, mid),
        });
    }

    pub(super) fn selection_up(&mut self, app: &App, p: Point) {
        let Some(s) = self.sel.as_mut() else { return };
        let (id, form, w) = (s.id, s.form, s.w);
        s.drag = None;
        s.bar = true;
        let org = self
            .client_rect(app, form)
            .map(|r| r.top_left())
            .unwrap_or_default();
        let mid = Self::control_rect(app, id)
            .map(|r| r.top + r.height() / 2)
            .unwrap_or(0);
        self.mouse_event(
            app,
            w,
            form,
            MouseButton::Left,
            false,
            Point::new(p.x - org.x, mid),
        );
        self.mark_dirty_fx(w);
    }

    /// Computes where the bar and handles are, for drawing and for touches; `None`: nothing to show.
    pub(super) fn selection_layout(&mut self, app: &App) -> Option<SelLayout> {
        let s = self.sel.as_ref()?;
        let (id, form, w, bar_on) = (s.id, s.form, s.w, s.bar);
        let Some(edit) = app.get::<Edit>(id) else {
            self.sel = None;
            return None;
        };
        let focused = app.focused() == Some(id);
        if !focused {
            self.sel = None;
            return None;
        }
        let (a, len) = (edit.sel_start(), edit.sel_length());
        let s = self.sel.as_mut()?;
        s.had_sel |= len > 0;
        if edit.text() != s.text || (len == 0 && s.had_sel && s.drag.is_none()) {
            self.sel = None;
            return None;
        }
        let r = Self::control_rect(app, id)?;
        let org = self.client_rect(app, form)?.top_left();
        let ext = Self::logical_size(&self.wins[w]);
        let font = Font::default();
        // The handles hang just under the line of text, whose height is the edit's own font's.
        let th = TextMetrics::text_height(&self.metrics, &app.effective_font(id));
        let rect = Rect::bounds(r.left + org.x, r.top + org.y, r.width(), r.height());
        let mid = rect.top + rect.height() / 2;
        let tip_y = mid + th / 2 + 2;
        let x_of = |i: usize| rect.left + edit.char_x(&self.metrics, i);
        let mut handles = Vec::new();
        if len > 0 {
            handles.push(Point::new(x_of(a), tip_y));
            handles.push(Point::new(x_of(a + len), tip_y));
        }
        let mut cmds: Vec<EditCommand> = Vec::new();
        let ctl = app.control(id)?;
        for c in [
            EditCommand::Cut,
            EditCommand::Copy,
            EditCommand::Paste,
            EditCommand::SelectAll,
        ] {
            if ctl.edit_command_enabled(c) {
                cmds.push(c);
            }
        }
        let mut items = Vec::new();
        let mut bar = None;
        if bar_on && !cmds.is_empty() {
            let widths: Vec<i32> = cmds
                .iter()
                .map(|c| TextMetrics::text_width(&self.metrics, label(*c), &font) + 28)
                .collect();
            let total: i32 = widths.iter().sum();
            let (sx0, sx1) = if len > 0 {
                (x_of(a), x_of(a + len))
            } else {
                (x_of(a), x_of(a))
            };
            let mut left = ((sx0 + sx1) / 2 - total / 2).clamp(8, (ext.cx - total - 8).max(8));
            let mut top = rect.top - BAR_H - 10;
            if top < 24 {
                top = rect.bottom + HANDLE_R * 2 + 14;
            }
            let b = Rect::bounds(left, top, total, BAR_H);
            for (c, wd) in cmds.iter().zip(&widths) {
                items.push((Rect::bounds(left, top, *wd, BAR_H), label(*c).to_string()));
                left += wd;
            }
            bar = Some(b);
            let list: Vec<(Rect, EditCommand)> = items
                .iter()
                .zip(&cmds)
                .map(|((r, _), c)| (*r, *c))
                .collect();
            if let Some(s) = self.sel.as_mut() {
                s.items = list;
                s.handles = handles.clone();
            }
        } else if let Some(s) = self.sel.as_mut() {
            s.items.clear();
            s.handles = handles.clone();
        }
        Some((items, bar, handles))
    }

    /// Draws the bar and the handles.
    pub(super) fn draw_selection(&mut self, app: &App, w: usize) {
        if !self.sel.as_ref().is_some_and(|s| s.w == w) {
            return;
        }
        let Some((items, bar, handles)) = self.selection_layout(app) else {
            return;
        };
        let scale = self.wins[w].scale;
        let extent = Self::logical_size(&self.wins[w]);
        let Some(surface) = self.wins[w].surface.as_mut() else {
            return;
        };
        let canvas = surface.canvas();
        canvas.save();
        canvas.scale((scale, scale));
        let accent = sk::Color::from_rgb(0x1A, 0x73, 0xE8);
        for h in &handles {
            let mut p = sk::Paint::default();
            p.set_anti_alias(true);
            p.set_color(accent);
            // A teardrop: a circle hanging under the selection's end with its pointed corner at the tip.
            let (tx, ty) = (h.x as f32, h.y as f32);
            let r = HANDLE_R as f32;
            let d = r + 4.0;
            let c = (tx, ty + d);
            canvas.draw_circle(c, r, &p);
            let phi = (r / d).acos();
            let (sx, cy_) = (r * phi.sin(), r * phi.cos());
            let mut path = sk::PathBuilder::new();
            path.move_to((tx, ty));
            path.line_to((c.0 - sx, c.1 - cy_));
            path.line_to((c.0 + sx, c.1 - cy_));
            path.close();
            canvas.draw_path(&path.detach(), &p);
        }
        if let Some(b) = bar {
            let r = sk::Rect::new(b.left as f32, b.top as f32, b.right as f32, b.bottom as f32);
            let mut sh = sk::Paint::default();
            sh.set_anti_alias(true);
            sh.set_color(sk::Color::from_argb(60, 0, 0, 0));
            canvas.draw_round_rect(
                sk::Rect::new(r.left, r.top + 3.0, r.right, r.bottom + 3.0),
                12.0,
                12.0,
                &sh,
            );
            let mut p = sk::Paint::default();
            p.set_anti_alias(true);
            p.set_color(sk::Color::from_rgb(0x2B, 0x2B, 0x2E));
            canvas.draw_round_rect(r, 12.0, 12.0, &p);
            let mut dv = sk::Paint::default();
            dv.set_color(sk::Color::from_argb(70, 255, 255, 255));
            for (i, (ir, _)) in items.iter().enumerate() {
                if i > 0 {
                    canvas.draw_rect(
                        sk::Rect::new(
                            ir.left as f32,
                            ir.top as f32 + 10.0,
                            ir.left as f32 + 1.0,
                            ir.bottom as f32 - 10.0,
                        ),
                        &dv,
                    );
                }
            }
            canvas.restore();
            let mut c = SkiaCanvas::new(canvas, &self.metrics, extent, scale);
            let font = Font::default();
            for (ir, text) in &items {
                let tw = TextMetrics::text_width(&c, text, &font);
                let th = TextMetrics::text_height(&c, &font);
                c.text_out(
                    Point::new(
                        ir.left + (ir.width() - tw) / 2,
                        ir.top + (ir.height() - th) / 2,
                    ),
                    text,
                    &font,
                    Color::Rgb(255, 255, 255),
                );
            }
            return;
        }
        canvas.restore();
    }
}
