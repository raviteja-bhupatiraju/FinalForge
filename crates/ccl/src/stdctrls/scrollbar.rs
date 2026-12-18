//! `ScrollBar`.

use super::*;

// ---------------------------------------------------------------------------
// ScrollBar
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    pub enum ScrollBarKind {
        Horizontal => "sbHorizontal",
        Vertical => "sbVertical",
    }
}

/// `OnScroll`: what was done and the position that results (may be
/// changed by the handler).
#[derive(Clone, Debug, PartialEq)]
pub struct ScrollEventArgs {
    pub code: crate::messages::ScrollCode,
    pub position: i32,
}

/// `ScrollBar`: a stand-alone scroll bar.
#[derive(Debug)]
pub struct ScrollBar {
    pub(crate) ctl: ControlBase,
    pub(crate) kind: ScrollBarKind,
    min: i32,
    max: i32,
    position: i32,
    pub(crate) page_size: i32,
    pub(crate) small_change: i32,
    pub(crate) large_change: i32,
    drag: Option<i32>,
    pub on_change: Event<()>,
    pub on_scroll: Event<ScrollEventArgs>,
}

impl Default for ScrollBar {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(121, 17);
        ctl.tab_stop = true;
        ScrollBar {
            ctl,
            kind: ScrollBarKind::Horizontal,
            min: 0,
            max: 100,
            position: 0,
            page_size: 0,
            small_change: 1,
            large_change: 1,
            drag: None,
            on_change: Event::new(),
            on_scroll: Event::new(),
        }
    }
}

impl ScrollBar {
    crate::property! {
        /// `SmallChange`: how far an arrow click or arrow key scrolls.
        small_change, set_small_change: i32;
        /// `LargeChange`: how far a track click or Page Up/Down scrolls.
        large_change, set_large_change: i32;
    }
    /// `Kind`: horizontal or vertical.
    pub fn kind(&self) -> ScrollBarKind {
        self.kind
    }
    /// `Kind := k`; at run time the width and height are swapped, as in
    /// the VCL.
    pub fn set_kind(&mut self, k: ScrollBarKind) {
        if k != self.kind {
            self.kind = k;
            if !self.ctl.base.is_loading() {
                let b = self.ctl.bounds();
                self.ctl.set_bounds(b.left, b.top, b.height(), b.width());
            }
            self.ctl.invalidate();
        }
    }
    /// `PageSize`: the visible part of the range (the thumb's length);
    /// 0 for a fixed-size thumb.
    pub fn page_size(&self) -> i32 {
        self.page_size
    }
    /// `PageSize := n`; the position is clamped to the new range.
    pub fn set_page_size(&mut self, n: i32) {
        let n = n.max(0);
        if n != self.page_size {
            self.page_size = n;
            self.position = self.position.clamp(self.min, self.max_position());
            self.ctl.invalidate();
        }
    }
    /// `Position`: the thumb position, between `Min` and `Max`.
    pub fn position(&self) -> i32 {
        self.position
    }
    /// `Position := p`, clamped to the range; `OnChange` does not fire.
    pub fn set_position(&mut self, p: i32) {
        let p = p.clamp(self.min, self.max_position());
        if p != self.position {
            self.position = p;
            self.ctl.invalidate();
        }
    }
    /// `Min`: the smallest position.
    pub fn min(&self) -> i32 {
        self.min
    }
    /// `Max`: the largest position (with a page, the end of the page).
    pub fn max(&self) -> i32 {
        self.max
    }
    /// `Min := v`; `Max` is raised to it if needed.
    pub fn set_min(&mut self, v: i32) {
        let m = self.max;
        self.set_range(v, m);
    }
    /// `Max := v`; kept at least `Min`.
    pub fn set_max(&mut self, v: i32) {
        let m = self.min;
        self.set_range(m, v);
    }
    /// `SetParams`-style: sets `Min` and `Max` together.
    pub fn set_range(&mut self, min: i32, max: i32) {
        self.min = min;
        self.max = max.max(min);
        self.position = self.position.clamp(self.min, self.max_position());
        self.ctl.invalidate();
    }
    /// The largest position: with a page, the thumb stops at the end.
    fn max_position(&self) -> i32 {
        if self.page_size > 0 {
            self.max
                .saturating_sub(self.page_size)
                .saturating_add(1)
                .max(self.min)
        } else {
            self.max
        }
    }
    fn horizontal(&self) -> bool {
        self.kind == ScrollBarKind::Horizontal
    }
    fn thickness(&self) -> i32 {
        if self.horizontal() {
            self.ctl.height()
        } else {
            self.ctl.width()
        }
    }
    fn length(&self) -> i32 {
        if self.horizontal() {
            self.ctl.width()
        } else {
            self.ctl.height()
        }
    }
    /// Track start/length and thumb start/length along the axis.
    fn geometry(&self) -> (i32, i32, i32, i32) {
        let t = if crate::visuals::ml::on() {
            0
        } else {
            self.thickness()
        };
        let thick = self.thickness();
        let track_len = (self.length() - 2 * t).max(0);
        // In i64: `Max = i32::MAX` and big positions overflow i32 (CTRLS-18).
        let span = (i64::from(self.max) - i64::from(self.min) + 1).max(1);
        let thumb = if self.page_size > 0 {
            ((i64::from(track_len) * i64::from(self.page_size) / span) as i32)
                .max(thick.min(track_len))
        } else {
            thick.min(track_len)
        };
        let range = (i64::from(self.max_position()) - i64::from(self.min)).max(1);
        let off = (i64::from(track_len - thumb) * (i64::from(self.position) - i64::from(self.min))
            / range) as i32;
        (t, track_len, t + off, thumb)
    }
    fn scroll_by(&mut self, app: &mut App, code: crate::messages::ScrollCode, target: i32) {
        let mut a = ScrollEventArgs {
            code,
            position: target.clamp(self.min, self.max_position()),
        };
        crate::fire!(self.on_scroll, app, self, &mut a);
        let p = a.position.clamp(self.min, self.max_position());
        if p != self.position {
            self.position = p;
            self.ctl.invalidate();
            crate::fire!(self.on_change, app, self, &mut ());
        }
    }
}

crate::impl_component!(ScrollBar, class = "ScrollBar", control = ctl);
impl Component for ScrollBar {}

impl Control for ScrollBar {
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::LEFT
                | VirtualKey::RIGHT
                | VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::PRIOR
                | VirtualKey::NEXT
                | VirtualKey::HOME
                | VirtualKey::END
        )
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        use crate::messages::ScrollCode;
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        let at = if self.horizontal() { args.x } else { args.y };
        let (t, track_len, thumb_at, thumb) = self.geometry();
        let p = self.position;
        if at < t {
            self.scroll_by(app, ScrollCode::LineUp, p - self.small_change);
        } else if at >= t + track_len {
            self.scroll_by(app, ScrollCode::LineDown, p + self.small_change);
        } else if at < thumb_at {
            self.scroll_by(
                app,
                ScrollCode::PageUp,
                p - self.large_change.max(self.page_size),
            );
        } else if at >= thumb_at + thumb {
            self.scroll_by(
                app,
                ScrollCode::PageDown,
                p + self.large_change.max(self.page_size),
            );
        } else {
            self.drag = Some(at - thumb_at);
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let Some(grab) = self.drag else { return };
        let at = if self.horizontal() { args.x } else { args.y };
        let (t, track_len, _, thumb) = self.geometry();
        let span = (track_len - thumb).max(1);
        let off = (at - grab - t).clamp(0, span);
        let p = (i64::from(self.min)
            + i64::from(off) * (i64::from(self.max_position()) - i64::from(self.min))
                / i64::from(span)) as i32;
        self.scroll_by(app, crate::messages::ScrollCode::Track(p), p);
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        self.drag = None;
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        use crate::messages::ScrollCode;
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let p = self.position;
        match key {
            VirtualKey::LEFT | VirtualKey::UP => {
                self.scroll_by(app, ScrollCode::LineUp, p - self.small_change)
            }
            VirtualKey::RIGHT | VirtualKey::DOWN => {
                self.scroll_by(app, ScrollCode::LineDown, p + self.small_change)
            }
            VirtualKey::PRIOR => self.scroll_by(
                app,
                ScrollCode::PageUp,
                p - self.large_change.max(self.page_size),
            ),
            VirtualKey::NEXT => self.scroll_by(
                app,
                ScrollCode::PageDown,
                p + self.large_change.max(self.page_size),
            ),
            VirtualKey::HOME => self.scroll_by(app, ScrollCode::Top, self.min),
            VirtualKey::END => self.scroll_by(app, ScrollCode::Bottom, self.max),
            _ => return,
        }
        args.key = None;
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        if crate::visuals::ml::on() && c.character_cell().is_none() {
            // Material: no arrows, a thin rounded thumb (wider while dragged) over a quiet rounded track.
            use crate::visuals::ml;
            let (_, _, thumb_at, thumb) = self.geometry();
            let h = self.horizontal();
            let w = if self.drag.is_some() { 8 } else { 6 };
            let thick = if h { r.height() } else { r.width() };
            let off = (thick - w) / 2;
            let band = |a: i32, len: i32, inset: i32| {
                if h {
                    Rect::bounds(a, off + inset, len, w - 2 * inset)
                } else {
                    Rect::bounds(off + inset, a, w - 2 * inset, len)
                }
            };
            let len = if h { r.width() } else { r.height() };
            ml::fill_rr(c, band(0, len, 0), w / 2, ml::container());
            let col = if info.enabled {
                ml::state(
                    ml::on_variant(),
                    ml::on_surface(),
                    self.ctl.mouse_over,
                    self.drag.is_some(),
                )
            } else {
                ml::disabled(ml::on_variant(), ml::surface())
            };
            ml::fill_rr(c, band(thumb_at, thumb, 0), w / 2, col);
            return;
        }
        c.fill_rect(r, crate::graphics::scroll_track_color());
        let (t, track_len, thumb_at, thumb) = self.geometry();
        let h = self.horizontal();
        let rect = |a: i32, len: i32| {
            if h {
                Rect::bounds(a, 0, len, r.height())
            } else {
                Rect::bounds(0, a, r.width(), len)
            }
        };
        let arrow_color = if info.enabled {
            crate::graphics::scroll_thumb_color(true)
        } else {
            Color::GRAY_TEXT
        };
        if c.character_cell().is_some() {
            c.text_rect(
                rect(0, t),
                if h { "<" } else { "^" },
                &info.font,
                arrow_color,
                Alignment::Center,
                TextLayout::Center,
            );
            c.text_rect(
                rect(t + track_len, t),
                if h { ">" } else { "v" },
                &info.font,
                arrow_color,
                Alignment::Center,
                TextLayout::Center,
            );
            c.fill_rect(rect(thumb_at, thumb), Color::GRAY);
            return;
        }
        for (start, up) in [(0, true), (t + track_len, false)] {
            let ar = rect(start, t);
            let (cx, cy) = (
                i32::midpoint(ar.left, ar.right),
                i32::midpoint(ar.top, ar.bottom),
            );
            for i in 0..4 {
                match (h, up) {
                    (true, true) => c.line(
                        Point::new(cx - 2 + i, cy - i),
                        Point::new(cx - 2 + i, cy + i),
                        arrow_color,
                        PenStyle::Solid,
                    ),
                    (true, false) => c.line(
                        Point::new(cx + 2 - i, cy - i),
                        Point::new(cx + 2 - i, cy + i),
                        arrow_color,
                        PenStyle::Solid,
                    ),
                    (false, true) => c.line(
                        Point::new(cx - i, cy - 2 + i),
                        Point::new(cx + i, cy - 2 + i),
                        arrow_color,
                        PenStyle::Solid,
                    ),
                    (false, false) => c.line(
                        Point::new(cx - i, cy + 2 - i),
                        Point::new(cx + i, cy + 2 - i),
                        arrow_color,
                        PenStyle::Solid,
                    ),
                }
            }
        }
        let tr = rect(thumb_at, thumb);
        let thumb_fill = match crate::visuals::chrome_tokens() {
            Some(t) if info.enabled && (self.ctl.mouse_over || self.drag.is_some()) => {
                t.accent_for(true, self.drag.is_some())
            }
            _ => crate::graphics::scroll_thumb_color(self.drag.is_some()),
        };
        c.fill_rect(
            if h {
                tr.inflate(0, -3)
            } else {
                tr.inflate(-3, 0)
            },
            thumb_fill,
        );
    }
}

crate::published! {
    impl ScrollBar {
        @base ctl;
        Kind: Ident (kind, set_kind);
        Min: Int { get(s) s.min; set(s, v) s.set_min(v); }
        Max: Int { get(s) s.max; set(s, v) s.set_max(v); }
        Position: Int { get(s) s.position; set(s, v) s.set_position(v); }
        PageSize: Int (page_size, set_page_size);
        SmallChange: Int (small_change, set_small_change);
        LargeChange: Int (large_change, set_large_change);
        OnChange: Event (on_change);
        OnScroll: Event (on_scroll);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn huge_ranges_do_not_overflow() {
        // CTRLS-18
        let mut sb = ScrollBar::default();
        sb.ctl.set_bounds(0, 0, 534, 17);
        sb.set_range(0, i32::MAX);
        sb.set_page_size(1000);
        sb.set_position(2_000_000_000);
        let (t, track_len, thumb_at, thumb) = sb.geometry();
        assert_eq!(track_len, 500);
        let room = track_len - thumb;
        let off = thumb_at - t;
        assert!(off >= 0 && off <= room);
        assert!(
            off * 100 / room >= 90 && off * 100 / room <= 95,
            "{off} of {room}"
        );
    }
}
