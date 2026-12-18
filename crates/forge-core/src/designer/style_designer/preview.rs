//! The Style Designer's preview: real CCL controls (buttons in their
//! normal, hover, pressed and disabled states, edits, a combo box, check
//! boxes, radio buttons, toggle switches, a list, a tree, tabs, a grid, a
//! group box with a progress bar and a track bar) plus a title bar, a menu
//! and a hint, painted with the style being designed at 100, 150 or 200%.
//!
//! The controls live in an application of their own on the headless
//! widgetset ([`PreviewScene`]): no window is made for them and the IDE's
//! controls are not touched.  They paint with their own paint code onto
//! the preview's canvas while the edited palette is the current one
//! (`ccl::styles::set_current_palette`), scaled by a [`ScaledCanvas`].

use std::cell::RefCell;

use ccl::app::App;
use ccl::component::{Component, ComponentId};
use ccl::controls::*;
use ccl::graphics::{Canvas, FillRule, Image, ImageFilter, PenStyle, PointF, TextMetrics};
use ccl::messages::*;
use ccl::styles::{Palette, Style};
use ccl::types::*;
use ccl::widgetset::NoGui;

// ---------------------------------------------------------------------------
// A canvas that scales
// ---------------------------------------------------------------------------

/// Draws on another canvas `zoom` times as large: coordinates, line
/// widths and fonts scale; the controls painting on it keep their logical
/// coordinates.
pub struct ScaledCanvas<'a> {
    inner: &'a mut dyn Canvas,
    zoom: f64,
    /// The logical origin.
    origin: Point,
    /// The clip, logical, with origin (0, 0).
    clip: Option<Rect>,
    /// The inner canvas's clip when this one was made (inner space).
    base_clip: Option<Rect>,
}

impl<'a> ScaledCanvas<'a> {
    /// Wraps `inner`, drawing at its origin as it is now.
    pub fn new(inner: &'a mut dyn Canvas, zoom: f64) -> ScaledCanvas<'a> {
        let base_clip = inner.set_clip(None);
        inner.set_clip(base_clip);
        ScaledCanvas {
            inner,
            zoom: zoom.max(0.25),
            origin: Point::default(),
            clip: None,
            base_clip,
        }
    }
    fn s(&self, v: i32) -> i32 {
        (f64::from(v) * self.zoom).round() as i32
    }
    fn sp(&self, p: Point) -> Point {
        Point::new(self.s(p.x + self.origin.x), self.s(p.y + self.origin.y))
    }
    fn spf(&self, p: PointF) -> PointF {
        (
            (p.0 + f64::from(self.origin.x)) * self.zoom,
            (p.1 + f64::from(self.origin.y)) * self.zoom,
        )
    }
    fn sr(&self, r: Rect) -> Rect {
        let r = r.offset(self.origin.x, self.origin.y);
        Rect::new(
            self.s(r.left),
            self.s(r.top),
            self.s(r.right),
            self.s(r.bottom),
        )
    }
    fn font(&self, f: &Font) -> Font {
        let size = if f.size <= 0 { 9 } else { f.size };
        Font {
            size: ((f64::from(size) * self.zoom).round() as i32).max(1),
            ..f.clone()
        }
    }
    /// The width of a one pixel line.
    fn pen(&self) -> i32 {
        (self.zoom.round() as i32).max(1)
    }
    fn apply_clip(&mut self) {
        let scaled = self.clip.map(|c| {
            Rect::new(
                self.s(c.left),
                self.s(c.top),
                self.s(c.right),
                self.s(c.bottom),
            )
        });
        let r = match (scaled, self.base_clip) {
            (Some(a), Some(b)) => Some(a.intersect(&b)),
            (a, b) => a.or(b),
        };
        self.inner.set_clip(r);
    }
    /// Puts the inner canvas's clip back.
    pub fn finish(self) {
        self.inner.set_clip(self.base_clip);
    }
}

impl TextMetrics for ScaledCanvas<'_> {
    fn text_extent(&self, text: &str, font: &Font) -> Size {
        let e = self.inner.text_extent(text, &self.font(font));
        Size::new(
            (f64::from(e.cx) / self.zoom).round() as i32,
            (f64::from(e.cy) / self.zoom).round() as i32,
        )
    }
    fn character_cell(&self) -> Option<Size> {
        self.inner.character_cell()
    }
}

impl Canvas for ScaledCanvas<'_> {
    fn pixels_per_inch(&self) -> i32 {
        (f64::from(self.inner.pixels_per_inch()) * self.zoom).round() as i32
    }
    fn fill_rect(&mut self, r: Rect, color: Color) {
        let r = self.sr(r);
        self.inner.fill_rect(r, color);
    }
    fn frame_rect(&mut self, r: Rect, color: Color) {
        let mut r = self.sr(r);
        for _ in 0..self.pen() {
            if r.width() <= 0 || r.height() <= 0 {
                break;
            }
            self.inner.frame_rect(r, color);
            r = r.inflate(-1, -1);
        }
    }
    fn line(&mut self, from: Point, to: Point, color: Color, style: PenStyle) {
        let (a, b, w) = (self.sp(from), self.sp(to), self.pen());
        if w > 1 && style == PenStyle::Solid && (a.x == b.x || a.y == b.y) {
            let r = if a.y == b.y {
                Rect::new(a.x.min(b.x), a.y, a.x.max(b.x), a.y + w)
            } else {
                Rect::new(a.x, a.y.min(b.y), a.x + w, a.y.max(b.y))
            };
            self.inner.fill_rect(r, color);
            return;
        }
        for i in 0..w {
            let (dx, dy) = if (b.x - a.x).abs() > (b.y - a.y).abs() {
                (0, i)
            } else {
                (i, 0)
            };
            self.inner.line(
                Point::new(a.x + dx, a.y + dy),
                Point::new(b.x + dx, b.y + dy),
                color,
                style,
            );
        }
    }
    fn text_out(&mut self, pos: Point, text: &str, font: &Font, color: Color) {
        let (p, f) = (self.sp(pos), self.font(font));
        self.inner.text_out(p, text, &f, color);
    }
    fn text_out_rotated(&mut self, pos: Point, text: &str, font: &Font, color: Color, angle: i32) {
        let (p, f) = (self.sp(pos), self.font(font));
        self.inner.text_out_rotated(p, text, &f, color, angle);
    }
    fn set_clip(&mut self, r: Option<Rect>) -> Option<Rect> {
        let o = self.origin;
        let old = std::mem::replace(&mut self.clip, r.map(|r| r.offset(o.x, o.y)));
        self.apply_clip();
        old.map(|c| c.offset(-o.x, -o.y))
    }
    fn set_clip_region(&mut self, rgn: Option<&ccl::graphics::Region>) {
        // Regions are not scaled: their bounds clip instead.
        let r = rgn.map(|g| g.bounds());
        self.set_clip(r);
    }
    fn set_origin(&mut self, origin: Point) -> Point {
        std::mem::replace(&mut self.origin, origin)
    }
    fn origin(&self) -> Point {
        self.origin
    }
    fn polyline(&mut self, pts: &[Point], color: Color, style: PenStyle) {
        for w in pts.windows(2) {
            self.line(w[0], w[1], color, style);
        }
    }
    fn polyline_f(&mut self, pts: &[PointF], color: Color, style: PenStyle) {
        let v: Vec<PointF> = pts.iter().map(|p| self.spf(*p)).collect();
        self.inner.polyline_f(&v, color, style);
    }
    fn fill_polygon(&mut self, pts: &[Point], color: Color) {
        let v: Vec<Point> = pts.iter().map(|p| self.sp(*p)).collect();
        self.inner.fill_polygon(&v, color);
    }
    fn fill_ellipse(&mut self, r: Rect, color: Color) {
        let r = self.sr(r);
        self.inner.fill_ellipse(r, color);
    }
    fn ellipse(&mut self, r: Rect, color: Color) {
        let r = self.sr(r);
        self.inner.ellipse(r, color);
    }
    fn fill_path(&mut self, path: &[Vec<PointF>], color: Color, rule: FillRule) {
        let v: Vec<Vec<PointF>> = path
            .iter()
            .map(|p| p.iter().map(|q| self.spf(*q)).collect())
            .collect();
        self.inner.fill_path(&v, color, rule);
    }
    fn draw_image(&mut self, pos: Point, img: &Image) {
        let dest = self.sr(Rect::bounds(pos.x, pos.y, img.width, img.height));
        self.inner.draw_image_ex(
            dest,
            img,
            Rect::new(0, 0, img.width, img.height),
            255,
            ImageFilter::Bilinear,
        );
    }
    fn draw_image_ex(
        &mut self,
        dest: Rect,
        img: &Image,
        src: Rect,
        opacity: u8,
        filter: ImageFilter,
    ) {
        let dest = self.sr(dest);
        self.inner.draw_image_ex(dest, img, src, opacity, filter);
    }
    fn set_antialias(&mut self, on: bool) -> bool {
        self.inner.set_antialias(on)
    }
    fn set_pixel(&mut self, p: Point, color: Color) {
        self.fill_rect(Rect::bounds(p.x, p.y, 1, 1), color);
    }
}

// ---------------------------------------------------------------------------
// Palettes made current
// ---------------------------------------------------------------------------

thread_local! {
    /// The palettes made `'static` for painting (current palettes must
    /// live for good), newest last; reused when a style comes back (undo).
    static LEAKED: RefCell<Vec<&'static Palette>> = const { RefCell::new(Vec::new()) };
}

/// A `'static` copy of `p` (made once per distinct palette).
pub fn static_palette(p: &Palette) -> &'static Palette {
    LEAKED.with(|l| {
        let mut l = l.borrow_mut();
        if let Some(i) = l.iter().rposition(|q| *q == p) {
            let q = l.remove(i);
            l.push(q);
            return q;
        }
        let q: &'static Palette = Box::leak(Box::new(p.clone()));
        l.push(q);
        q
    })
}

// ---------------------------------------------------------------------------
// The scene
// ---------------------------------------------------------------------------

/// A section caption of the scene.
struct Caption {
    at: Point,
    text: &'static str,
}

/// A check box or radio button the scene draws.
struct Choice {
    at: Point,
    text: &'static str,
    on: bool,
    radio: bool,
}

/// The preview's controls in an application of their own (headless).
pub struct PreviewScene {
    app: App,
    form: ComponentId,
    choices: Vec<Choice>,
    /// Top-level controls of the scene: (id, drawn as focused).
    items: Vec<(ComponentId, bool)>,
    captions: Vec<Caption>,
}

/// The scene's size at 100%.
pub const SCENE: Size = Size { cx: 640, cy: 600 };

/// The right column's left edge.
const RIGHT: i32 = 412;

impl std::fmt::Debug for PreviewScene {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewScene")
            .field("items", &self.items.len())
            .finish()
    }
}

impl Default for PreviewScene {
    fn default() -> Self {
        Self::new()
    }
}

impl PreviewScene {
    pub fn new() -> PreviewScene {
        use ccl::comctrls::{TabControl, TrackBar, TreeView};
        use ccl::extctrls::{GroupBox, ProgressBar};
        use ccl::stdctrls::{Button, ComboBox, Edit, ListBox};
        let mut app = App::new(Box::new(NoGui::pixel()));
        let f = app.create_form::<ccl::forms::Form>().id();
        app.control_mut(f)
            .unwrap()
            .ctl_mut()
            .set_bounds(0, 0, SCENE.cx, SCENE.cy);
        let mut items: Vec<(ComponentId, bool)> = Vec::new();
        let mut captions = Vec::new();
        let place = |app: &mut App, id: ComponentId, x: i32, y: i32, w: i32, h: i32| {
            app.control_mut(id)
                .unwrap()
                .ctl_mut()
                .set_bounds(x, y, w, h);
        };
        let (l, top) = (16, 68);
        // Buttons.
        captions.push(Caption {
            at: Point::new(l, top),
            text: "Buttons",
        });
        let mut buttons = Vec::new();
        for (i, cap) in ["Default", "Hover", "Pressed", "Disabled"]
            .iter()
            .enumerate()
        {
            let b = app.create_control::<Button>(Some(f), f).id();
            place(&mut app, b, l + i as i32 * 94, top + 20, 88, 30);
            let btn = app.get_mut::<Button>(b).unwrap();
            btn.ctl.set_caption(*cap);
            btn.default = i == 0;
            items.push((b, false));
            buttons.push(b);
        }
        // Text input.
        let y = top + 64;
        captions.push(Caption {
            at: Point::new(l, y),
            text: "Text input",
        });
        let e = app.create_control::<Edit>(Some(f), f).id();
        place(&mut app, e, l, y + 20, 182, 28);
        app.get_mut::<Edit>(e).unwrap().set_text("Focused edit");
        items.push((e, true));
        let cb = app.create_control::<ComboBox>(Some(f), f).id();
        place(&mut app, cb, l + 194, y + 20, 174, 28);
        if let Some(c) = app.get_mut::<ComboBox>(cb) {
            c.items_mut()
                .set_from_vec(vec!["Combo box".into(), "Second".into()]);
            c.set_item_index(0);
        }
        items.push((cb, false));
        // Choices.
        let y = y + 64;
        captions.push(Caption {
            at: Point::new(l, y),
            text: "Choices",
        });
        // Check boxes and radio buttons are native widgets in a program:
        // drawn here the way current desktops show them.
        let mut choices = Vec::new();
        for (i, (cap, on)) in [("Checked", true), ("Unchecked", false)].iter().enumerate() {
            choices.push(Choice {
                at: Point::new(l + i as i32 * 98, y + 22),
                text: cap,
                on: *on,
                radio: false,
            });
        }
        for (i, (cap, on)) in [("Option A", true), ("Option B", false)].iter().enumerate() {
            choices.push(Choice {
                at: Point::new(l + 196 + i as i32 * 92, y + 22),
                text: cap,
                on: *on,
                radio: true,
            });
        }
        for (i, on) in [true, false].iter().enumerate() {
            let t = app
                .create_control::<ccl::toggleswitch::ToggleSwitch>(Some(f), f)
                .id();
            place(&mut app, t, l + i as i32 * 120, y + 48, 110, 22);
            if *on {
                app.get_mut::<ccl::toggleswitch::ToggleSwitch>(t)
                    .unwrap()
                    .set_state(ccl::toggleswitch::ToggleSwitchState::On);
            }
            items.push((t, false));
        }
        // Lists.
        let y = y + 86;
        captions.push(Caption {
            at: Point::new(l, y),
            text: "List and tree",
        });
        let lb = app.create_control::<ListBox>(Some(f), f).id();
        place(&mut app, lb, l, y + 20, 182, 112);
        if let Some(b) = app.get_mut::<ListBox>(lb) {
            for s in ["Inbox", "Drafts", "Sent items", "Archive", "Junk"] {
                b.items_mut().add(s);
            }
            b.set_item_index(1);
        }
        items.push((lb, false));
        let tv = app.create_control::<TreeView>(Some(f), f).id();
        place(&mut app, tv, l + 194, y + 20, 174, 112);
        {
            let t = app.get_mut::<TreeView>(tv).unwrap();
            let root = t.items_mut().add(None, "Project");
            let src = t.items_mut().add(Some(root), "src");
            t.items_mut().add(Some(src), "main.rs");
            let sel = t.items_mut().add(Some(src), "unit1.rs");
            t.items_mut().add(Some(root), "Cargo.toml");
            let _ = sel;
        }
        let nodes: Vec<_> = {
            let t = app.get::<TreeView>(tv).unwrap();
            t.items().iter_depth_first().map(|(n, _)| n).collect()
        };
        app.with_taken_as::<TreeView, _>(tv, |app, t| {
            for n in &nodes {
                t.set_expanded(app, *n, true);
            }
            if let Some(n) = nodes.get(3) {
                t.set_selected(Some(*n));
            }
        });
        items.push((tv, false));
        // Tabs and grid.
        let y = y + 146;
        captions.push(Caption {
            at: Point::new(l, y),
            text: "Tabs and grid",
        });
        let tc = app.create_control::<TabControl>(Some(f), f).id();
        place(&mut app, tc, l, y + 20, 368, 30);
        if let Some(t) = app.get_mut::<TabControl>(tc) {
            t.set_tabs(vec![
                "General".into(),
                "Appearance".into(),
                "Advanced".into(),
            ]);
            t.set_tab_index(1);
        }
        items.push((tc, false));
        let g = app
            .create_control::<ccl::grids::StringGrid>(Some(f), f)
            .id();
        place(&mut app, g, l, y + 54, 368, 96);
        if let Some(grid) = app.get_mut::<ccl::grids::StringGrid>(g) {
            grid.set_col_count(3);
            grid.set_row_count(4);
            for (r, row) in [
                ["Name", "Size", "Kind"],
                ["main.rs", "4 KB", "Rust"],
                ["unit1.rfm", "2 KB", "Form"],
                ["logo.png", "18 KB", "Image"],
            ]
            .iter()
            .enumerate()
            {
                for (c, v) in row.iter().enumerate() {
                    grid.set_cell(c, r, *v);
                }
            }
            grid.set_col_width(0, 150);
            grid.set_col_width(1, 100);
            grid.set_col_width(2, 112);
        }
        items.push((g, false));
        // The right column: a menu and a hint are drawn; a group box.
        let gy = top + 214;
        let gb = app.create_control::<GroupBox>(Some(f), f).id();
        place(&mut app, gb, RIGHT, gy, 212, 128);
        app.get_mut::<GroupBox>(gb)
            .unwrap()
            .ctl_mut()
            .set_caption("Group box");
        let pb = app.create_control::<ProgressBar>(Some(f), gb).id();
        place(&mut app, pb, 14, 30, 182, 12);
        if let Some(p) = app.get_mut::<ProgressBar>(pb) {
            p.set_max(100);
            p.set_position(62);
        }
        let tb = app.create_control::<TrackBar>(Some(f), gb).id();
        place(&mut app, tb, 8, 56, 194, 36);
        if let Some(t) = app.get_mut::<TrackBar>(tb) {
            t.set_max(10);
            t.set_position(4);
        }
        items.push((gb, false));
        captions.push(Caption {
            at: Point::new(RIGHT, top),
            text: "Menu",
        });
        captions.push(Caption {
            at: Point::new(RIGHT, gy + 146),
            text: "Hint and link",
        });
        app.show_form(f);
        app.sync();
        app.sync();
        // The button states.
        let at = |app: &App, id: ComponentId| {
            let c = app.control(id).unwrap().ctl();
            (c.width() / 2, c.height() / 2)
        };
        let (x, yy) = at(&app, buttons[1]);
        hover(&mut app, buttons[1], x, yy);
        let (x, yy) = at(&app, buttons[2]);
        hover(&mut app, buttons[2], x, yy);
        app.dispatch(
            buttons[2],
            Message::MouseDown(MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::empty(),
                x,
                y: yy,
            }),
        );
        app.control_mut(buttons[3])
            .unwrap()
            .ctl_mut()
            .set_enabled(false);
        app.sync();
        PreviewScene {
            app,
            form: f,
            choices,
            items,
            captions,
        }
    }

    /// The scene's application (tests read its controls).
    pub fn app(&self) -> &App {
        &self.app
    }

    /// The controls of the scene, by class name (for tests).
    pub fn classes(&self) -> Vec<String> {
        self.items
            .iter()
            .filter_map(|(id, _)| self.app.control(*id).map(|c| c.class_name().to_string()))
            .collect()
    }

    /// Paints the scene at its origin on `c` in `style`'s colors.
    pub fn paint(&self, c: &mut dyn Canvas, style: &Style) {
        let pal = static_palette(style.palette());
        let saved = ccl::styles::current_palette();
        let cues = ccl::visuals::set_focus_cues_for_paint(false);
        ccl::styles::set_current_palette(Some(pal));
        // The form.
        c.fill_rect(Rect::new(0, 0, SCENE.cx, SCENE.cy), Color::FORM);
        let font = Font::default();
        draw_title_bar(c, &style.name, &font);
        draw_menu_bar(
            c,
            &font,
            Rect::new(0, 32, SCENE.cx, 56),
            &["File", "Edit", "View", "Help"],
            None,
        );
        let mut bold = font.clone();
        bold.style.include(FontStyle::Bold);
        for cap in &self.captions {
            c.text_out(cap.at, cap.text, &bold, Color::WINDOW_TEXT);
        }
        // Menu.
        let m = Rect::new(RIGHT, 88, RIGHT + 212, 112);
        draw_menu_bar(c, &font, m, &["File", "Edit", "View"], Some(1));
        draw_popup(c, &font, Point::new(RIGHT + 44, m.bottom));
        // Hint and link.
        let hy = 68 + 214 + 166;
        let hint = Rect::new(RIGHT, hy, RIGHT + 150, hy + 26);
        c.fill_rect(hint, Color::System(SystemColor::InfoBk));
        c.frame_rect(hint, Color::System(SystemColor::BtnShadow));
        c.text_rect(
            hint.inflate(-8, 0),
            "A helpful hint",
            &font,
            Color::System(SystemColor::InfoText),
            Alignment::LeftJustify,
            TextLayout::Center,
        );
        let link = ccl::styles::design::StyleSlot::Named("Link").resolve(style);
        let mut ul = font.clone();
        ul.style.include(FontStyle::Underline);
        c.text_out(Point::new(RIGHT + 160, hy + 5), "A link", &ul, link);
        for ch in &self.choices {
            draw_choice(c, &font, ch, style);
        }
        // The controls.
        for (id, focused) in &self.items {
            let Some(b) = self.app.control(*id).map(|c| c.ctl().bounds()) else {
                continue;
            };
            paint_control(&self.app, *id, c, Point::new(b.left, b.top), *focused, pal);
        }
        ccl::visuals::set_focus_cues_for_paint(cues);
        ccl::styles::set_current_palette(saved);
    }

    /// The form of the scene.
    pub fn form(&self) -> ComponentId {
        self.form
    }
}

fn hover(app: &mut App, id: ComponentId, x: i32, y: i32) {
    app.dispatch(id, Message::MouseEnter);
    app.dispatch(
        id,
        Message::MouseMove(MouseMoveArgs {
            shift: ShiftState::empty(),
            x,
            y,
        }),
    );
}

/// Paints control `id` and its visible children at `at` with palette
/// `pal` current.
fn paint_control(
    app: &App,
    id: ComponentId,
    c: &mut dyn Canvas,
    at: Point,
    focused: bool,
    pal: &'static Palette,
) {
    let Some(ctl) = app.control(id) else { return };
    // `paint_info` may pick a palette of its own (per-control styles in
    // the IDE): the edited one goes current after it.
    let Some(mut info) = app.paint_info(id) else {
        return;
    };
    ccl::styles::set_current_palette(Some(pal));
    info.focused = focused;
    ccl::visuals::set_focus_cues_for_paint(focused);
    let b = Rect::bounds(at.x, at.y, ctl.ctl().width(), ctl.ctl().height());
    let o = c.set_origin(Point::default());
    let clip = c.set_clip(Some(b));
    c.set_origin(at);
    c.fill_rect(Rect::new(0, 0, b.width(), b.height()), info.color);
    ctl.paint_with_app(app, c, &info);
    let co = ctl.client_origin();
    for ch in ctl.ctl().children().to_vec() {
        if let Some(cc) = app.control(ch)
            && cc.ctl().visible()
        {
            let cb = cc.ctl().bounds();
            c.set_origin(Point::default());
            paint_control(
                app,
                ch,
                c,
                Point::new(at.x + co.x + cb.left, at.y + co.y + cb.top),
                false,
                pal,
            );
        }
    }
    c.set_origin(Point::default());
    c.set_clip(clip);
    c.set_origin(o);
}

/// A check box or radio button, Windows 11 fashion: the accent filled
/// in when on.
fn draw_choice(c: &mut dyn Canvas, font: &Font, ch: &Choice, style: &Style) {
    let accent = Color::ACCENT;
    let on_accent = ccl::styles::design::StyleSlot::Named("AccentText").resolve(style);
    let edge = ccl::visuals::mix(Color::WINDOW, Color::WINDOW_TEXT, 0.55);
    let b = Rect::bounds(ch.at.x, ch.at.y + 1, 16, 16);
    let (l, t, r, bt) = (
        f64::from(b.left),
        f64::from(b.top),
        f64::from(b.right),
        f64::from(b.bottom),
    );
    let old = c.set_antialias(true);
    if ch.radio {
        if ch.on {
            c.fill_ellipse(b, accent);
            c.fill_ellipse(b.inflate(-5, -5), on_accent);
        } else {
            c.fill_ellipse(b, edge);
            c.fill_ellipse(b.inflate(-1, -1), Color::WINDOW);
        }
    } else if ch.on {
        c.fill_path(
            &[ccl::graphics::round_rect_path(l, t, r, bt, 3.5, 3.5)],
            accent,
            FillRule::NonZero,
        );
        // The check mark.
        let pts = [(l + 3.5, t + 8.0), (l + 6.5, t + 11.0), (l + 12.5, t + 5.0)];
        let mut path = Vec::new();
        for (i, w) in pts.windows(2).enumerate() {
            let (a, z) = (w[0], w[1]);
            let (dx, dy) = (z.0 - a.0, z.1 - a.1);
            let len = (dx * dx + dy * dy).sqrt();
            let (nx, ny) = (-dy / len * 0.85, dx / len * 0.85);
            let _ = i;
            path.push(vec![
                (a.0 + nx, a.1 + ny),
                (z.0 + nx, z.1 + ny),
                (z.0 - nx, z.1 - ny),
                (a.0 - nx, a.1 - ny),
            ]);
        }
        c.fill_path(&path, on_accent, FillRule::NonZero);
    } else {
        c.fill_path(
            &[ccl::graphics::round_rect_path(l, t, r, bt, 3.5, 3.5)],
            edge,
            FillRule::NonZero,
        );
        c.fill_path(
            &[ccl::graphics::round_rect_path(
                l + 1.0,
                t + 1.0,
                r - 1.0,
                bt - 1.0,
                2.5,
                2.5,
            )],
            Color::WINDOW,
            FillRule::NonZero,
        );
    }
    c.set_antialias(old);
    c.text_rect(
        Rect::new(b.right + 8, ch.at.y - 2, b.right + 120, ch.at.y + 20),
        ch.text,
        font,
        Color::WINDOW_TEXT,
        Alignment::LeftJustify,
        TextLayout::Center,
    );
}

/// A title bar across the top of the scene.
fn draw_title_bar(c: &mut dyn Canvas, name: &str, font: &Font) {
    let r = Rect::new(0, 0, SCENE.cx, 32);
    c.fill_rect(r, Color::System(SystemColor::ActiveCaption));
    // The app icon: a rounded square in the accent color.
    let icon = Rect::bounds(12, 9, 14, 14);
    c.fill_rect(icon, Color::ACCENT);
    c.text_rect(
        Rect::new(36, 0, SCENE.cx - 150, 32),
        &format!("{name} - Preview"),
        font,
        Color::System(SystemColor::CaptionText),
        Alignment::LeftJustify,
        TextLayout::Center,
    );
    // Minimize, maximize, close.
    let y = 16;
    let x0 = SCENE.cx - 138;
    c.line(
        Point::new(x0 + 18, y),
        Point::new(x0 + 28, y),
        Color::System(SystemColor::CaptionText),
        PenStyle::Solid,
    );
    let mx = x0 + 64;
    c.frame_rect(
        Rect::new(mx, y - 5, mx + 10, y + 5),
        Color::System(SystemColor::CaptionText),
    );
    let cx = x0 + 110;
    c.line(
        Point::new(cx, y - 5),
        Point::new(cx + 10, y + 5),
        Color::System(SystemColor::CaptionText),
        PenStyle::Solid,
    );
    c.line(
        Point::new(cx + 10, y - 5),
        Point::new(cx, y + 5),
        Color::System(SystemColor::CaptionText),
        PenStyle::Solid,
    );
}

/// A menu bar in `r`; item `open` highlighted.
fn draw_menu_bar(c: &mut dyn Canvas, font: &Font, r: Rect, items: &[&str], open: Option<usize>) {
    c.fill_rect(r, Color::System(SystemColor::MenuBar));
    let mut x = r.left + 4;
    for (i, it) in items.iter().enumerate() {
        let w = c.text_width(it, font) + 18;
        let ir = Rect::new(x, r.top + 1, x + w, r.bottom - 1);
        if open == Some(i) {
            c.fill_rect(ir, Color::System(SystemColor::MenuHighlight));
        }
        c.text_rect(
            ir,
            it,
            font,
            Color::System(SystemColor::MenuText),
            Alignment::Center,
            TextLayout::Center,
        );
        x += w;
    }
}

/// An open popup menu with its top-left corner at `at`.
fn draw_popup(c: &mut dyn Canvas, font: &Font, at: Point) {
    let rows: [(&str, &str, u8); 6] = [
        ("Cut", "Ctrl+X", 0),
        ("Copy", "Ctrl+C", 1),
        ("Paste", "Ctrl+V", 2),
        ("", "", 3),
        ("Select All", "Ctrl+A", 0),
        ("Find...", "Ctrl+F", 0),
    ];
    let (w, rh) = (164, 24);
    let h = rows
        .iter()
        .map(|r| if r.2 == 3 { 9 } else { rh })
        .sum::<i32>()
        + 8;
    let r = Rect::bounds(at.x, at.y, w, h);
    // A soft shadow.
    for (i, a) in [(3, 0.10), (2, 0.16), (1, 0.22)] {
        c.fill_rect(
            r.offset(i, i),
            ccl::graphics::blend_colors(Color::FORM, Color::BLACK, a),
        );
    }
    c.fill_rect(r, Color::System(SystemColor::Menu));
    c.frame_rect(r, Color::System(SystemColor::BtnShadow));
    let mut y = r.top + 4;
    for (text, key, kind) in rows {
        if kind == 3 {
            c.line(
                Point::new(r.left + 8, y + 4),
                Point::new(r.right - 8, y + 4),
                Color::System(SystemColor::BtnShadow),
                PenStyle::Solid,
            );
            y += 9;
            continue;
        }
        let ir = Rect::new(r.left + 4, y, r.right - 4, y + rh);
        let fg = match kind {
            1 => {
                c.fill_rect(ir, Color::System(SystemColor::MenuHighlight));
                Color::System(SystemColor::MenuText)
            }
            2 => Color::GRAY_TEXT,
            _ => Color::System(SystemColor::MenuText),
        };
        c.text_rect(
            Rect::new(ir.left + 24, ir.top, ir.right, ir.bottom),
            text,
            font,
            fg,
            Alignment::LeftJustify,
            TextLayout::Center,
        );
        let kc = if kind == 2 {
            Color::GRAY_TEXT
        } else {
            ccl::graphics::blend_colors(
                Color::System(SystemColor::MenuText),
                Color::System(SystemColor::Menu),
                0.4,
            )
        };
        c.text_rect(
            Rect::new(ir.left, ir.top, ir.right - 10, ir.bottom),
            key,
            font,
            kc,
            Alignment::RightJustify,
            TextLayout::Center,
        );
        y += rh;
    }
}

// ---------------------------------------------------------------------------
// The preview control
// ---------------------------------------------------------------------------

/// Which palette the preview shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    /// Light: the style itself when it is light, else its derived light
    /// counterpart.
    Light,
    Dark,
}

/// The preview: the scene painted with a style at a zoom, centered on a
/// neutral backdrop.  Sized to the scene at its zoom (put it in a scroll
/// box).
pub struct StylePreview {
    pub ctl: ControlBase,
    scene: PreviewScene,
    style: Style,
    /// The style as shown (the variant).
    shown: Style,
    variant: Variant,
    zoom: f64,
}

impl std::fmt::Debug for StylePreview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StylePreview")
            .field("style", &self.style.name)
            .field("zoom", &self.zoom)
            .finish()
    }
}

impl Default for StylePreview {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(SCENE.cx + 2 * MARGIN, SCENE.cy + 2 * MARGIN);
        ctl.tab_stop = false;
        let style = Style::new("Preview", false);
        StylePreview {
            ctl,
            scene: PreviewScene::new(),
            shown: style.clone(),
            style,
            variant: Variant::Light,
            zoom: 1.0,
        }
    }
}

/// The backdrop around the scene.
pub const MARGIN: i32 = 16;

impl StylePreview {
    /// Shows `style` (in the current variant).
    pub fn set_style(&mut self, style: &Style) {
        if *style == self.style {
            return;
        }
        self.style = style.clone();
        self.update_shown();
    }
    pub fn variant(&self) -> Variant {
        self.variant
    }
    pub fn set_variant(&mut self, v: Variant) {
        if v != self.variant {
            self.variant = v;
            self.update_shown();
        }
    }
    /// Whether the variant shown is derived (the style is of the other
    /// kind).
    pub fn shows_counterpart(&self) -> bool {
        self.style.dark != (self.variant == Variant::Dark)
    }
    /// The style as shown.
    pub fn shown(&self) -> &Style {
        &self.shown
    }
    fn update_shown(&mut self) {
        self.shown = if self.shows_counterpart() {
            ccl::styles::design::counterpart(&self.style)
        } else {
            self.style.clone()
        };
        self.ctl.invalidate();
    }
    pub fn zoom(&self) -> f64 {
        self.zoom
    }
    /// 1.0, 1.5, 2.0...; the control takes the scene's size at it.
    pub fn set_zoom(&mut self, z: f64) {
        self.zoom = z.clamp(0.5, 3.0);
        let (w, h) = self.size_at_zoom();
        self.ctl.set_size(w, h);
        self.ctl.invalidate();
    }
    /// The control's size at the zoom.
    pub fn size_at_zoom(&self) -> (i32, i32) {
        (
            (f64::from(SCENE.cx) * self.zoom).round() as i32 + 2 * MARGIN,
            (f64::from(SCENE.cy) * self.zoom).round() as i32 + 2 * MARGIN,
        )
    }
    pub fn scene(&self) -> &PreviewScene {
        &self.scene
    }
}

ccl::impl_component!(StylePreview, class = "StylePreview", control = ctl);
ccl::published! { impl StylePreview { @base ctl; } }
impl Component for StylePreview {}

impl Control for StylePreview {
    fn accepts_children(&self) -> bool {
        false
    }
    fn paint(&self, c: &mut dyn Canvas, _info: &PaintInfo) {
        let w = self.ctl.width();
        let h = self.ctl.height();
        // A neutral backdrop (the IDE's), the scene with a frame.
        c.fill_rect(
            Rect::new(0, 0, w, h),
            Color::System(SystemColor::AppWorkSpace),
        );
        let (sw, sh) = (
            (f64::from(SCENE.cx) * self.zoom).round() as i32,
            (f64::from(SCENE.cy) * self.zoom).round() as i32,
        );
        let x = ((w - sw) / 2).max(MARGIN);
        let frame = Rect::bounds(x - 1, MARGIN - 1, sw + 2, sh + 2);
        c.frame_rect(frame, Color::System(SystemColor::BtnShadow));
        let o = c.set_origin(Point::new(c.origin().x + x, c.origin().y + MARGIN));
        let clip = c.set_clip(Some(Rect::new(0, 0, sw, sh)));
        {
            let mut sc = ScaledCanvas::new(c, self.zoom);
            self.scene.paint(&mut sc, &self.shown);
            sc.finish();
        }
        c.set_clip(clip);
        c.set_origin(o);
    }
}
