//! `Badge`: a count ("3", "99+") or a dot, in a small pill, usually on the
//! corner of another control (a button, an avatar, a tab).
//!
//! Set `Attached` to the control and the badge sits on its `Corner`,
//! overlapping it, and follows it when it moves or changes size (the badge
//! becomes its sibling, in front).  A count of 0 shows nothing unless
//! `ShowZero`.

use crate::app::App;
use crate::component::{ClassRegistry, Component, ComponentId, Operation};
use crate::controls::*;
use crate::graphics::{Canvas, FillRule, TextMetrics, round_rect_path};
use crate::types::*;

crate::ccl_enum! {
    /// `BadgeCorner`: the corner of `Attached` the badge sits on.
    #[derive(Default)]
    pub enum BadgeCorner {
        #[default]
        TopRight => "bcTopRight",
        TopLeft => "bcTopLeft",
        BottomRight => "bcBottomRight",
        BottomLeft => "bcBottomLeft",
    }
}

/// The height of a count badge, and the size of a dot.
pub const BADGE_HEIGHT: i32 = 18;
pub const DOT_SIZE: i32 = 10;

/// `Badge`: not focusable; the text shown is `Text`, else `Count` (capped
/// at `MaxCount`: "99+"), or a dot with `Dot`.
#[derive(Debug)]
pub struct Badge {
    pub ctl: ControlBase,
    count: i32,
    pub(crate) max_count: i32,
    pub(crate) show_zero: bool,
    pub(crate) dot: bool,
    pub(crate) text: String,
    pub(crate) badge_color: Color,
    attached: Option<ComponentId>,
    pub(crate) corner: BadgeCorner,
    pub(crate) offset_x: i32,
    pub(crate) offset_y: i32,
    /// The target's bounds and parent when the badge was last placed.
    placed: Option<(Rect, Option<ComponentId>, Size)>,
}

impl Default for Badge {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(BADGE_HEIGHT, BADGE_HEIGHT);
        ctl.tab_stop = false;
        ctl.auto_size = true;
        Badge {
            ctl,
            count: 0,
            max_count: 99,
            show_zero: false,
            dot: false,
            text: String::new(),
            badge_color: Color::DEFAULT,
            attached: None,
            corner: BadgeCorner::TopRight,
            offset_x: 0,
            offset_y: 0,
            placed: None,
        }
    }
}

/// The attention red: Windows' critical color, lighter on a dark palette.
fn attention() -> Color {
    crate::styles::pick(Color::Rgb(196, 43, 28), Color::Rgb(232, 72, 72))
}

impl Badge {
    crate::property! {
        /// `MaxCount`: above it the badge shows "MaxCount+".
        max_count, set_max_count: i32 => Dirty::PAINT | Dirty::CONTENT;
        /// `ShowZero`: a count of 0 shows "0" instead of nothing.
        show_zero, set_show_zero: bool => Dirty::PAINT | Dirty::CONTENT;
        /// `Dot`: a dot, no text.
        dot, set_dot: bool => Dirty::PAINT | Dirty::CONTENT;
        /// `Text`: shown instead of the count ("New").
        text, set_text: String => Dirty::PAINT | Dirty::CONTENT;
        /// `Color`: the pill (`clDefault`: the attention red).
        badge_color, set_badge_color: Color => Dirty::PAINT;
        /// `Corner`: the corner of `Attached`.
        corner, set_corner: BadgeCorner => Dirty::PAINT;
        /// `OffsetX`: moves the badge right of its corner position.
        offset_x, set_offset_x: i32 => Dirty::PAINT;
        /// `OffsetY`: moves it down.
        offset_y, set_offset_y: i32 => Dirty::PAINT;
    }
    /// `Count`.
    pub fn count(&self) -> i32 {
        self.count
    }
    pub fn set_count(&mut self, n: i32) {
        if n != self.count {
            self.count = n;
            self.placed = None;
            self.ctl.mark_dirty(Dirty::PAINT | Dirty::CONTENT);
        }
    }
    /// `Attached`: the control whose corner the badge sits on.
    pub fn attached(&self) -> Option<ComponentId> {
        self.attached
    }
    pub fn set_attached(&mut self, c: Option<ComponentId>) {
        if c != self.attached {
            self.attached = c;
            self.placed = None;
            self.ctl.invalidate();
        }
    }
    /// What the badge says: `None` when it shows nothing, `Some("")` for a
    /// dot.
    pub fn display_text(&self) -> Option<String> {
        if self.dot {
            return Some(String::new());
        }
        if !self.text.is_empty() {
            return Some(self.text.clone());
        }
        if self.count == 0 && !self.show_zero {
            return None;
        }
        Some(if self.max_count > 0 && self.count > self.max_count {
            format!("{}+", self.max_count)
        } else {
            self.count.to_string()
        })
    }
    /// The badge's font: the control's, bold, 7 points unless set.
    fn badge_font(font: &Font) -> Font {
        let mut f = font.clone().with_style(FontStyle::Bold);
        if f.size == 0 {
            f.size = 7;
        }
        f
    }
    /// The size the badge wants (0 x 0 when it shows nothing).
    pub fn badge_size(&self, m: &dyn TextMetrics, font: &Font) -> Size {
        match self.display_text() {
            None => Size::new(0, 0),
            Some(t) if t.is_empty() => Size::new(DOT_SIZE, DOT_SIZE),
            Some(t) => {
                let f = Self::badge_font(font);
                let h = BADGE_HEIGHT.max(m.text_height(&f) + 2);
                Size::new((m.text_width(&t, &f) + 10).max(h), h)
            }
        }
    }
    /// Where the badge goes for a target with bounds `t` (in their common
    /// parent).
    pub fn place_for(&self, t: Rect, size: Size) -> Rect {
        let (w, h) = (size.cx, size.cy);
        // The badge's center a quarter of its height inside the corner.
        let inset = (h / 4).max(2);
        let (cx, cy) = match self.corner {
            BadgeCorner::TopRight => (t.right - inset, t.top + inset),
            BadgeCorner::TopLeft => (t.left + inset, t.top + inset),
            BadgeCorner::BottomRight => (t.right - inset, t.bottom - inset),
            BadgeCorner::BottomLeft => (t.left + inset, t.bottom - inset),
        };
        Rect::bounds(cx - w / 2 + self.offset_x, cy - h / 2 + self.offset_y, w, h)
    }
    /// Places the badge on its target now (the idle cycle does it too).
    pub fn reposition(&mut self, app: &mut App) {
        let Some(t) = self.attached else { return };
        let Some((tb, tparent)) = app.control(t).map(|c| (c.ctl().bounds(), c.ctl().parent()))
        else {
            self.attached = None;
            return;
        };
        let font = app.effective_font(self.ctl.base.id());
        let size = self.badge_size(app.metrics(), &font);
        if self.placed == Some((tb, tparent, size)) && self.ctl.parent() == tparent {
            return;
        }
        let me = self.ctl.base.id();
        let reparent = self.ctl.parent() != tparent;
        let r = self.place_for(tb, size);
        self.ctl.set_bounds(r.left, r.top, r.width(), r.height());
        let first = self.placed.is_none() || reparent;
        self.placed = Some((tb, tparent, size));
        if first {
            // Into the target's parent, in front of it.
            if app.control(me).is_some() {
                if reparent {
                    app.set_parent(me, tparent);
                }
                app.bring_to_front(me);
            } else {
                app.defer_until_back(me, move |app| {
                    if reparent {
                        app.set_parent(me, tparent);
                    }
                    app.bring_to_front(me);
                });
            }
        }
    }
}

crate::impl_component!(Badge, class = "Badge", control = ctl);

impl Component for Badge {
    fn wants_idle(&self) -> bool {
        self.attached.is_some() && !self.ctl.base.is_loading()
    }
    fn idle(&mut self, app: &mut App) {
        self.reposition(app);
    }
    fn notification(&mut self, _app: &mut App, component: ComponentId, op: Operation) {
        if op == Operation::Remove && self.attached == Some(component) {
            self.attached = None;
        }
    }
}

impl Control for Badge {
    fn accepts_children(&self) -> bool {
        false
    }
    fn can_focus(&self) -> bool {
        false
    }
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        if self.attached.is_some() {
            // Sized with its place.
            return None;
        }
        let s = self.badge_size(m, self.ctl.font());
        Some(if s.cx == 0 {
            Size::new(BADGE_HEIGHT, BADGE_HEIGHT)
        } else {
            s
        })
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        let designing = self.ctl.base.is_designing();
        let text = match self.display_text() {
            Some(t) => t,
            None if designing => "0".into(),
            None => return,
        };
        let hc = crate::visuals::hc();
        let fill = if hc {
            if info.enabled {
                Color::HIGHLIGHT
            } else {
                Color::GRAY_TEXT
            }
        } else if !info.enabled {
            Color::GRAY_TEXT
        } else if self.badge_color == Color::DEFAULT {
            attention()
        } else {
            self.badge_color
        };
        let fg = if hc {
            Color::HIGHLIGHT_TEXT
        } else {
            // White on dark fills, black on light ones.
            let (rr, gg, bb) = crate::graphics::color_to_rgb(fill);
            if 0.299 * f64::from(rr) + 0.587 * f64::from(gg) + 0.114 * f64::from(bb) > 165.0 {
                Color::Rgb(26, 26, 26)
            } else {
                Color::WHITE
            }
        };
        let font = Self::badge_font(&info.font);
        if c.character_cell().is_some() {
            let s = if text.is_empty() {
                "*".to_string()
            } else {
                format!("({text})")
            };
            c.text_out(
                Point::new(0, 0),
                &s,
                &info.font,
                if hc { Color::HIGHLIGHT } else { fill },
            );
            return;
        }
        let pill = if text.is_empty() {
            let d = DOT_SIZE.min(r.width()).min(r.height());
            Rect::bounds((r.width() - d) / 2, (r.height() - d) / 2, d, d)
        } else {
            r
        };
        let old = c.set_antialias(true);
        let (l, t, rr, b) = (
            f64::from(pill.left),
            f64::from(pill.top),
            f64::from(pill.right),
            f64::from(pill.bottom),
        );
        let rad = f64::from(pill.height()) / 2.0;
        // A ring in the background color keeps the badge apart from the
        // control under it.
        if self.attached.is_some() && !hc {
            c.fill_path(
                &[round_rect_path(l, t, rr, b, rad, rad)],
                info.color,
                FillRule::NonZero,
            );
            c.fill_path(
                &[round_rect_path(
                    l + 1.5,
                    t + 1.5,
                    rr - 1.5,
                    b - 1.5,
                    rad - 1.5,
                    rad - 1.5,
                )],
                fill,
                FillRule::NonZero,
            );
        } else {
            c.fill_path(
                &[round_rect_path(l, t, rr, b, rad, rad)],
                fill,
                FillRule::NonZero,
            );
        }
        c.set_antialias(old);
        if !text.is_empty() {
            c.text_rect(
                pill,
                &text,
                &font,
                fg,
                Alignment::Center,
                TextLayout::Center,
            );
        }
    }
}

crate::published! {
    impl Badge {
        @base ctl;
        Caption: Str { get(s) s.ctl.caption().to_string(); set(s, v) s.ctl.set_caption(v); }
        Count: Int { get(s) s.count; set(s, v) s.set_count(v); }
        MaxCount: Int (max_count, set_max_count);
        ShowZero: Bool (show_zero, set_show_zero);
        Dot: Bool (dot, set_dot);
        Text: Str (text, set_text);
        Color: Color (badge_color, set_badge_color);
        Attached: Ref (attached, set_attached);
        Corner: Ident (corner, set_corner);
        OffsetX: Int (offset_x, set_offset_x);
        OffsetY: Int (offset_y, set_offset_y);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<Badge>();
}

/// What a screen reader hears: "3 notifications" (the caption is the
/// noun), "New", nothing for an empty badge.
pub fn accessible_text(b: &Badge) -> String {
    let noun = if b.ctl.caption().is_empty() {
        "notifications"
    } else {
        b.ctl.caption()
    };
    match b.display_text() {
        None => String::new(),
        Some(t) if t.is_empty() => {
            if b.ctl.caption().is_empty() {
                "New".into()
            } else {
                b.ctl.caption().to_string()
            }
        }
        Some(t) if b.text.is_empty() => format!("{t} {noun}"),
        Some(t) => t,
    }
}

#[cfg(feature = "accessibility")]
pub(crate) fn register_accessibility() {
    use crate::access::set_class_accessible_info;
    set_class_accessible_info::<Badge>(|b, _app, info| {
        info.name = accessible_text(b);
        info.states.invisible = b.display_text().is_none();
        info.states.focusable = false;
    });
}
