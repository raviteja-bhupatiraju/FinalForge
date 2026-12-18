//! `TScreen` and `TMouse`: monitors, fonts, the global cursor, custom
//! cursors, the mouse position and capture, key state, and screen
//! coordinates (`ClientToScreen` / `ScreenToClient`).
//!
//! The data is in [`crate::app::Screen`] (`app.screen`); what needs the
//! widgetset is a method of [`App`] here.

use crate::app::App;
use crate::component::ComponentId;
use crate::graphics::Image;
use crate::types::*;

/// `TMonitor`: one display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonitorInfo {
    /// `MonitorNum`: its place in `Screen.Monitors` (the primary is 0).
    pub index: usize,
    /// `BoundsRect`: the whole display, in logical pixels.
    pub bounds: Rect,
    /// `WorkareaRect`: the display minus task bars.
    pub work_area: Rect,
    pub primary: bool,
    /// `PixelsPerInch`.
    pub pixels_per_inch: i32,
}

impl App {
    // ---- monitors -------------------------------------------------------

    /// `Screen.Monitors`, the primary first; never empty.
    pub fn monitors(&self) -> Vec<MonitorInfo> {
        let mut m = self.ws_ref().map(|w| w.monitors()).unwrap_or_default();
        if m.is_empty() {
            m = self
                .work_areas()
                .into_iter()
                .enumerate()
                .map(|(i, r)| MonitorInfo {
                    index: i,
                    bounds: if i == 0 {
                        Rect::bounds(0, 0, self.screen.width, self.screen.height).union(&r)
                    } else {
                        r
                    },
                    work_area: r,
                    primary: i == 0,
                    pixels_per_inch: self.screen.pixels_per_inch,
                })
                .collect();
        }
        for (i, x) in m.iter_mut().enumerate() {
            x.index = i;
        }
        m
    }

    /// `Screen.MonitorCount`.
    pub fn monitor_count(&self) -> usize {
        self.monitors().len()
    }

    /// `Screen.MonitorFromPoint` (`mdNearest`): the monitor that holds
    /// screen point `p`, or the nearest.
    pub fn monitor_from_point(&self, p: Point) -> MonitorInfo {
        let all = self.monitors();
        if let Some(m) = all.iter().find(|m| m.bounds.contains(p)) {
            return *m;
        }
        let dist = |r: &Rect| {
            let dx = if p.x < r.left {
                r.left - p.x
            } else if p.x >= r.right {
                p.x - r.right + 1
            } else {
                0
            };
            let dy = if p.y < r.top {
                r.top - p.y
            } else if p.y >= r.bottom {
                p.y - r.bottom + 1
            } else {
                0
            };
            dx as i64 * dx as i64 + dy as i64 * dy as i64
        };
        *all.iter()
            .min_by_key(|m| dist(&m.bounds))
            .expect("monitors is never empty")
    }

    /// `Screen.MonitorFromRect`: the monitor most of `r` is on.
    pub fn monitor_from_rect(&self, r: Rect) -> MonitorInfo {
        let all = self.monitors();
        let area = |m: &MonitorInfo| {
            let i = m.bounds.intersect(&r);
            i.width().max(0) as i64 * i.height().max(0) as i64
        };
        match all.iter().max_by_key(|m| area(m)) {
            Some(m) if area(m) > 0 => *m,
            _ => {
                self.monitor_from_point(Point::new(r.left + r.width() / 2, r.top + r.height() / 2))
            }
        }
    }

    /// `Screen.MonitorFromWindow` / `Form.Monitor`: the monitor form
    /// `form` is (mostly) on.
    pub fn monitor_from_window(&self, form: ComponentId) -> MonitorInfo {
        let top = self.parent_form(form).unwrap_or(form);
        let r = self
            .control(top)
            .map(|c| c.ctl().bounds())
            .unwrap_or_default();
        self.monitor_from_rect(r)
    }

    /// `Screen.DesktopRect`: all monitors together.
    pub fn desktop_rect(&self) -> Rect {
        self.monitors()
            .iter()
            .map(|m| m.bounds)
            .reduce(|a, b| a.union(&b))
            .unwrap_or_default()
    }

    /// `Screen.WorkAreaRect`: the primary monitor's work area.
    pub fn work_area_rect(&self) -> Rect {
        self.monitors()[0].work_area
    }

    /// `MakeFullyVisible`: moves form `form` into the work area of
    /// `monitor` (`None`: the one it is mostly on).
    pub fn make_fully_visible(&mut self, form: ComponentId, monitor: Option<MonitorInfo>) {
        let m = monitor.unwrap_or_else(|| self.monitor_from_window(form));
        let Some(c) = self.control_mut(form) else {
            return;
        };
        let b = c.ctl().bounds();
        let wa = m.work_area;
        let w = b.width().min(wa.width());
        let h = b.height().min(wa.height());
        let left = b.left.clamp(wa.left, (wa.right - w).max(wa.left));
        let top = b.top.clamp(wa.top, (wa.bottom - h).max(wa.top));
        c.ctl_mut().set_bounds(left, top, w, h);
        self.sync();
    }

    /// `ScreenSnap`: a top-level form moved to `bounds` snaps to the edges
    /// of its monitor's work area within `SnapBuffer`.
    pub(crate) fn snap_to_screen(&self, form: ComponentId, bounds: Rect) -> Rect {
        let Some(f) = self.form(form).filter(|f| f.form().screen_snap()) else {
            return bounds;
        };
        let buf = f.form().snap_buffer().max(0);
        let wa = self.monitor_from_rect(bounds).work_area;
        let mut r = bounds;
        let (w, h) = (r.width(), r.height());
        if (r.left - wa.left).abs() <= buf {
            r.left = wa.left;
        } else if (wa.right - r.right).abs() <= buf {
            r.left = wa.right - w;
        }
        if (r.top - wa.top).abs() <= buf {
            r.top = wa.top;
        } else if (wa.bottom - r.bottom).abs() <= buf {
            r.top = wa.bottom - h;
        }
        Rect::bounds(r.left, r.top, w, h)
    }

    // ---- fonts ----------------------------------------------------------

    /// `Screen.Fonts`: the installed font families, sorted (the generic
    /// families when the widgetset cannot list them).
    pub fn screen_fonts(&self) -> Vec<String> {
        let mut f = self.ws_ref().map(|w| w.font_names()).unwrap_or_default();
        if f.is_empty() {
            f = ["Monospace", "Sans", "Serif"]
                .iter()
                .map(|s| s.to_string())
                .collect();
        }
        f.sort_by_key(|a| a.to_lowercase());
        f.dedup();
        f
    }

    // ---- cursors --------------------------------------------------------

    /// `Screen.Cursor`: the cursor over every window (`crDefault`: each
    /// control's own).
    pub fn screen_cursor(&self) -> Cursor {
        self.screen.cursor.unwrap_or(Cursor::Default)
    }

    /// Sets `Screen.Cursor`; `Cursor::Default` gives the controls theirs
    /// back.
    pub fn set_screen_cursor(&mut self, c: Cursor) {
        self.screen.cursor = (c != Cursor::Default).then_some(c);
        self.update_screen_cursor();
    }

    /// `BeginWaitCursor`: the hourglass until the matching
    /// `end_wait_cursor` (they nest).
    pub fn begin_wait_cursor(&mut self) {
        self.screen.wait_cursor += 1;
        self.update_screen_cursor();
    }

    /// `EndWaitCursor`.
    pub fn end_wait_cursor(&mut self) {
        self.screen.wait_cursor = self.screen.wait_cursor.saturating_sub(1);
        self.update_screen_cursor();
    }

    /// The cursor shown over everything now (wait cursor, `Screen.Cursor`,
    /// a drag's), or `None`: the controls' own.
    pub fn effective_screen_cursor(&self) -> Option<Cursor> {
        if self.screen.wait_cursor > 0 {
            return Some(Cursor::HourGlass);
        }
        self.screen.cursor.or(self.screen.drag_cursor)
    }

    /// The cursor of the drag under way.
    pub(crate) fn set_drag_cursor(&mut self, c: Option<Cursor>) {
        if self.screen.drag_cursor != c {
            self.screen.drag_cursor = c;
            self.update_screen_cursor();
        }
    }

    fn update_screen_cursor(&mut self) {
        let want = self.effective_screen_cursor();
        if want != self.screen.shown_cursor {
            self.screen.shown_cursor = want;
            self.with_ws(|app, ws| ws.set_screen_cursor(app, want));
        }
    }

    /// `Screen.Cursors[c] := ...`: the picture of cursor `c` (one of
    /// `Custom1`..`Custom4`, or a shape to replace), its hot spot at
    /// `hot_spot`; `None` restores the system's.
    pub fn set_cursor_image(&mut self, c: Cursor, image: Option<Image>, hot_spot: Point) {
        self.screen.cursor_images.retain(|(k, _, _)| *k != c);
        if let Some(img) = &image {
            self.screen.cursor_images.push((c, img.clone(), hot_spot));
        }
        self.with_ws(|_, ws| ws.set_cursor_image(c, image.as_ref(), hot_spot));
    }

    /// The picture set for cursor `c`, if any.
    pub fn cursor_image(&self, c: Cursor) -> Option<(&Image, Point)> {
        self.screen
            .cursor_images
            .iter()
            .find(|(k, _, _)| *k == c)
            .map(|(_, i, p)| (i, *p))
    }

    // ---- the mouse ------------------------------------------------------

    /// `Mouse.CursorPos`: the pointer in screen coordinates (where the
    /// application last saw it when the widgetset cannot tell).
    pub fn cursor_pos(&self) -> Point {
        if let Some(p) = self.ws_ref().and_then(|w| w.cursor_pos()) {
            return p;
        }
        match self.screen.mouse {
            Some((form, p)) => self.client_to_screen(form, p),
            None => Point::default(),
        }
    }

    /// Moves the mouse pointer (`Mouse.CursorPos :=`).
    pub fn set_cursor_pos(&mut self, p: Point) -> bool {
        self.with_ws(|_, ws| ws.set_cursor_pos(p))
    }

    /// `Mouse.Capture`: the control getting every mouse event.
    pub fn capture(&self) -> Option<ComponentId> {
        self.screen.capture
    }

    /// `MouseCapture := True` / `ReleaseCapture`.
    pub fn set_capture(&mut self, id: Option<ComponentId>) {
        self.screen.capture = id;
    }

    /// Whether `key` is held down (`GetKeyState(key) < 0`); `false` where
    /// the widgetset cannot tell.
    pub fn key_pressed(&self, key: VirtualKey) -> bool {
        self.ws_ref()
            .and_then(|w| w.key_pressed(key))
            .unwrap_or(false)
    }

    // ---- screen coordinates ---------------------------------------------

    /// `ClientToScreen`: point `p` in `id`'s client coordinates on the
    /// screen.
    pub fn client_to_screen(&self, id: ComponentId, p: Point) -> Point {
        let top = self.top_form_of(id);
        let in_form = self.client_to_form(id, p);
        let origin = self.form_screen_origin(top);
        Point::new(in_form.x + origin.x, in_form.y + origin.y)
    }

    /// `ScreenToClient`: screen point `p` in `id`'s client coordinates.
    pub fn screen_to_client(&self, id: ComponentId, p: Point) -> Point {
        let top = self.top_form_of(id);
        let origin = self.form_screen_origin(top);
        let in_form = Point::new(p.x - origin.x, p.y - origin.y);
        self.form_to_client(id, in_form)
    }

    /// The top of `id`'s parent chain.
    fn top_form_of(&self, id: ComponentId) -> ComponentId {
        let mut cur = id;
        for _ in 0..crate::app::MAX_PARENT_DEPTH {
            match self.control(cur).and_then(|c| c.ctl().parent()) {
                Some(p) => cur = p,
                None => break,
            }
        }
        cur
    }

    /// Where the client area of top-level `form` starts on the screen, as the window system says
    /// (below the title bar and the menu bar); `None` where the widgetset cannot tell.  It does not
    /// need the form itself, so a command that has taken it out of the application can ask.
    pub fn native_client_origin(&self, form: ComponentId) -> Option<Point> {
        self.ws_ref().and_then(|ws| ws.client_origin(self, form))
    }

    /// Where the client area of top-level `form` starts on the screen.
    fn form_screen_origin(&self, form: ComponentId) -> Point {
        if let Some(p) = self.ws_ref().and_then(|ws| ws.client_origin(self, form)) {
            return p;
        }
        self.control(form)
            .map(|c| c.ctl().bounds().top_left())
            .unwrap_or_default()
    }
}
