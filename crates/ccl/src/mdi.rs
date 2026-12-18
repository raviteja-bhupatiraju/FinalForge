//! MDI applications (`FormStyle = fsMDIForm` / `fsMDIChild`).
//!
//! The MDI form's client area (what its aligned tool bars and status bar
//! leave) is an [`MdiClient`]; each child form shows there inside an
//! [`MdiFrame`], CCL's own window frame: a caption with the child's
//! caption, minimize / maximize / close buttons, borders to resize it by.
//! Both are ordinary custom-painted controls, so MDI looks and behaves the
//! same on every widgetset, the headless one included.
//!
//! As in Delphi: the MDI form stays `Screen.ActiveForm` while its children
//! take turns being active (`ActiveMDIChild`); `Cascade`, `Tile` and
//! `ArrangeIcons` lay them out; the `WindowMenu` item lists them; Ctrl+F4
//! closes the active child and Ctrl+Tab moves to the next one.  A child's
//! default close action is `caFree` (Delphi minimizes, which surprises
//! everyone).

use crate::app::App;
use crate::component::{Component, ComponentId};
use crate::controls::{Control, ControlBase, Dirty, PaintInfo};
use crate::graphics::{Canvas, PenStyle};
use crate::messages::{MouseArgs, MouseMoveArgs};
use crate::types::*;

/// Border width of a child frame.
const BORDER: i32 = 4;
/// Caption height of a child frame.
const CAPTION: i32 = 22;
/// Width of a minimized child (its caption only).
const ICON_WIDTH: i32 = 160;
/// How far each cascaded child is moved from the one before.
const CASCADE_STEP: i32 = 24;

/// The area of an MDI form that holds its child forms.
#[derive(Debug)]
pub struct MdiClient {
    pub ctl: ControlBase,
    /// The active child form.
    pub(crate) active: Option<ComponentId>,
    /// Where the next child goes when it is first shown.
    next_cascade: i32,
}

impl Default for MdiClient {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(200, 200);
        ctl.set_align(Align::Client);
        ctl.color = Color::Rgb(171, 171, 171); // clAppWorkspace
        ctl.parent_color = false;
        MdiClient {
            ctl,
            active: None,
            next_cascade: 0,
        }
    }
}

crate::impl_component!(MdiClient, class = "MDIClient", control = ctl);
crate::published! { impl MdiClient { @base ctl; } }
impl Component for MdiClient {}
impl Control for MdiClient {
    fn accepts_children(&self) -> bool {
        true
    }
    fn resize(&mut self, app: &mut App) {
        // A maximized child fills the client area as it changes size.
        let size = (self.ctl.width(), self.ctl.height());
        for f in self.ctl.children().to_vec() {
            if let Some(frame) = app.get_mut::<MdiFrame>(f)
                && frame.state == WindowState::Maximized
            {
                frame.ctl.set_bounds(0, 0, size.0, size.1);
            }
        }
    }
}

/// Which part of a child frame is under the mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Caption,
    Minimize,
    Maximize,
    Close,
    /// A border or corner: which edges move (left, top, right, bottom).
    Edge(bool, bool, bool, bool),
}

/// The window frame of an MDI child form.
#[derive(Debug)]
pub struct MdiFrame {
    pub ctl: ControlBase,
    /// The child form inside.
    pub(crate) form: Option<ComponentId>,
    pub(crate) state: WindowState,
    /// The bounds to go back to from minimized or maximized.
    restored: Rect,
    /// The part being dragged, the mouse where it started (in the
    /// client's coordinates) and the frame's bounds then.
    drag: Option<(Part, Point, Rect)>,
    /// The caption button pressed and whether the mouse is still on it.
    pressed: Option<(Part, bool)>,
}

impl Default for MdiFrame {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(300, 200);
        ctl.color = Color::BTN_FACE;
        ctl.parent_color = false;
        MdiFrame {
            ctl,
            form: None,
            state: WindowState::Normal,
            restored: Rect::default(),
            drag: None,
            pressed: None,
        }
    }
}

crate::impl_component!(MdiFrame, class = "MDIChildFrame", control = ctl);
crate::published! { impl MdiFrame { @base ctl; } }

impl MdiFrame {
    /// The caption buttons, right to left: close, maximize, minimize.
    fn button_rect(&self, part: Part) -> Rect {
        let w = self.ctl.width();
        let size = CAPTION - 6;
        let i = match part {
            Part::Close => 0,
            Part::Maximize => 1,
            _ => 2,
        };
        let right = w - BORDER - 2 - i * (size + 2);
        Rect::new(right - size, BORDER + 3, right, BORDER + 3 + size)
    }

    /// `p` in the frame's own coordinates (from its top-left corner).
    fn part_at(&self, p: Point) -> Option<Part> {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        if p.x < 0 || p.y < 0 || p.x >= w || p.y >= h {
            return None;
        }
        for b in [Part::Close, Part::Maximize, Part::Minimize] {
            if self.button_rect(b).contains(p) {
                return Some(b);
            }
        }
        let resizable = self.state == WindowState::Normal;
        let grip = BORDER + 2;
        let (l, t, r, b) = (p.x < grip, p.y < grip, p.x >= w - grip, p.y >= h - grip);
        if resizable && (l || t || r || b) {
            return Some(Part::Edge(l, t, r, b));
        }
        (p.y < BORDER + CAPTION).then_some(Part::Caption)
    }

    fn cursor_for(part: Option<Part>) -> Cursor {
        match part {
            Some(Part::Edge(l, t, r, b)) => match (l || r, t || b) {
                (true, true) if (l && t) || (r && b) => Cursor::SizeNWSE,
                (true, true) => Cursor::SizeNESW,
                (true, false) => Cursor::SizeWE,
                _ => Cursor::SizeNS,
            },
            _ => Cursor::Default,
        }
    }

    /// The frame size around a client of `size`.
    pub fn frame_size(size: Size) -> Size {
        Size::new(size.cx + 2 * BORDER, size.cy + 2 * BORDER + CAPTION)
    }

    fn own(&self, x: i32, y: i32) -> Point {
        let o = self.client_origin();
        Point::new(x + o.x, y + o.y)
    }
}

impl Component for MdiFrame {}

impl Control for MdiFrame {
    fn accepts_children(&self) -> bool {
        true
    }
    fn client_insets(&self) -> Rect {
        Rect::new(BORDER, BORDER + CAPTION, BORDER, BORDER)
    }
    fn child_list_changed(&mut self, app: &mut App, child: ComponentId, inserted: bool) {
        // The frame goes with its form.
        if !inserted && Some(child) == self.form {
            self.form = None;
            app.release(self.ctl.base.id());
        }
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        let client = self.ctl.parent().and_then(|p| app.get::<MdiClient>(p));
        let active = client.is_some_and(|cl| cl.active.is_some() && cl.active == self.form);
        let caption = self
            .form
            .and_then(|f| app.form(f))
            .map(|f| f.form().caption().to_string())
            .unwrap_or_default();
        let r = Rect::new(0, 0, w, h);
        c.fill_rect(r, info.color);
        c.frame_3d(r, true, 1);
        let (bar, text) = if active {
            (Color::Rgb(0, 84, 153), Color::WHITE)
        } else {
            (Color::Rgb(191, 205, 219), Color::Rgb(67, 78, 84))
        };
        let cap = Rect::new(BORDER, BORDER, w - BORDER, BORDER + CAPTION - 1);
        c.fill_rect(cap, bar);
        let text_right = self.button_rect(Part::Minimize).left - 4;
        let font = info.font.clone().with_style(FontStyle::Bold);
        c.text_rect(
            Rect::new(
                cap.left + 6,
                cap.top,
                text_right.max(cap.left + 6),
                cap.bottom,
            ),
            &caption,
            &font,
            text,
            Alignment::LeftJustify,
            TextLayout::Center,
        );
        for part in [Part::Minimize, Part::Maximize, Part::Close] {
            let b = self.button_rect(part);
            let down = self.pressed == Some((part, true));
            c.fill_rect(b, Color::BTN_FACE);
            c.frame_3d(b, !down, 1);
            let ink = Color::BTN_TEXT;
            let (cx, cy) = (
                (b.left + b.right) / 2 + down as i32,
                (b.top + b.bottom) / 2 + down as i32,
            );
            match part {
                Part::Minimize => c.fill_rect(Rect::new(cx - 4, cy + 2, cx + 4, cy + 4), ink),
                Part::Maximize if self.state == WindowState::Maximized => {
                    c.frame_rect(Rect::new(cx - 4, cy - 1, cx + 3, cy + 5), ink);
                    c.line(
                        Point::new(cx - 2, cy - 4),
                        Point::new(cx + 5, cy - 4),
                        ink,
                        PenStyle::Solid,
                    );
                    c.line(
                        Point::new(cx + 5, cy - 4),
                        Point::new(cx + 5, cy + 2),
                        ink,
                        PenStyle::Solid,
                    );
                }
                Part::Maximize => {
                    c.frame_rect(Rect::new(cx - 4, cy - 4, cx + 5, cy + 4), ink);
                    c.line(
                        Point::new(cx - 4, cy - 3),
                        Point::new(cx + 5, cy - 3),
                        ink,
                        PenStyle::Solid,
                    );
                }
                _ => {
                    for d in 0..2 {
                        c.line(
                            Point::new(cx - 4 + d, cy - 4),
                            Point::new(cx + 4 + d, cy + 4),
                            ink,
                            PenStyle::Solid,
                        );
                        c.line(
                            Point::new(cx + 3 + d, cy - 4),
                            Point::new(cx - 5 + d, cy + 4),
                            ink,
                            PenStyle::Solid,
                        );
                    }
                }
            }
        }
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        let me = self.ctl.base.id();
        let p = self.own(args.x, args.y);
        let part = self.part_at(p);
        if let Some(f) = self.form {
            app.defer_until_back(me, move |app| app.activate_mdi_child(f));
        }
        if args.button != MouseButton::Left {
            return;
        }
        match part {
            Some(b @ (Part::Minimize | Part::Maximize | Part::Close)) => {
                self.pressed = Some((b, true));
                self.ctl.mark_dirty(Dirty::PAINT);
            }
            Some(part) => {
                let at = Point::new(self.ctl.left() + p.x, self.ctl.top() + p.y);
                self.drag = Some((part, at, self.ctl.bounds()));
            }
            None => {}
        }
    }
    fn mouse_move(&mut self, _app: &mut App, args: &mut MouseMoveArgs) {
        let p = self.own(args.x, args.y);
        if let Some((b, on)) = self.pressed {
            let now = self.button_rect(b).contains(p);
            if now != on {
                self.pressed = Some((b, now));
                self.ctl.mark_dirty(Dirty::PAINT);
            }
            return;
        }
        let Some((part, start, from)) = self.drag else {
            let cursor = Self::cursor_for(self.part_at(p));
            if self.ctl.cursor() != cursor {
                self.ctl.set_cursor(cursor);
            }
            return;
        };
        let at = Point::new(self.ctl.left() + p.x, self.ctl.top() + p.y);
        let (dx, dy) = (at.x - start.x, at.y - start.y);
        let min = Size::new(ICON_WIDTH, BORDER * 2 + CAPTION + 20);
        let r = match part {
            Part::Caption => from.offset(dx, dy),
            Part::Edge(l, t, r, b) => {
                let mut n = from;
                if l {
                    n.left = (from.left + dx).min(from.right - min.cx);
                }
                if t {
                    n.top = (from.top + dy).min(from.bottom - min.cy);
                }
                if r {
                    n.right = (from.right + dx).max(from.left + min.cx);
                }
                if b {
                    n.bottom = (from.bottom + dy).max(from.top + min.cy);
                }
                n
            }
            _ => return,
        };
        if r != self.ctl.bounds() {
            self.ctl.set_bounds(r.left, r.top, r.width(), r.height());
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        self.drag = None;
        let Some((b, on)) = self.pressed.take() else {
            return;
        };
        self.ctl.mark_dirty(Dirty::PAINT);
        let p = self.own(args.x, args.y);
        if !(on && self.button_rect(b).contains(p)) {
            return;
        }
        let Some(form) = self.form else { return };
        let me = self.ctl.base.id();
        app.defer_until_back(me, move |app| match b {
            Part::Close => {
                app.close_form(form);
            }
            Part::Minimize => app.set_mdi_child_state(form, WindowState::Minimized),
            _ => {
                let maximized = app
                    .get::<MdiFrame>(me)
                    .is_some_and(|f| f.state == WindowState::Maximized);
                app.set_mdi_child_state(
                    form,
                    if maximized {
                        WindowState::Normal
                    } else {
                        WindowState::Maximized
                    },
                );
            }
        });
    }
    fn dbl_click(&mut self, app: &mut App) {
        // A double click on the caption maximizes or restores.
        let Some(form) = self.form else { return };
        if self.drag.is_some() || self.pressed.is_some() {
            return;
        }
        let me = self.ctl.base.id();
        let target = if self.state == WindowState::Normal {
            WindowState::Maximized
        } else {
            WindowState::Normal
        };
        app.defer_until_back(me, move |app| app.set_mdi_child_state(form, target));
    }
}

/// How `Tile` arranges the children.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileMode {
    /// Side by side.
    Horizontal,
    /// One above the other.
    Vertical,
}

impl App {
    /// The MDI form of the application: the main form when it is one, else
    /// the first shown `fsMDIForm`.
    pub fn mdi_form(&self) -> Option<ComponentId> {
        let is_mdi = |f: ComponentId| {
            self.form(f)
                .is_some_and(|x| x.form().form_style() == FormStyle::MDIForm)
        };
        self.main_form()
            .filter(|f| is_mdi(*f))
            .or_else(|| self.top_level_forms().into_iter().find(|f| is_mdi(*f)))
    }

    /// The client area of MDI form `form` (made on first use).
    pub fn mdi_client(&mut self, form: ComponentId) -> Option<ComponentId> {
        if self
            .form(form)
            .is_none_or(|f| f.form().form_style() != FormStyle::MDIForm)
        {
            return None;
        }
        let existing = self
            .control(form)?
            .ctl()
            .children()
            .iter()
            .copied()
            .find(|c| self.get::<MdiClient>(*c).is_some());
        if existing.is_some() {
            return existing;
        }
        // Not owned by the form: the client is never streamed with it.
        let client = self.create_control::<MdiClient>(None, form);
        // Below the form's own controls.
        if let Some(fc) = self.control_mut(form) {
            let kids = &mut fc.ctl_mut().children;
            kids.retain(|k| *k != client.id());
            kids.insert(0, client.id());
        }
        self.request_align(form);
        Some(client.id())
    }

    fn client_of_child(&self, child: ComponentId) -> Option<(ComponentId, ComponentId)> {
        let frame = self
            .control(child)?
            .ctl()
            .parent()
            .filter(|p| self.get::<MdiFrame>(*p).is_some())?;
        let client = self.control(frame)?.ctl().parent()?;
        Some((frame, client))
    }

    /// The frame an MDI child form shows in.
    pub fn mdi_frame_of(&self, child: ComponentId) -> Option<ComponentId> {
        self.client_of_child(child).map(|(f, _)| f)
    }

    /// `MDIChildren`: the child forms of `form`, the active one first, then
    /// the others from the top down.
    pub fn mdi_children(&self, form: ComponentId) -> Vec<ComponentId> {
        let Some(client) = self.control(form).and_then(|f| {
            f.ctl()
                .children()
                .iter()
                .copied()
                .find(|c| self.get::<MdiClient>(*c).is_some())
        }) else {
            return Vec::new();
        };
        let frames = self
            .control(client)
            .map(|c| c.ctl().children().to_vec())
            .unwrap_or_default();
        // A hidden child (its frame hidden too) is not one of them.
        frames
            .iter()
            .rev()
            .filter(|f| self.control(**f).is_some_and(|c| c.ctl().visible()))
            .filter_map(|f| self.get::<MdiFrame>(*f).and_then(|fr| fr.form))
            .collect()
    }

    /// `ActiveMDIChild`.
    pub fn active_mdi_child(&self, form: ComponentId) -> Option<ComponentId> {
        let client = self
            .control(form)?
            .ctl()
            .children()
            .iter()
            .copied()
            .find(|c| self.get::<MdiClient>(*c).is_some())?;
        self.get::<MdiClient>(client)?
            .active
            .filter(|a| self.exists(*a))
    }

    /// Shows MDI child `child` in the MDI form: in a new frame, cascaded,
    /// the first time.  `false` when there is no MDI form to show it in.
    pub(crate) fn show_mdi_child(&mut self, child: ComponentId) -> bool {
        if let Some(frame) = self.mdi_frame_of(child) {
            if let Some(f) = self.control_mut(frame) {
                f.ctl_mut().set_visible(true);
            }
            if let Some(f) = self.control_mut(child) {
                f.ctl_mut().set_visible(true);
            }
            self.activate_mdi_child(child);
            return true;
        }
        let Some(mdi) = self.mdi_form().filter(|m| *m != child) else {
            return false;
        };
        let Some(client) = self.mdi_client(mdi) else {
            return false;
        };
        self.request_align(mdi);
        self.sync();
        let size = self
            .control(child)
            .map(|c| Size::new(c.ctl().width(), c.ctl().height()))
            .unwrap_or(Size::new(300, 200));
        let outer = MdiFrame::frame_size(size);
        let (cw, ch) = self
            .control(client)
            .map(|c| (c.ctl().width(), c.ctl().height()))
            .unwrap_or((640, 480));
        // The client taken out (running a handler that shows a child): no
        // MDI form to show it in now.
        let Some(cl) = self.get_mut::<MdiClient>(client) else {
            return false;
        };
        let step = cl.next_cascade;
        cl.next_cascade += 1;
        let mut pos = step * CASCADE_STEP;
        if pos + outer.cx > cw.max(outer.cx) || pos + outer.cy > ch.max(outer.cy) {
            cl.next_cascade = 1;
            pos = 0;
        }
        let frame = self.create_control::<MdiFrame>(None, client);
        if let Some(f) = self.get_mut::<MdiFrame>(frame) {
            f.form = Some(child);
            f.ctl.set_bounds(pos, pos, outer.cx, outer.cy);
            f.restored = f.ctl.bounds();
        }
        if let Some(c) = self.control_mut(child) {
            let b = c.ctl_mut();
            b.set_bounds(0, 0, size.cx, size.cy);
            b.set_align(Align::Client);
        }
        self.embed_form(child, frame.id());
        let state = self
            .form(child)
            .map_or(WindowState::Normal, |f| f.form().window_state());
        if state != WindowState::Normal {
            self.set_mdi_child_state(child, state);
        }
        self.activate_mdi_child(child);
        true
    }

    /// Makes `child` the active MDI child: its frame on top, its caption
    /// highlighted, the keyboard in it.
    pub fn activate_mdi_child(&mut self, child: ComponentId) {
        let Some((frame, client)) = self.client_of_child(child) else {
            return;
        };
        let old = self.get::<MdiClient>(client).and_then(|c| c.active);
        if let Some(c) = self.control_mut(client) {
            let kids = &mut c.ctl_mut().children;
            if kids.last() != Some(&frame) {
                kids.retain(|k| *k != frame);
                kids.push(frame);
                if let Some(f) = self.control_mut(frame) {
                    f.ctl_mut().mark_dirty(Dirty::ZORDER | Dirty::PAINT);
                }
            }
        }
        if old != Some(child) {
            if let Some(cl) = self.get_mut::<MdiClient>(client) {
                cl.active = Some(child);
            }
            if let Some(o) = old.and_then(|o| self.mdi_frame_of(o)) {
                self.invalidate(o);
            }
            self.invalidate(frame);
            if let Some(o) = old.filter(|o| self.exists(*o)) {
                self.dispatch(o, crate::messages::Message::Deactivate);
            }
            self.dispatch(child, crate::messages::Message::Activate);
            let target = self
                .form(child)
                .and_then(|f| f.form().active_control())
                .filter(|c| self.exists(*c))
                .or_else(|| self.tab_order_list(child).first().copied());
            if let Some(t) = target {
                self.set_focus(t);
            }
            if let Some(mdi) = self.control(client).and_then(|c| c.ctl().parent()) {
                self.update_window_menu(mdi);
                // The child's menu merges into the MDI form's.
                let child_menu = self.form(child).and_then(|f| f.form().menu());
                if let Some(fm) = self.form(mdi).and_then(|f| f.form().menu()) {
                    self.merge_menu(fm, child_menu);
                }
            }
        }
        self.sync();
    }

    /// Minimizes, maximizes or restores an MDI child.
    pub fn set_mdi_child_state(&mut self, child: ComponentId, state: WindowState) {
        let Some((frame, client)) = self.client_of_child(child) else {
            return;
        };
        let (cw, chh) = self
            .control(client)
            .map(|c| (c.ctl().width(), c.ctl().height()))
            .unwrap_or((640, 480));
        let minimized_slot = self
            .control(client)
            .map(|c| {
                c.ctl()
                    .children()
                    .iter()
                    .filter(|f| {
                        *f != &frame
                            && self
                                .get::<MdiFrame>(**f)
                                .is_some_and(|x| x.state == WindowState::Minimized)
                    })
                    .count() as i32
            })
            .unwrap_or(0);
        let Some(f) = self.get_mut::<MdiFrame>(frame) else {
            return;
        };
        if f.state == WindowState::Normal {
            f.restored = f.ctl.bounds();
        }
        f.state = state;
        let r = match state {
            WindowState::Maximized | WindowState::FullScreen => Rect::new(0, 0, cw, chh),
            WindowState::Minimized => {
                let h = BORDER * 2 + CAPTION;
                let per_row = (cw / ICON_WIDTH).max(1);
                let (col, row) = (minimized_slot % per_row, minimized_slot / per_row);
                Rect::bounds(col * ICON_WIDTH, chh - h * (row + 1), ICON_WIDTH, h)
            }
            WindowState::Normal => f.restored,
        };
        f.ctl.set_bounds(r.left, r.top, r.width(), r.height());
        f.ctl.mark_dirty(Dirty::PAINT);
        if let Some(c) = self.form_mut(child) {
            c.form_mut().window_state = state;
            // A minimized child shows its caption only.
            c.ctl_mut().set_visible(state != WindowState::Minimized);
        }
        self.sync();
    }

    /// `Cascade`: the normal children one below and right of the other.
    pub fn cascade(&mut self, form: ComponentId) {
        let mut kids = self.mdi_children(form);
        kids.reverse();
        let Some(client) = self.mdi_client(form) else {
            return;
        };
        let (cw, ch) = self
            .control(client)
            .map(|c| (c.ctl().width(), c.ctl().height()))
            .unwrap_or((640, 480));
        let mut i = 0;
        for child in kids {
            if self
                .mdi_frame_of(child)
                .and_then(|f| self.get::<MdiFrame>(f))
                .is_some_and(|f| f.state == WindowState::Minimized)
            {
                continue;
            }
            self.set_mdi_child_state(child, WindowState::Normal);
            let Some(frame) = self.mdi_frame_of(child) else {
                continue;
            };
            let (w, h) = (
                (cw * 2 / 3).max(ICON_WIDTH),
                (ch * 2 / 3).max(BORDER * 2 + CAPTION + 20),
            );
            if let Some(f) = self.get_mut::<MdiFrame>(frame) {
                f.ctl.set_bounds(i * CASCADE_STEP, i * CASCADE_STEP, w, h);
                f.restored = f.ctl.bounds();
            }
            i += 1;
        }
        if let Some(cl) = self.get_mut::<MdiClient>(client) {
            cl.next_cascade = i;
        }
        self.sync();
    }

    /// `Tile`: the normal children side by side (or one above the other),
    /// sharing the client area.
    pub fn tile(&mut self, form: ComponentId, mode: TileMode) {
        let kids: Vec<ComponentId> = self
            .mdi_children(form)
            .into_iter()
            .filter(|c| {
                self.mdi_frame_of(*c)
                    .and_then(|f| self.get::<MdiFrame>(f))
                    .is_some_and(|f| f.state != WindowState::Minimized)
            })
            .collect();
        let Some(client) = self.mdi_client(form) else {
            return;
        };
        if kids.is_empty() {
            return;
        }
        let (cw, ch) = self
            .control(client)
            .map(|c| (c.ctl().width(), c.ctl().height()))
            .unwrap_or((640, 480));
        let n = kids.len() as i32;
        // A grid as square as the count allows.
        let cols = match mode {
            TileMode::Horizontal => (n as f64).sqrt().ceil() as i32,
            TileMode::Vertical => (n as f64 / (n as f64).sqrt().ceil()).ceil() as i32,
        }
        .max(1);
        let rows = (n + cols - 1) / cols;
        for (i, child) in kids.into_iter().rev().enumerate() {
            self.set_mdi_child_state(child, WindowState::Normal);
            let i = i as i32;
            let (col, row) = (i % cols, i / cols);
            // The last row's children share its width.
            let in_row = if row == rows - 1 {
                n - row * cols
            } else {
                cols
            };
            let (w, h) = (cw / in_row, ch / rows);
            let Some(frame) = self.mdi_frame_of(child) else {
                continue;
            };
            if let Some(f) = self.get_mut::<MdiFrame>(frame) {
                f.ctl.set_bounds(col * w, row * h, w, h);
                f.restored = f.ctl.bounds();
            }
        }
        self.sync();
    }

    /// `ArrangeIcons`: the minimized children in rows along the bottom.
    pub fn arrange_icons(&mut self, form: ComponentId) {
        let minimized: Vec<ComponentId> = self
            .mdi_children(form)
            .into_iter()
            .rev()
            .filter(|c| {
                self.mdi_frame_of(*c)
                    .and_then(|f| self.get::<MdiFrame>(f))
                    .is_some_and(|f| f.state == WindowState::Minimized)
            })
            .collect();
        let Some(client) = self.mdi_client(form) else {
            return;
        };
        let (cw, ch) = self
            .control(client)
            .map(|c| (c.ctl().width(), c.ctl().height()))
            .unwrap_or((640, 480));
        let h = BORDER * 2 + CAPTION;
        let per_row = (cw / ICON_WIDTH).max(1);
        for (i, child) in minimized.into_iter().enumerate() {
            let i = i as i32;
            let Some(frame) = self.mdi_frame_of(child) else {
                continue;
            };
            if let Some(f) = self.get_mut::<MdiFrame>(frame) {
                f.ctl.set_bounds(
                    (i % per_row) * ICON_WIDTH,
                    ch - h * (i / per_row + 1),
                    ICON_WIDTH,
                    h,
                );
            }
        }
        self.sync();
    }

    /// `Next` / `Previous`: activates the next (or previous) child.
    pub fn next_mdi_child(&mut self, form: ComponentId, forward: bool) {
        let kids = self.mdi_children(form);
        if kids.len() < 2 {
            return;
        }
        // `kids` is the active one first, then from the top down: the next
        // is the one below it, the previous the bottom one.
        let target = if forward {
            kids[1]
        } else {
            kids[kids.len() - 1]
        };
        if forward && let Some(f) = self.mdi_frame_of(kids[0]) {
            // The one left goes to the bottom, so Ctrl+Tab walks them all.
            if let Some(client) = self.control(f).and_then(|c| c.ctl().parent())
                && let Some(c) = self.control_mut(client)
            {
                let list = &mut c.ctl_mut().children;
                list.retain(|k| *k != f);
                list.insert(0, f);
            }
        }
        self.activate_mdi_child(target);
    }

    /// The `WindowMenu` item of MDI form `form` lists its children, the
    /// active one checked; choosing one activates it.
    pub(crate) fn update_window_menu(&mut self, form: ComponentId) {
        let Some(menu) = self
            .form(form)
            .and_then(|f| f.form().window_menu())
            .filter(|m| self.exists(*m))
        else {
            return;
        };
        // The items added last time go.
        let old: Vec<ComponentId> = self
            .menu_items(menu)
            .into_iter()
            .filter(|i| {
                self.get::<crate::menus::MenuItem>(*i)
                    .is_some_and(|m| m.base.tag == MDI_WINDOW_ITEM_TAG)
            })
            .collect();
        for i in old {
            self.destroy(i);
        }
        let kids = self.mdi_children(form);
        if kids.is_empty() {
            self.mark_menu_changed(menu);
            return;
        }
        let active = self.active_mdi_child(form);
        let mut listed = kids;
        listed.sort_by_key(|k| k.to_bits());
        let sep = self.create_menu_item(None, menu, "-");
        if let Some(m) = self.get_mut::<crate::menus::MenuItem>(sep) {
            m.base.tag = MDI_WINDOW_ITEM_TAG;
        }
        for (n, child) in listed.into_iter().enumerate() {
            let caption = self
                .form(child)
                .map(|f| f.form().caption().to_string())
                .unwrap_or_default();
            let item = self.create_menu_item(None, menu, &format!("&{} {}", n + 1, caption));
            if let Some(m) = self.get_mut::<crate::menus::MenuItem>(item) {
                m.base.tag = MDI_WINDOW_ITEM_TAG;
                m.set_radio_item(true);
                m.set_checked(Some(child) == active);
                m.on_click
                    .set(move |app, _, _| app.activate_mdi_child(child));
            }
        }
        self.mark_menu_changed(menu);
    }

    fn mark_menu_changed(&mut self, item: ComponentId) {
        // The menu bar of the form that shows it is rebuilt.
        let mut cur = Some(item);
        while let Some(c) = cur {
            if self.get::<crate::menus::MainMenu>(c).is_some() {
                break;
            }
            cur = self.get::<crate::menus::MenuItem>(c).and_then(|m| m.parent);
        }
        let Some(menu) = cur else { return };
        for f in self.top_level_forms() {
            if self.form(f).and_then(|x| x.form().menu()) == Some(menu)
                && let Some(form) = self.form_mut(f)
            {
                form.ctl_mut().mark_dirty(Dirty::CONTENT);
            }
        }
    }

    /// Keys an MDI form handles itself: Ctrl+F4 closes the active child,
    /// Ctrl+Tab (Ctrl+F6) and Shift+Ctrl+Tab move between them.
    pub(crate) fn mdi_key(&mut self, key: VirtualKey, shift: ShiftState) -> bool {
        let Some(form) = self.mdi_form() else {
            return false;
        };
        if !shift.contains(ShiftKey::Ctrl) || shift.contains(ShiftKey::Alt) {
            return false;
        }
        let Some(active) = self.active_mdi_child(form) else {
            return false;
        };
        match key {
            k if k == VirtualKey(VirtualKey::F1.0 + 3) => {
                self.close_form(active);
                true
            }
            k if k == VirtualKey::TAB || k == VirtualKey(VirtualKey::F1.0 + 5) => {
                self.next_mdi_child(form, !shift.contains(ShiftKey::Shift));
                true
            }
            _ => false,
        }
    }

    /// A click in an MDI child (on any of its controls) activates it.
    pub(crate) fn mdi_clicked(&mut self, target: ComponentId) {
        let Some(form) = self.nearest_form(target) else {
            return;
        };
        let Some(child) = (if self.mdi_frame_of(form).is_some() {
            Some(form)
        } else {
            self.get::<MdiFrame>(target).and_then(|f| f.form)
        }) else {
            return;
        };
        if self
            .mdi_frame_of(child)
            .and_then(|f| self.control(f))
            .and_then(|f| f.ctl().parent())
            .and_then(|c| self.get::<MdiClient>(c))
            .is_some_and(|c| c.active != Some(child))
        {
            self.activate_mdi_child(child);
        }
    }

    /// An MDI child is going away (freed or hidden): the next one becomes
    /// active.
    pub(crate) fn mdi_child_gone(
        &mut self,
        child: ComponentId,
        frame: ComponentId,
        client: ComponentId,
    ) {
        if let Some(cl) = self.get_mut::<MdiClient>(client)
            && cl.active == Some(child)
        {
            cl.active = None;
        }
        let mdi = self.control(client).and_then(|c| c.ctl().parent());
        let next = self.control(client).and_then(|c| {
            c.ctl()
                .children()
                .iter()
                .rev()
                .copied()
                .find(|f| *f != frame && self.control(*f).is_some_and(|x| x.ctl().visible()))
        });
        if let Some(n) = next
            .and_then(|f| self.get::<MdiFrame>(f))
            .and_then(|f| f.form)
        {
            self.activate_mdi_child(n);
        } else if let Some(m) = mdi {
            self.update_window_menu(m);
            if let Some(fm) = self.form(m).and_then(|f| f.form().menu()) {
                self.merge_menu(fm, None);
            }
        }
    }
}

/// The `Tag` of the menu items the Window menu lists children with.
const MDI_WINDOW_ITEM_TAG: i64 = -0x004D_4449;
