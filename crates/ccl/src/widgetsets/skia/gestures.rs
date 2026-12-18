//! Touch gestures and the effects that give them feel: a drag scrolls with the finger, a release
//! flings (Android's `OverScroller` curve), the ends stretch, thin indicators show where the view
//! is, every press on a button-like control ripples, and a long press answers with a pulse.
//! The decisions are in [`super::touch`]; this module is the glue to controls and to the frame.

use super::touch::*;
use super::*;
use crate::stdctrls::ListBox;

/// One wheel notch is 120; a step of a line is a third of it (see the wheel handlers of the lists).
pub(super) const STEP_DELTA: i32 = 40;

/// The finger on the screen.
pub(super) struct Touch {
    pub start: Point,
    pub last: Point,
    pub startf: (f32, f32),
    pub lastf: (f32, f32),
    pub form: ComponentId,
    pub win: usize,
    pub started: u64,
    /// Past the slop: a scroll, not a tap.
    pub scrolling: bool,
    /// The press was not sent yet (the target scrolls).
    pub held_back: bool,
    pub target: Option<ComponentId>,
    pub step: f32,
    pub quant: Quantizer,
    pub tracker: VelocityTracker,
    pub long_press_sent: bool,
    /// The touch stopped a fling: it is not a tap.
    pub caught: bool,
    pub ripple: Option<u64>,
    /// A second finger touched: the gesture is ignored from there.
    pub multi: bool,
    /// The long press selected a word in an edit (no context menu on release).
    pub text_long: bool,
    /// The finger dragged a control that moves with it (a slider's thumb, a switch): the press went to it at the start of
    /// the drag, and the gesture is the control's, not the page's.
    pub drag_ctl: bool,
}

pub(super) struct RippleFx {
    id: u64,
    w: usize,
    rect: Rect,
    corner: f32,
    ripple: Ripple,
    white: bool,
    boost: f32,
}

pub(super) struct FlingFx {
    w: usize,
    form: ComponentId,
    target: ComponentId,
    fling: Fling,
    start: u64,
    last_off: f32,
    quant: Quantizer,
    step: f32,
}

pub(super) struct OverFx {
    w: usize,
    rect: Rect,
    ov: Overscroll,
}

pub(super) struct IndFx {
    w: usize,
    target: ComponentId,
    rect: Rect,
    last: u64,
}

/// Did the last wheel steps move the content? (A hash of the control's pixels before and after.)
pub(super) struct Watch {
    w: usize,
    /// The scroll container it watches (every page of an app can have a scroll box of the same size in the same
    /// place: what one reached the end of says nothing about another).
    target: ComponentId,
    rect: Rect,
    last: Option<u64>,
    sent: bool,
    /// The direction (+1 / -1 of the finger) the content cannot go any further.
    blocked: Option<f32>,
    dir: f32,
}

pub(super) struct Fx {
    pub ripples: Vec<RippleFx>,
    pub fling: Option<FlingFx>,
    pub over: Option<OverFx>,
    pub ind: Option<IndFx>,
    pub watch: Option<Watch>,
    /// The time of the host event being handled (ms), when the host says.
    pub event_time: Option<u64>,
    pub manual: Option<u64>,
    pub epoch: Instant,
    pub next_id: u64,
    pub last_tick: u64,
}

impl Default for Fx {
    fn default() -> Self {
        Fx {
            ripples: Vec::new(),
            fling: None,
            over: None,
            ind: None,
            watch: None,
            event_time: None,
            manual: None,
            epoch: Instant::now(),
            next_id: 1,
            last_tick: 0,
        }
    }
}

const PRESSABLE: &[&str] = &[
    "Button",
    "BitBtn",
    "SpeedButton",
    "CheckBox",
    "RadioButton",
    "Switch",
    "Chip",
    "ListTile",
    "Fab",
    "Segmented",
    "ToggleBox",
    "MdCheck",
    "MdRadio",
    "LinkLabel",
    "ColorButton",
    "EditButton",
];

impl SkiaWidgetset {
    /// Milliseconds on the widgetset's clock (a test can set it).
    pub fn now_ms(&self) -> u64 {
        self.fx
            .manual
            .unwrap_or_else(|| self.fx.epoch.elapsed().as_millis() as u64)
    }

    /// Sets (or, with `None`, releases) a manual clock: headless tests drive time with it.
    pub fn set_manual_clock(&mut self, ms: Option<u64>) {
        self.fx.manual = ms;
    }

    /// The time of the event being handled.
    fn event_ms(&self) -> u64 {
        self.fx.event_time.unwrap_or_else(|| self.now_ms())
    }

    /// Whether anything moves that needs frames.
    pub fn animating(&self) -> bool {
        let fx = &self.fx;
        !fx.ripples.is_empty()
            || fx.fling.is_some()
            || fx.over.as_ref().is_some_and(|o| o.ov.active())
            || fx.ind.is_some()
            || self
                .pointer
                .touch
                .as_ref()
                .is_some_and(|t| !t.scrolling && t.started + LONG_PRESS_MS > self.now_ms())
    }

    fn fx_in_win(&self, w: usize) -> bool {
        let fx = &self.fx;
        fx.ripples.iter().any(|r| r.w == w)
            || fx.over.as_ref().is_some_and(|o| o.w == w && o.ov.active())
            || fx.ind.as_ref().is_some_and(|i| i.w == w)
            || self.sel.as_ref().is_some_and(|s| s.w == w)
    }

    /// The bounds of control `id` in the client space of its form.
    pub(super) fn control_rect(app: &App, id: ComponentId) -> Option<Rect> {
        let b = app.control(id)?.ctl().bounds();
        let (mut x, mut y) = (b.left, b.top);
        let mut cur = app.control(id)?.ctl().parent();
        while let Some(p) = cur {
            let c = app.control(p)?;
            if c.ctl().parent().is_none() {
                break;
            }
            let pb = c.ctl().bounds();
            let o = c.client_origin();
            x += pb.left + o.x;
            y += pb.top + o.y;
            cur = c.ctl().parent();
        }
        Some(Rect::bounds(x, y, b.width(), b.height()))
    }

    /// Dp of finger movement per wheel step for the kind of control.
    fn step_of(app: &App, id: ComponentId) -> f32 {
        let class = app.control(id).map_or("", |c| c.class_name());
        match class {
            "ScrollBox"
            | "ScrollingWinControl"
            | "FlowPanel"
            | "PageScroller"
            | "MarkdownView"
            | "RichView" => 8.0,
            "ListBox" | "CheckListBox" => {
                app.get::<ListBox>(id).map_or(0, |l| l.item_height).max(24) as f32
            }
            "Memo" | "CodeEdit" | "RichEdit" | "LogView" => 3.0 * 20.0,
            _ => 24.0,
        }
    }

    /// (view, total, position) of a control that can tell, in its own units.
    fn scroll_state(app: &App, id: ComponentId) -> Option<(f32, f32, f32)> {
        let class = app.control(id)?.class_name();
        match class {
            "ScrollBox" => {
                let s = app.get::<crate::forms::ScrollBox>(id)?;
                Some((
                    s.viewport().cy as f32,
                    s.range().cy as f32,
                    s.position().y as f32,
                ))
            }
            "ListBox" | "CheckListBox" => {
                let l = app.get::<ListBox>(id)?;
                let h = app.control(id)?.ctl().height() as f32;
                let ih = Self::step_of(app, id);
                Some((h / ih, l.count() as f32, l.top_index() as f32))
            }
            "TreeView" => {
                let t = app.get::<crate::comctrls::TreeView>(id)?;
                let h = app.control(id)?.ctl().height() as f32;
                Some((
                    h / 24.0,
                    t.items().visible_rows().len() as f32,
                    t.top_index() as f32,
                ))
            }
            _ => None,
        }
    }

    fn pressable(app: &App, form: ComponentId, cp: Point) -> Option<ComponentId> {
        let (mut id, _) = app.control_at_pos(form, cp)?;
        for _ in 0..3 {
            let c = app.control(id)?;
            let n = c.class_name();
            if PRESSABLE.iter().any(|p| n.contains(p))
                && !n.contains("Panel")
                && !n.contains("Group")
            {
                return Some(id);
            }
            id = c.ctl().parent()?;
        }
        None
    }

    /// Starts a ripple on the pressable control under `cp` (form client space); its id.
    fn start_ripple(
        &mut self,
        app: &App,
        w: usize,
        form: ComponentId,
        cp: Point,
        now: u64,
    ) -> Option<u64> {
        let id = Self::pressable(app, form, cp)?;
        if !app.control(id)?.ctl().enabled() {
            return None;
        }
        let r = Self::control_rect(app, id)?;
        let org = self.client_rect(app, form)?.top_left();
        let class = app.control(id)?.class_name();
        // The ripple stays inside the visible face: a button draws its pill 4 dp in from the control's top and bottom, a
        // FAB its rounded square (16 dp corners) 6 dp in all round.
        let (inx, iny) = match class {
            "MdButton" => (0, 4),
            "MdFab" => (6, 6),
            _ => (0, 0),
        };
        let rect = Rect::bounds(
            r.left + org.x + inx,
            r.top + org.y + iny,
            (r.width() - 2 * inx).max(1),
            (r.height() - 2 * iny).max(1),
        );
        let corner = if class == "MdFab" {
            16.0
        } else if class.starts_with("Md") || class.contains("Chip") {
            (rect.height() as f32 / 2.0).min(if class.contains("Fab") { 100.0 } else { 20.0 })
        } else {
            2.0
        };
        let (px, py) = (
            ((cp.x - r.left - inx) as f32).clamp(0.0, rect.width() as f32),
            ((cp.y - r.top - iny) as f32).clamp(0.0, rect.height() as f32),
        );
        // White on a dark surface, black on a light one.
        let white = self
            .luminance_at(w, rect.left + px as i32, rect.top + py as i32)
            .is_some_and(|l| l < 0.45);
        let rid = self.fx.next_id;
        self.fx.next_id += 1;
        self.fx.ripples.push(RippleFx {
            id: rid,
            w,
            rect,
            corner,
            ripple: Ripple::new(now, px, py, rect.width() as f32, rect.height() as f32),
            white,
            boost: 1.0,
        });
        Some(rid)
    }

    fn luminance_at(&mut self, w: usize, x: i32, y: i32) -> Option<f32> {
        let s = self.wins[w].scale;
        let surface = self.wins[w].surface.as_mut()?;
        let pm = surface.peek_pixels()?;
        let (px, py) = (
            ((x as f32 + 0.5) * s) as usize,
            ((y as f32 + 0.5) * s) as usize,
        );
        if px >= pm.width() as usize || py >= pm.height() as usize {
            return None;
        }
        let b = pm.bytes()?;
        let o = py * pm.row_bytes() + px * 4;
        let (r, g, bl) = (b[o] as f32, b[o + 1] as f32, b[o + 2] as f32);
        // RGBA and BGRA both: the luminance of a gray-ish surface is the same either way.
        Some((0.299 * r + 0.587 * g + 0.114 * bl) / 255.0)
    }

    fn release_ripple(&mut self, id: Option<u64>, now: u64) {
        if let Some(id) = id {
            for r in self.fx.ripples.iter_mut().filter(|r| r.id == id) {
                r.ripple.release(now);
            }
        }
    }

    // ----- the finger -----

    pub(super) fn touch_down(&mut self, app: &App, w: usize, p: Point, raw: (f32, f32)) {
        if self.selection_down(app, w, p) {
            self.pointer.touch = None;
            return;
        }
        if self.pointer.touch.is_some() {
            // A second finger: the first keeps the gesture; two-finger gestures are ignored.
            if let Some(t) = self.pointer.touch.as_mut() {
                t.multi = true;
            }
            return;
        }
        let Some((form, cp)) = self.layer_at(app, w, p) else {
            return;
        };
        let ev = self.event_ms();
        let now = self.now_ms();
        let scale = self.wins[w].scale;
        let pf = (raw.0 / scale, raw.1 / scale);
        let caught = self.fx.fling.take().is_some();
        let target = Self::scroll_target(app, form, cp);
        let held_back = target.is_some() || caught;
        let mut t = Touch {
            start: p,
            last: p,
            startf: pf,
            lastf: pf,
            form,
            win: w,
            started: now,
            scrolling: false,
            held_back,
            target,
            step: target.map_or(24.0, |id| Self::step_of(app, id)),
            quant: Quantizer::default(),
            tracker: VelocityTracker::new(),
            long_press_sent: false,
            caught,
            ripple: None,
            multi: false,
            text_long: false,
            drag_ctl: false,
        };
        t.tracker.add(ev, pf.0, pf.1);
        if !held_back {
            t.ripple = self.start_ripple(app, w, form, cp, now);
        }
        self.pointer.touch = Some(t);
        self.pending.push(InputEvent::MouseMove {
            form,
            shift: self.shift,
            pos: cp,
        });
        if !held_back {
            self.mouse_event(app, w, form, MouseButton::Left, true, cp);
        }
    }

    pub(super) fn touch_move(&mut self, app: &App, w: usize, p: Point, raw: (f32, f32)) {
        if self.selection_dragging() {
            self.selection_move(app, p);
            return;
        }
        let ev = self.event_ms();
        let now = self.now_ms();
        let scale = self.wins[w].scale;
        let pf = (raw.0 / scale, raw.1 / scale);
        let Some(t) = self.pointer.touch.as_mut() else {
            return;
        };
        t.tracker.add(ev, pf.0, pf.1);
        if t.multi {
            return;
        }
        let form = t.form;
        let (dx, dy) = (pf.0 - t.startf.0, pf.1 - t.startf.1);
        if !t.scrolling && t.held_back && exceeds_slop(dx, dy) {
            // A drag that is mostly sideways and began on a control that moves with the finger (a slider, a switch) is that
            // control's: its press goes down where the finger began, and the moves that follow drag it.  Anything else
            // that goes past the slop scrolls the page, wherever on it the finger began.
            let (start, win) = (t.start, t.win);
            let cp0 = self.client_pos(app, win, form, start);
            if dx.abs() > dy.abs() && Self::wants_drag(app, form, cp0) {
                let rid = {
                    let Some(t) = self.pointer.touch.as_mut() else {
                        return;
                    };
                    t.held_back = false;
                    t.drag_ctl = true;
                    t.last = p;
                    t.ripple.take()
                };
                self.release_ripple(rid, now);
                self.pending.push(InputEvent::MouseMove {
                    form,
                    shift: self.shift,
                    pos: cp0,
                });
                self.mouse_event(app, win, form, MouseButton::Left, true, cp0);
                let cp = self.client_pos(app, win, form, p);
                self.pending.push(InputEvent::MouseMove {
                    form,
                    shift: self.shift,
                    pos: cp,
                });
                return;
            }
            let Some(t) = self.pointer.touch.as_mut() else {
                return;
            };
            t.scrolling = true;
            t.lastf = pf;
            let rid = t.ripple.take();
            self.release_ripple(rid, now);
            return;
        }
        if t.scrolling {
            let d = pf.1 - t.lastf.1;
            t.lastf = pf;
            t.last = p;
            self.drag_scroll(app, d);
            return;
        }
        t.last = p;
        let release = if let Some(id) = t.ripple {
            let off = self
                .fx
                .ripples
                .iter()
                .find(|r| r.id == id)
                .is_some_and(|r| {
                    !r.rect
                        .inflate(TOUCH_SLOP as i32, TOUCH_SLOP as i32)
                        .contains(p)
                });
            off.then_some(id)
        } else {
            None
        };
        if release.is_some() {
            self.release_ripple(release, now);
            if let Some(t) = self.pointer.touch.as_mut() {
                t.ripple = None;
            }
        }
        if !self.pointer.touch.as_ref().is_some_and(|t| t.held_back) {
            let cp = self.client_pos(app, w, form, p);
            self.pending.push(InputEvent::MouseMove {
                form,
                shift: self.shift,
                pos: cp,
            });
        }
    }

    pub(super) fn touch_up(&mut self, app: &App, w: usize, p: Point, raw: (f32, f32)) {
        if self.selection_dragging() {
            self.selection_up(app, p);
            return;
        }
        let ev = self.event_ms();
        let now = self.now_ms();
        let scale = self.wins[w].scale;
        let pf = (raw.0 / scale, raw.1 / scale);
        let Some(mut t) = self.pointer.touch.take() else {
            return;
        };
        t.tracker.add(ev, pf.0, pf.1);
        let form = t.form;
        let cp = self.client_pos(app, w, form, p);
        if t.multi {
            // Lifting the first finger of a two-finger gesture: nothing is clicked.
            self.release_ripple(t.ripple, now);
            if !t.held_back {
                self.cancel_press(app, w, form);
            }
            return;
        }
        if t.scrolling {
            self.release_ripple(t.ripple, now);
            let (_, vy) = t.tracker.velocity(ev);
            self.end_scroll(app, &t, vy, now);
            return;
        }
        if t.caught {
            return;
        }
        // A tap on a field brings the keyboard back (it may have been closed with Done or Back); a tap on a
        // control that takes no text sends it away.
        if let Some((id, _)) = app.control_at_pos(form, cp) {
            if Self::wants_text(app, id) {
                if !self.text_input && app.focused() == Some(id) {
                    self.focus_text(app, id);
                }
            } else if self.text_input {
                self.hide_keyboard();
            }
        }
        let long = !t.text_long && !t.drag_ctl && now.saturating_sub(t.started) >= LONG_PRESS_MS;
        let button = if long {
            MouseButton::Right
        } else {
            MouseButton::Left
        };
        if t.held_back {
            // A tap on something that scrolls: now it is a click.
            if t.ripple.is_none() {
                let id = self.start_ripple(app, w, form, cp, now);
                self.release_ripple(id, now);
            }
            self.mouse_event(app, w, form, button, true, cp);
            self.mouse_event(app, w, form, button, false, cp);
        } else if long {
            // Long press: the context menu instead of the click.
            self.cancel_press(app, w, form);
            self.pending.push(InputEvent::MouseMove {
                form,
                shift: self.shift,
                pos: cp,
            });
            self.mouse_event(app, w, form, MouseButton::Right, true, cp);
            self.mouse_event(app, w, form, MouseButton::Right, false, cp);
        } else {
            self.mouse_event(app, w, form, MouseButton::Left, false, cp);
        }
        self.release_ripple(t.ripple, now);
        self.pending.push(InputEvent::MouseMove {
            form,
            shift: self.shift,
            pos: Point::new(-100000, -100000),
        });
    }

    /// The press that went down is dropped without a click (the pointer leaves, then lets go).
    fn cancel_press(&mut self, app: &App, w: usize, form: ComponentId) {
        let far = Point::new(-100000, -100000);
        self.pending.push(InputEvent::MouseMove {
            form,
            shift: self.shift,
            pos: far,
        });
        self.mouse_event(app, w, form, MouseButton::Left, false, far);
    }

    /// The finger moved `d` dp (down is positive) while scrolling.
    fn drag_scroll(&mut self, app: &App, d: f32) {
        let Some(t) = self.pointer.touch.as_mut() else {
            return;
        };
        let (Some(target), form, w, step) = (t.target, t.form, t.win, t.step) else {
            return;
        };
        let sign = d.signum();
        // Already stretched: the finger first takes the stretch back.
        if let Some(o) = self.fx.over.as_mut()
            && o.w == w
            && o.ov.amount != 0.0
        {
            o.ov.pull(d);
            return;
        }
        if self
            .fx
            .watch
            .as_ref()
            .is_some_and(|k| k.target == target && k.blocked == Some(sign))
        {
            self.pull_over(app, target, w, form, d);
            return;
        }
        let steps = t.quant.feed(d, step);
        if steps != 0 {
            self.send_steps(app, form, target, w, steps);
        }
    }

    fn pull_over(&mut self, app: &App, target: ComponentId, w: usize, form: ComponentId, d: f32) {
        let rect = self.window_rect(app, form, target);
        let o = self.fx.over.get_or_insert(OverFx {
            w,
            rect,
            ov: Overscroll::default(),
        });
        if o.w != w || o.rect != rect {
            *o = OverFx {
                w,
                rect,
                ov: Overscroll::default(),
            };
        }
        o.ov.pull(d);
    }

    fn window_rect(&self, app: &App, form: ComponentId, id: ComponentId) -> Rect {
        let r = Self::control_rect(app, id).unwrap_or_default();
        let org = self
            .client_rect(app, form)
            .map(|c| c.top_left())
            .unwrap_or_default();
        Rect::bounds(r.left + org.x, r.top + org.y, r.width(), r.height())
    }

    /// Sends `steps` line steps to `target` (positive: toward the start) and watches whether the view moved.
    pub(super) fn send_steps(
        &mut self,
        app: &App,
        form: ComponentId,
        target: ComponentId,
        w: usize,
        steps: i32,
    ) {
        let rect = self.window_rect(app, form, target);
        let c = Self::control_rect(app, target).unwrap_or_default();
        let local = Point::new(c.width() / 2, c.height() / 2);
        for _ in 0..steps.abs().min(60) {
            self.pending.push(InputEvent::Message(
                target,
                Message::MouseWheel(MouseWheelArgs {
                    shift: self.shift,
                    delta: STEP_DELTA * steps.signum(),
                    pos: local,
                    handled: false,
                }),
            ));
        }
        let h = self.rect_hash(w, rect);
        let dir = steps.signum() as f32;
        match self.fx.watch.as_mut() {
            Some(k) if k.w == w && k.target == target && k.rect == rect => {
                if k.last.is_none() || !k.sent {
                    k.last = h;
                }
                k.sent = true;
                k.dir = dir;
            }
            _ => {
                self.fx.watch = Some(Watch {
                    w,
                    target,
                    rect,
                    last: h,
                    sent: true,
                    blocked: None,
                    dir,
                })
            }
        }
        self.fx.ind = Some(IndFx {
            w,
            target,
            rect,
            last: self.now_ms(),
        });
    }

    /// A hash of the pixels of `rect` (logical) in the last frame of window `w`.
    fn rect_hash(&mut self, w: usize, rect: Rect) -> Option<u64> {
        let s = self.wins[w].scale;
        let surface = self.wins[w].surface.as_mut()?;
        let pm = surface.peek_pixels()?;
        let bytes = pm.bytes()?;
        let rb = pm.row_bytes();
        let (x0, x1) = (
            ((rect.left.max(0) as f32 * s) as usize).min(pm.width() as usize),
            ((rect.right.max(0) as f32 * s) as usize).min(pm.width() as usize),
        );
        let (y0, y1) = (
            ((rect.top.max(0) as f32 * s) as usize).min(pm.height() as usize),
            ((rect.bottom.max(0) as f32 * s) as usize).min(pm.height() as usize),
        );
        let iter = (y0..y1).step_by(3).flat_map(move |y| {
            (x0..x1).step_by(5).map(move |x| {
                u32::from_le_bytes([
                    bytes[y * rb + x * 4],
                    bytes[y * rb + x * 4 + 1],
                    bytes[y * rb + x * 4 + 2],
                    bytes[y * rb + x * 4 + 3],
                ])
            })
        });
        Some(content_hash(iter))
    }

    /// After a frame: did the steps sent since the last one move anything?
    pub(super) fn check_watch(&mut self) {
        let Some(k) = self.fx.watch.as_ref() else {
            return;
        };
        if !k.sent {
            return;
        }
        let (w, rect) = (k.w, k.rect);
        let h = self.rect_hash(w, rect);
        if let Some(k) = self.fx.watch.as_mut() {
            k.blocked = if h.is_some() && h == k.last {
                Some(k.dir)
            } else {
                None
            };
            k.last = h;
            k.sent = false;
        }
    }

    /// The finger left a scroll at velocity `vy`.
    fn end_scroll(&mut self, app: &App, t: &Touch, vy: f32, now: u64) {
        let Some(target) = t.target else { return };
        if self.fx.over.as_ref().is_some_and(|o| o.ov.amount != 0.0) {
            return; // it springs back
        }
        if let Some(fling) = Fling::new(vy, 160.0) {
            let _ = app;
            self.fx.fling = Some(FlingFx {
                w: t.win,
                form: t.form,
                target,
                fling,
                start: now,
                last_off: 0.0,
                quant: Quantizer::default(),
                step: t.step,
            });
            self.fx.last_tick = self.now_ms();
        }
    }

    // ----- frames -----

    /// Advances time: long press feedback, flings, the stretch, the ripples.  Called every round of the event loop.
    pub(super) fn tick(&mut self, app: &App) {
        let now = self.now_ms();
        let dt = now.saturating_sub(self.fx.last_tick).min(64) as f32 / 1000.0;
        self.fx.last_tick = now;
        // The touch: a press on a scrolling control shows after the tap timeout; a long press pulses.
        if let Some(t) = self.pointer.touch.as_mut()
            && !t.scrolling
            && !t.multi
            && !t.drag_ctl
        {
            let (form, w, held, has, started, sent) = (
                t.form,
                t.win,
                t.held_back,
                t.ripple.is_some(),
                t.started,
                t.long_press_sent,
            );
            let held_for = now.saturating_sub(started);
            let start = t.start;
            if held && !has && !t.caught && held_for >= TAP_TIMEOUT_MS {
                let cp = self.client_pos(app, w, form, start);
                let id = self.start_ripple(app, w, form, cp, now);
                if let Some(t) = self.pointer.touch.as_mut() {
                    t.ripple = id;
                }
            }
            if !sent
                && !self.pointer.touch.as_ref().is_some_and(|t| t.caught)
                && held_for >= LONG_PRESS_MS
            {
                if let Some(t) = self.pointer.touch.as_mut() {
                    t.long_press_sent = true;
                }
                self.host.haptic();
                // The press grows stronger: it is a long press now.
                for r in self
                    .fx
                    .ripples
                    .iter_mut()
                    .filter(|r| r.w == w && r.ripple.released.is_none())
                {
                    r.boost = 1.7;
                }
                self.mark_dirty_fx(w);
                // On an edit a long press selects the word under the finger and brings up the bar.
                let cp = self.client_pos(app, w, form, start);
                if !self.fx.over.is_some()
                    && app
                        .control_at_pos(form, cp)
                        .is_some_and(|(id, _)| Self::wants_text(app, id))
                {
                    if held {
                        // The field is in something that scrolls, so its press was held back: it goes down now (the
                        // finger has stayed, so this is no scroll any more).
                        self.mouse_event(app, w, form, MouseButton::Left, true, cp);
                        if let Some(t) = self.pointer.touch.as_mut() {
                            t.held_back = false;
                        }
                    }
                    self.pending.push(InputEvent::DblClick { form, pos: cp });
                    self.show_selection(app, w, form, cp);
                    if let Some(t) = self.pointer.touch.as_mut() {
                        t.text_long = true;
                    }
                }
            }
        }
        // A fling.
        if let Some(f) = self.fx.fling.as_mut() {
            let t = now.saturating_sub(f.start) as f32 / 1000.0;
            let blocked = self
                .fx
                .watch
                .as_ref()
                .is_some_and(|k| k.w == f.w && k.target == f.target && k.blocked.is_some());
            if blocked {
                let v = f.fling.velocity(t);
                let (w, form, target) = (f.w, f.form, f.target);
                self.fx.fling = None;
                let rect = self.window_rect(app, form, target);
                let mut ov = Overscroll::default();
                ov.absorb(v);
                self.fx.over = Some(OverFx { w, rect, ov });
            } else {
                let off = f.fling.offset(t);
                let steps = f.quant.feed(off - f.last_off, f.step);
                f.last_off = off;
                let (w, form, target, done) = (f.w, f.form, f.target, f.fling.finished(t));
                if steps != 0 {
                    self.send_steps(app, form, target, w, steps);
                }
                if done {
                    self.fx.fling = None;
                }
            }
        }
        // The stretch springs back unless a finger holds it.
        let held = self.pointer.touch.as_ref().is_some_and(|t| t.scrolling);
        if let Some(o) = self.fx.over.as_mut()
            && !held
            && !o.ov.step(dt)
        {
            self.fx.over = None;
        }
        // A press whose finger is gone (the window closed under it, the touch was canceled) lets go: a ripple only
        // ends once released, and an unreleased one would keep the loop drawing frames.
        let held_ripple = self.pointer.touch.as_ref().and_then(|t| t.ripple);
        for r in self
            .fx
            .ripples
            .iter_mut()
            .filter(|r| r.ripple.released.is_none() && Some(r.id) != held_ripple)
        {
            r.ripple.release(now);
        }
        self.fx.ripples.retain(|r| !r.ripple.finished(now));
        let idle =
            self.fx.fling.is_none() && !self.pointer.touch.as_ref().is_some_and(|t| t.scrolling);
        if let Some(w) = self
            .fx
            .ind
            .as_ref()
            .filter(|i| now.saturating_sub(i.last) > 1000 && idle)
            .map(|i| i.w)
        {
            self.fx.ind = None;
            self.mark_dirty_fx(w);
        }
        for w in 0..self.wins.len() {
            if self.fx_in_win(w) {
                self.mark_dirty_fx(w);
            }
        }
    }

    /// Ends the effects of window `w` where they are and shows its plain content (a modal overlay is about to
    /// freeze the window as it is: a ripple half way would stay on the screen under it).
    pub(super) fn settle_fx(&mut self, w: usize) {
        self.fx.ripples.retain(|r| r.w != w);
        if self.fx.over.as_ref().is_some_and(|o| o.w == w) {
            self.fx.over = None;
        }
        if self.fx.ind.as_ref().is_some_and(|i| i.w == w) {
            self.fx.ind = None;
        }
        if self.fx.fling.as_ref().is_some_and(|f| f.w == w) {
            self.fx.fling = None;
        }
        let Some(win) = self.wins.get_mut(w) else {
            return;
        };
        if win.fx_drawn {
            if let (Some(b), Some(s)) = (win.base.take(), win.surface.as_mut()) {
                s.canvas().draw_image(&b, (0, 0), None);
            }
            win.fx_drawn = false;
        }
        win.base = None;
    }

    pub(super) fn mark_dirty_fx(&mut self, w: usize) {
        if let Some(win) = self.wins.get_mut(w) {
            win.fx_dirty = true;
        }
    }

    /// Draws the effects over a window's content and shows the frame.  `fresh`: the surface has just been painted.
    pub(super) fn draw_fx(&mut self, app: &App, w: usize, fresh: bool) -> bool {
        let active = self.fx_in_win(w);
        if !active && !self.wins[w].fx_drawn {
            if fresh {
                self.wins[w].base = None;
            }
            return false;
        }
        let now = self.now_ms();
        let scale = self.wins[w].scale;
        // The indicator's thumb (needs the controls).
        let thumb_of = self.fx.ind.as_ref().filter(|i| i.w == w).map(|i| {
            let alpha = indicator_alpha(now.saturating_sub(i.last));
            let state = Self::scroll_state(app, i.target)
                .and_then(|(v, t, p)| thumb(i.rect.height() as f32 - 8.0, v, t, p, 24.0));
            (i.rect, alpha, state)
        });
        let over = self
            .fx
            .over
            .as_ref()
            .filter(|o| o.w == w && o.ov.active())
            .map(|o| (o.rect, o.ov.amount));
        let ripples: Vec<(Rect, f32, f32, f32, f32, f32, bool)> = self
            .fx
            .ripples
            .iter()
            .filter(|r| r.w == w)
            .map(|r| {
                (
                    r.rect,
                    r.corner,
                    r.ripple.x,
                    r.ripple.y,
                    r.ripple.radius(now),
                    r.ripple.alpha(now) * RIPPLE_ALPHA * r.boost,
                    r.white,
                )
            })
            .collect();
        let win = &mut self.wins[w];
        let Some(surface) = win.surface.as_mut() else {
            return false;
        };
        if fresh || win.base.is_none() {
            win.base = Some(surface.image_snapshot());
        }
        let canvas = surface.canvas();
        if !fresh && let Some(b) = &win.base {
            canvas.draw_image(b, (0, 0), None);
        }
        canvas.save();
        canvas.scale((scale, scale));
        let rf =
            |r: Rect| sk::Rect::new(r.left as f32, r.top as f32, r.right as f32, r.bottom as f32);
        if let (Some((rect, amount)), Some(base)) = (over, win.base.as_ref()) {
            // The content stretches from the edge it is pulled away from.
            let h = rect.height().max(1) as f32;
            let sy = 1.0 + (amount.abs() / h * 1.2).min(0.35);
            let pivot = if amount > 0.0 {
                rect.top as f32
            } else {
                rect.bottom as f32
            };
            canvas.save();
            canvas.clip_rect(rf(rect), sk::ClipOp::Intersect, false);
            canvas.translate((0.0, pivot));
            canvas.scale((1.0, sy));
            canvas.translate((0.0, -pivot));
            canvas.scale((1.0 / scale, 1.0 / scale));
            canvas.draw_image(base, (0, 0), None);
            canvas.restore();
        }
        for (rect, corner, x, y, radius, alpha, white) in ripples {
            canvas.save();
            canvas.clip_rrect(
                sk::RRect::new_rect_xy(rf(rect), corner, corner),
                sk::ClipOp::Intersect,
                true,
            );
            let mut p = sk::Paint::default();
            p.set_anti_alias(true);
            let a = (alpha.clamp(0.0, 1.0) * 255.0) as u8;
            p.set_color(if white {
                sk::Color::from_argb(a, 255, 255, 255)
            } else {
                sk::Color::from_argb(a, 0, 0, 0)
            });
            canvas.draw_circle((rect.left as f32 + x, rect.top as f32 + y), radius, &p);
            canvas.restore();
        }
        if let Some((rect, alpha, Some((start, len)))) = thumb_of
            && alpha > 0.0
        {
            let x1 = rect.right as f32 - 2.0;
            let top = rect.top as f32 + 4.0 + start;
            let mut p = sk::Paint::default();
            p.set_anti_alias(true);
            p.set_color(sk::Color::from_argb((alpha * 140.0) as u8, 90, 90, 100));
            canvas.draw_round_rect(sk::Rect::new(x1 - 3.0, top, x1, top + len), 1.5, 1.5, &p);
        }
        canvas.restore();
        win.fx_drawn = active;
        if !active {
            win.base = None;
        }
        self.draw_selection(app, w);
        self.present(w);
        true
    }
}

#[cfg(test)]
impl SkiaWidgetset {
    /// The stretch at the end of a scrolled control, dp (tests).
    pub(super) fn fx_over_amount(&self) -> f32 {
        self.fx.over.as_ref().map_or(0.0, |o| o.ov.amount)
    }

    /// Whether the finger on the screen has been recognized as a long press (tests).
    pub(super) fn selection_bar_shown(&self) -> bool {
        self.sel.is_some()
    }

    pub(super) fn long_press_felt(&self) -> bool {
        self.pointer
            .touch
            .as_ref()
            .is_some_and(|t| t.long_press_sent)
    }
}
