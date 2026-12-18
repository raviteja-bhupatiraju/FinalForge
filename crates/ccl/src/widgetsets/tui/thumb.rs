//! The thumb a list, a tree or a memo shows on its frame, as something to press: the frame's last column is a track.
//! A press on the track above or below the thumb pages, a press on the thumb and a drag move it, the way the scroll
//! bar of a window does.  (The wheel and the keys are the controls' own.)
//!
//! The skin (`stdskin.rs`) leaves a [`ThumbHit`] for every thumb it draws; the widgetset keeps them for the frame
//! and turns the pointer into wheel messages for the control: it has no other way to scroll a list without selecting
//! in it, and one notch of 40 is one line.

use super::*;

/// A thumb as drawn, in the cells of the grid it was drawn on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThumbHit {
    pub id: ComponentId,
    /// The column of the track.
    pub col: i32,
    /// The first row of the track and its length.
    pub a: i32,
    pub len: i32,
    /// The length of the thumb and where it starts in the track (0 to `len - n`).
    pub n: i32,
    pub at: i32,
    /// The first row shown, the rows shown, the rows there are.
    pub top: usize,
    pub view: usize,
    pub total: usize,
}

impl ThumbHit {
    /// The first row for a thumb that starts `at` cells down the track.
    pub fn top_for(&self, at: i32) -> i64 {
        let travel = (self.total - self.view) as i64;
        let room = (self.len - self.n).max(1) as i64;
        ((at as i64).clamp(0, room) * travel + room / 2) / room
    }
}

/// A thumb that is being dragged.
#[derive(Clone, Copy, Debug)]
pub(super) struct ThumbDrag {
    pub hit: ThumbHit,
    /// The cell of the thumb the pointer holds.
    pub grab: i32,
    /// The first row the control shows, as far as the wheel messages sent say.
    pub top: i64,
}

impl TuiWidgetset {
    /// Wheel notches that move the list `lines` down (up for a negative number).
    fn scroll_lines(&mut self, id: ComponentId, lines: i64) {
        if lines == 0 {
            return;
        }
        let delta = (-lines * 40).clamp(i32::MIN as i64 / 2, i32::MAX as i64 / 2) as i32;
        self.pending.push(InputEvent::Message(
            id,
            Message::MouseWheel(MouseWheelArgs {
                shift: self.shift,
                delta,
                pos: Point::default(),
                handled: false,
            }),
        ));
        self.dirty = true;
    }

    /// The thumb track under a cell, when what is there is the frame of a list that scrolls and no window covers it.
    fn thumb_at(&self, app: &App, col: i32, row: i32) -> Option<ThumbHit> {
        let Some(Hit::Client(g)) = self.hit(app, col, row) else {
            return None;
        };
        if !Self::accepts_input(app, g.form) {
            return None;
        }
        self.thumbs
            .iter()
            .find(|(form, t)| *form == g.form && t.col == col && row >= t.a && row < t.a + t.len)
            .map(|(_, t)| *t)
    }

    /// A mouse event on a thumb track or in the drag of a thumb: whether it was used up.
    pub(super) fn thumb_mouse(&mut self, app: &App, kind: MouseKind, col: i32, row: i32) -> bool {
        match kind {
            MouseKind::Down(MouseButton::Left) => {
                let Some(t) = self.thumb_at(app, col, row) else {
                    return false;
                };
                self.hint = None;
                let rel = row - t.a;
                if rel >= t.at && rel < t.at + t.n {
                    self.thumb_drag = Some(ThumbDrag {
                        hit: t,
                        grab: rel - t.at,
                        top: t.top as i64,
                    });
                } else {
                    // A page: all the rows shown but one.
                    let page = (t.view as i64 - 1).max(1);
                    self.scroll_lines(
                        t.id,
                        if rel < t.at {
                            -page.min(t.top as i64)
                        } else {
                            page.min((t.total - t.view - t.top.min(t.total - t.view)) as i64)
                        },
                    );
                }
                self.dirty = true;
                true
            }
            MouseKind::Move if self.thumb_drag.is_some() => {
                // A move with no button held: the release got lost.
                self.thumb_drag = None;
                false
            }
            MouseKind::Drag(MouseButton::Left) if self.thumb_drag.is_some() => {
                if let Some(d) = self.thumb_drag {
                    let want = d.hit.top_for(row - d.hit.a - d.grab);
                    self.scroll_lines(d.hit.id, want - d.top);
                    self.thumb_drag = Some(ThumbDrag { top: want, ..d });
                }
                true
            }
            MouseKind::Up(MouseButton::Left) if self.thumb_drag.is_some() => {
                self.thumb_drag = None;
                self.dirty = true;
                true
            }
            _ => false,
        }
    }
}
