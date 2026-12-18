//! Delphi's Edit > Size and Edit > Scale: the selected controls' widths
//! and heights made the smallest, the largest or one value; the selection
//! (with only the form selected, every control of the form) scaled by a
//! percentage.  Each is one undo step.  Design-time only.

use ccl::app::App;
use ccl::component::ComponentId;
use ccl::controls::ControlAccess;
use ccl::extctrls::GroupBox;
use ccl::forms::Form;
use ccl::spin::SpinEdit;
use ccl::stdctrls::{Button, CheckBox, Label, RadioButton};
use ccl::types::*;

use super::DesignSurface;

/// What Size does to the widths (or heights) of the selected controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeMode {
    NoChange,
    /// Shrink to smallest.
    Shrink,
    /// Grow to largest.
    Grow,
    Exactly(i32),
}

/// The sizes `sizes` become under `mode`.
pub fn sized(sizes: &[i32], mode: SizeMode) -> Vec<i32> {
    let (lo, hi) = (
        sizes.iter().copied().min().unwrap_or(0),
        sizes.iter().copied().max().unwrap_or(0),
    );
    sizes
        .iter()
        .map(|&v| match mode {
            SizeMode::NoChange => v,
            SizeMode::Shrink => lo,
            SizeMode::Grow => hi,
            SizeMode::Exactly(n) => n.max(1),
        })
        .collect()
}

/// The scaling factors Scale accepts, in percent.
pub const SCALE_RANGE: std::ops::RangeInclusive<i32> = 25..=400;

/// `r` (bounds in its parent) scaled by `percent`: its edges move, so
/// controls that touched still touch.
pub fn scaled(r: Rect, percent: i32) -> Rect {
    let s = |v: i32| (f64::from(v) * f64::from(percent) / 100.0).round() as i32;
    let (l, t) = (s(r.left), s(r.top));
    Rect::bounds(l, t, (s(r.right) - l).max(1), (s(r.bottom) - t).max(1))
}

/// A font size scaled by `percent` (at least 1 point).
pub fn scaled_font_size(size: i32, percent: i32) -> i32 {
    ((f64::from(size) * f64::from(percent) / 100.0).round() as i32).max(1)
}

impl DesignSurface {
    /// Edit > Size: the widths and heights of the selected controls, as one
    /// undo step.  False when nothing changed.
    pub fn size_selection(&mut self, app: &mut App, width: SizeMode, height: SizeMode) -> bool {
        if self.refuse_locked() {
            return false;
        }
        let ids = self.selected_controls(app);
        let bounds: Vec<Rect> = ids
            .iter()
            .filter_map(|id| app.control(*id).map(|c| c.ctl().bounds()))
            .collect();
        let ws = sized(&bounds.iter().map(Rect::width).collect::<Vec<_>>(), width);
        let hs = sized(&bounds.iter().map(Rect::height).collect::<Vec<_>>(), height);
        if bounds
            .iter()
            .zip(ws.iter().zip(&hs))
            .all(|(b, (w, h))| b.width() == *w && b.height() == *h)
        {
            return false;
        }
        self.checkpoint(app);
        for (id, (w, h)) in ids.iter().zip(ws.into_iter().zip(hs)) {
            if let Some(c) = app.control_mut(*id) {
                c.ctl_mut().set_size(w, h);
            }
        }
        self.after_change(app);
        true
    }

    /// What Scale changes: the selected controls (`false`), or with only
    /// the form selected every control of the form (`true`).
    pub fn scale_targets(&self, app: &App) -> (Vec<ComponentId>, bool) {
        let ids = self.selected_controls(app);
        if ids.is_empty() {
            (self.designed_children(app, self.root()), true)
        } else {
            (ids, false)
        }
    }

    /// The designed child controls of `parent`.
    fn designed_children(&self, app: &App, parent: ComponentId) -> Vec<ComponentId> {
        let (root, me) = (self.root(), self.me());
        app.control(parent)
            .map(|c| c.ctl().children().to_vec())
            .unwrap_or_default()
            .into_iter()
            .filter(|k| *k != me && app.get_dyn(*k).is_some_and(|x| x.owner() == Some(root)))
            .collect()
    }

    /// Edit > Scale: the selected controls and what they hold (with only
    /// the form selected, every control of the form) scaled by `percent`,
    /// with their fonts when `fonts`, as one undo step.  False when
    /// nothing changed.
    pub fn scale_selection(&mut self, app: &mut App, percent: i32, fonts: bool) -> bool {
        if self.refuse_locked() {
            return false;
        }
        let percent = percent.clamp(*SCALE_RANGE.start(), *SCALE_RANGE.end());
        let (tops, whole_form) = self.scale_targets(app);
        if percent == 100 || tops.is_empty() {
            return false;
        }
        // Each control once, even when its container is selected too.
        let mut all: Vec<ComponentId> = Vec::new();
        let mut todo = tops.clone();
        while let Some(id) = todo.pop() {
            if !all.contains(&id) {
                all.push(id);
                todo.extend(self.designed_children(app, id));
            }
        }
        self.checkpoint(app);
        let scale_font = |app: &mut App, id: ComponentId, own: bool| {
            // Controls with their parent's font follow it, unless it is
            // not scaled (a selected control on its own).
            let parent_font = app.control(id).is_some_and(|c| c.ctl().parent_font());
            if parent_font && !own {
                return;
            }
            let mut f = app
                .control(id)
                .map(|c| c.ctl().font().clone())
                .unwrap_or_default();
            if parent_font || f.size <= 0 {
                f = app.effective_font(id);
            }
            if f.size > 0 {
                f.size = scaled_font_size(f.size, percent);
                if let Some(c) = app.control_mut(id) {
                    c.ctl_mut().set_font(f);
                }
            }
        };
        for id in &all {
            if let Some(c) = app.control_mut(*id) {
                let b = scaled(c.ctl().bounds(), percent);
                c.ctl_mut().set_bounds_rect(b);
            }
            if fonts {
                scale_font(app, *id, !whole_form && tops.contains(id));
            }
        }
        if fonts && whole_form {
            scale_font(app, self.root(), true);
        }
        self.after_change(app);
        true
    }
}

/// A dialog form `w` x `h` with OK and Cancel at the bottom right.
fn dialog_form(app: &mut App, title: &str, w: i32, h: i32) -> ComponentId {
    let f = app.create_form::<Form>();
    {
        let form = app.get_mut::<Form>(f).unwrap();
        form.form.set_caption(title);
        form.form.ctl.set_size(w, h);
        form.form.set_position(Position::MainFormCenter);
        form.form.set_border_style(FormBorderStyle::Dialog);
    }
    let me = f.id();
    let cw = app.control(me).map_or(w, |c| c.client_width());
    let ch = app.control(me).map_or(h, |c| c.client_height());
    for (caption, result, x) in [
        ("OK", ModalResult::Ok, cw - 184),
        ("Cancel", ModalResult::Cancel, cw - 92),
    ] {
        let b = app.create_control::<Button>(Some(me), me);
        let btn = app.get_mut::<Button>(b).unwrap();
        btn.ctl.set_caption(caption);
        btn.modal_result = result;
        btn.default = result == ModalResult::Ok;
        btn.cancel = result == ModalResult::Cancel;
        btn.ctl.set_bounds(x, ch - 38, 82, 26);
    }
    me
}

/// The Size dialog: what to do with the widths and with the heights.
/// `current` fills the value boxes (the first selected control's size).
/// `None` when canceled.
pub fn size_dialog(app: &mut App, current: (i32, i32)) -> Option<(SizeMode, SizeMode)> {
    let me = dialog_form(app, "Size", 420, 246);
    // One group: its radio buttons and the value box.
    let group =
        |app: &mut App, caption: &str, x: i32, value: i32| -> (Vec<ComponentId>, ComponentId) {
            let g = app.create_control::<GroupBox>(Some(me), me);
            app[g].set_caption(caption);
            app[g].ctl_mut().set_bounds(x, 10, 190, 150);
            let mut radios = Vec::new();
            for (i, text) in [
                "&No change",
                "&Shrink to smallest",
                "&Grow to largest",
                &format!("{caption}:"),
            ]
            .into_iter()
            .enumerate()
            {
                let r = app.create_control::<RadioButton>(Some(me), g.id());
                app[r].set_caption(text);
                app[r].ctl_mut().set_bounds(12, 16 + i as i32 * 27, 160, 20);
                app[r].set_checked(i == 0);
                radios.push(r.id());
            }
            let spin = app.create_control::<SpinEdit>(Some(me), g.id());
            {
                let s = &mut app[spin];
                s.set_max_value(10000);
                s.set_min_value(1);
                s.set_value(i64::from(value.max(1)));
                s.ctl.set_bounds(88, 96, 86, 23);
            }
            // Typing a value picks it.
            let last = radios[3];
            app[spin].on_change.set(move |app, _, _| {
                if let Some(r) = app.get_mut::<RadioButton>(last) {
                    r.set_checked(true);
                }
            });
            (radios, spin.id())
        };
    let (wr, ws) = group(app, "Width", 12, current.0);
    let (hr, hs) = group(app, "Height", 214, current.1);
    app.sync();
    let r = app.show_modal(me);
    let mode = |app: &App, radios: &[ComponentId], spin: ComponentId| {
        let i = radios
            .iter()
            .position(|r| app.get::<RadioButton>(*r).is_some_and(RadioButton::checked))
            .unwrap_or(0);
        match i {
            1 => SizeMode::Shrink,
            2 => SizeMode::Grow,
            3 => SizeMode::Exactly(app.get::<SpinEdit>(spin).map_or(1, |s| s.value() as i32)),
            _ => SizeMode::NoChange,
        }
    };
    let out = (r == ModalResult::Ok).then(|| (mode(app, &wr, ws), mode(app, &hr, hs)));
    app.destroy(me);
    out
}

/// The Scale dialog: the scaling factor in percent and whether fonts
/// scale too.  `what` says what is scaled.  `None` when canceled.
pub fn scale_dialog(app: &mut App, what: &str) -> Option<(i32, bool)> {
    let me = dialog_form(app, "Scale", 340, 200);
    let note = app.create_control::<Label>(Some(me), me);
    app[note].set_caption(what);
    app[note].ctl.set_bounds(14, 12, 300, 20);
    let label = app.create_control::<Label>(Some(me), me);
    app[label].set_caption("&Scaling factor:");
    app[label].ctl.set_bounds(14, 46, 110, 20);
    let spin = app.create_control::<SpinEdit>(Some(me), me);
    {
        let s = &mut app[spin];
        s.set_max_value(i64::from(*SCALE_RANGE.end()));
        s.set_min_value(i64::from(*SCALE_RANGE.start()));
        s.set_value(100);
        s.set_increment(5);
        s.ctl.set_bounds(126, 43, 80, 23);
    }
    let pct = app.create_control::<Label>(Some(me), me);
    app[pct].set_caption(format!(
        "%  ({}-{})",
        SCALE_RANGE.start(),
        SCALE_RANGE.end()
    ));
    app[pct].ctl.set_bounds(212, 46, 110, 20);
    let fonts = app.create_control::<CheckBox>(Some(me), me);
    app[fonts].set_caption("Scale &fonts");
    app[fonts].set_checked(true);
    app[fonts].ctl.set_bounds(14, 80, 160, 20);
    app.sync();
    app.set_focus(spin.id());
    let r = app.show_modal(me);
    let out = (r == ModalResult::Ok).then(|| (app[spin].value() as i32, app[fonts].checked()));
    app.destroy(me);
    out
}

/// Edit > Size... on designer `surface`.
pub fn run_size(app: &mut App, surface: ComponentId) {
    let Some(first) = app
        .get::<DesignSurface>(surface)
        .and_then(|s| s.selected_controls(app).first().copied())
    else {
        app.show_message("Select the controls to size first.");
        return;
    };
    let b = app
        .control(first)
        .map(|c| c.ctl().bounds())
        .unwrap_or_default();
    if let Some((w, h)) = size_dialog(app, (b.width(), b.height())) {
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.size_selection(app, w, h));
    }
}

/// Edit > Scale... on designer `surface`.
pub fn run_scale(app: &mut App, surface: ComponentId) {
    let Some((ids, whole)) = app
        .get::<DesignSurface>(surface)
        .map(|s| s.scale_targets(app))
    else {
        return;
    };
    if ids.is_empty() {
        app.show_message("The form has no controls to scale.");
        return;
    }
    let what = if whole {
        let name = app
            .get::<DesignSurface>(surface)
            .and_then(|s| app.get_dyn(s.root()))
            .map(|c| c.name().to_string())
            .unwrap_or_default();
        format!("Scales every control of {name}.")
    } else if ids.len() == 1 {
        let name = app
            .get_dyn(ids[0])
            .map(|c| c.name().to_string())
            .unwrap_or_default();
        format!("Scales {name} and what it holds.")
    } else {
        format!("Scales the {} selected controls.", ids.len())
    };
    if let Some((pct, fonts)) = scale_dialog(app, &what) {
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.scale_selection(app, pct, fonts));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_shrink_grow_or_take_one_value() {
        let v = [30, 75, 50];
        assert_eq!(sized(&v, SizeMode::NoChange), v);
        assert_eq!(sized(&v, SizeMode::Shrink), [30, 30, 30]);
        assert_eq!(sized(&v, SizeMode::Grow), [75, 75, 75]);
        assert_eq!(sized(&v, SizeMode::Exactly(40)), [40, 40, 40]);
        assert_eq!(sized(&v, SizeMode::Exactly(0)), [1, 1, 1]);
        assert!(sized(&[], SizeMode::Grow).is_empty());
    }

    #[test]
    fn scaling_moves_the_edges_so_neighbours_still_touch() {
        let a = Rect::bounds(10, 20, 75, 25);
        assert_eq!(scaled(a, 200), Rect::bounds(20, 40, 150, 50));
        assert_eq!(scaled(a, 50), Rect::bounds(5, 10, 38, 13));
        // b starts where a ends: after scaling too.
        let b = Rect::bounds(85, 20, 33, 25);
        assert_eq!(scaled(a, 150).right, scaled(b, 150).left);
        assert_eq!(scaled(Rect::bounds(0, 0, 1, 1), 25).width(), 1);
        assert_eq!((scaled_font_size(9, 150), scaled_font_size(2, 25)), (14, 1));
    }
}
