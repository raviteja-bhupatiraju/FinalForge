//! `OverlayPanel`: a translucent rectangle over its siblings (a tint blended with what is under
//! it, and an outline), and [`DropOverlay`], the preview of a drag & drop built on it.
//!
//! The overlay is a child control that paints itself with the canvas's alpha blending, so it works
//! on every widgetset.  Character-cell widgetsets cannot blend: they get the outline only, one cell
//! thick.  (The marks of `Control::overlay_marks` that some widgetsets show in a window of their own
//! are opaque, so they cannot carry a tint.)

use crate::app::App;
use crate::component::{Component, ComponentId};
use crate::controls::*;
use crate::graphics::{Canvas, Image, ImageFilter};
use crate::types::*;

/// A translucent panel: `Tint` blended at `Opacity` (0..255) over what is below, and a frame of
/// `BorderWidth` pixels in `BorderColor`.  It takes no children and no mouse input.
#[derive(Debug)]
pub struct OverlayPanel {
    pub ctl: ControlBase,
    tint: Color,
    opacity: i32,
    border_width: i32,
    border_color: Color,
}

impl Default for OverlayPanel {
    fn default() -> Self {
        OverlayPanel {
            ctl: ControlBase::with_size(100, 60),
            tint: Color::ACCENT,
            opacity: 70,
            border_width: 2,
            border_color: Color::ACCENT,
        }
    }
}

impl OverlayPanel {
    pub fn tint(&self) -> Color {
        self.tint
    }
    pub fn set_tint(&mut self, v: Color) {
        if self.tint != v {
            self.tint = v;
            self.ctl.invalidate();
        }
    }
    /// `Opacity`: how much of the tint shows (0 clear, 255 solid).
    pub fn opacity(&self) -> i32 {
        self.opacity
    }
    pub fn set_opacity(&mut self, v: i32) {
        let v = v.clamp(0, 255);
        if self.opacity != v {
            self.opacity = v;
            self.ctl.invalidate();
        }
    }
    pub fn border_width(&self) -> i32 {
        self.border_width
    }
    pub fn set_border_width(&mut self, v: i32) {
        let v = v.max(0);
        if self.border_width != v {
            self.border_width = v;
            self.ctl.invalidate();
        }
    }
    pub fn border_color(&self) -> Color {
        self.border_color
    }
    pub fn set_border_color(&mut self, v: Color) {
        if self.border_color != v {
            self.border_color = v;
            self.ctl.invalidate();
        }
    }
    /// The four sides of the frame in a `w` x `h` panel, `t` thick.
    pub fn frame_rects(w: i32, h: i32, t: i32) -> [Rect; 4] {
        let t = t.min(w / 2).min(h / 2).max(0);
        [
            Rect::new(0, 0, w, t),
            Rect::new(0, h - t, w, h),
            Rect::new(0, t, t, h - t),
            Rect::new(w - t, t, w, h - t),
        ]
    }
}

crate::impl_component!(OverlayPanel, class = "OverlayPanel", control = ctl);
impl Component for OverlayPanel {}

impl Control for OverlayPanel {
    fn accepts_children(&self) -> bool {
        false
    }
    fn paint(&self, c: &mut dyn Canvas, _info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        let cells = c.character_cell().is_some();
        if !cells && self.opacity > 0 {
            let (r, g, b) = self.tint.to_rgb_default();
            let fill = Image::filled(
                1,
                1,
                0xFF00_0000 | (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b),
            );
            c.draw_image_ex(
                Rect::new(0, 0, w, h),
                &fill,
                Rect::new(0, 0, 1, 1),
                self.opacity as u8,
                ImageFilter::Nearest,
            );
        }
        let t = if cells { 1 } else { self.border_width };
        if t > 0 {
            for r in Self::frame_rects(w, h, t) {
                c.fill_rect(r, self.border_color);
            }
        }
    }
}

crate::published! {
    impl OverlayPanel {
        @base ctl;
        Tint: Color { get(s) s.tint; set(s, v) s.set_tint(v); }
        Opacity: Int (opacity, set_opacity);
        BorderWidth: Int (border_width, set_border_width);
        BorderColor: Color { get(s) s.border_color; set(s, v) s.set_border_color(v); }
    }
}

/// The preview of where a dropped thing lands: one [`OverlayPanel`] made on first use, moved over
/// the rectangle and hidden again.  Rectangles are in the coordinates of the form (what
/// `OnTabDrag` gives).
#[derive(Debug, Default)]
pub struct DropOverlay {
    panel: Option<ComponentId>,
    /// Tint (and outline) color, opacity and outline width of the panel when it is made.
    style: Option<(Color, i32, i32)>,
}

impl DropOverlay {
    pub fn new() -> Self {
        DropOverlay::default()
    }

    /// An overlay whose panel is tinted `color` (also its outline) at `opacity`, with an outline
    /// `border` pixels wide.
    pub fn styled(color: Color, opacity: i32, border: i32) -> Self {
        DropOverlay {
            panel: None,
            style: Some((color, opacity, border)),
        }
    }

    /// The overlay control's id, once made (it may have been destroyed since).
    pub fn id(&self) -> Option<ComponentId> {
        self.panel
    }

    /// The overlay control, once made.
    pub fn panel(&self, app: &App) -> Option<ComponentId> {
        self.panel.filter(|p| app.exists(*p))
    }

    /// Shows the preview over `rect` (form coordinates), above its siblings in `host`; `None`
    /// hides it.  `owner` owns the control when it is made.
    pub fn show(
        &mut self,
        app: &mut App,
        owner: ComponentId,
        host: ComponentId,
        rect: Option<Rect>,
    ) {
        let Some(r) = rect else { return self.hide(app) };
        let id = match self.panel(app) {
            Some(p) => p,
            None => {
                let p = app.create_control::<OverlayPanel>(Some(owner), host);
                if let Some((color, opacity, border)) = self.style {
                    let o = &mut app[p];
                    o.set_tint(color);
                    o.set_border_color(color);
                    o.set_opacity(opacity);
                    o.set_border_width(border);
                }
                let p = p.id();
                if let Some(c) = app.control_mut(p) {
                    c.ctl_mut().set_align(Align::None);
                    c.ctl_mut().set_visible(false);
                }
                self.panel = Some(p);
                p
            }
        };
        if app.control(id).and_then(|c| c.ctl().parent()) != Some(host) {
            app.set_parent(id, Some(host));
        }
        let at = app.form_to_client(host, Point::new(r.left, r.top));
        if let Some(c) = app.control_mut(id) {
            c.ctl_mut().set_bounds(at.x, at.y, r.width(), r.height());
            c.ctl_mut().set_visible(true);
        }
        app.bring_to_front(id);
    }

    pub fn hide(&mut self, app: &mut App) {
        if let Some(p) = self.panel(app)
            && let Some(c) = app.control_mut(p)
        {
            c.ctl_mut().set_visible(false);
        }
    }

    /// The bounds the preview shows at (its parent's client coordinates), if it is showing.
    pub fn rect(&self, app: &App) -> Option<Rect> {
        let p = self.panel(app)?;
        app.control(p)
            .filter(|c| c.ctl().visible())
            .map(|c| c.ctl().bounds())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_covers_the_edges_once() {
        let f = OverlayPanel::frame_rects(20, 10, 2);
        let area: i32 = f.iter().map(|r| r.width() * r.height()).sum();
        assert_eq!(area, 20 * 10 - 16 * 6);
    }

    #[test]
    fn frame_of_a_tiny_panel_stays_inside() {
        for r in OverlayPanel::frame_rects(3, 3, 5) {
            assert!(r.left >= 0 && r.top >= 0 && r.right <= 3 && r.bottom <= 3);
        }
    }
}
