//! Drawing: the `TCanvas` abstraction.
//!
//! LCL's canvas is a thin layer over an emulated Win32 GDI (`HDC`, pens,
//! brushes, `SelectObject`).  CCL keeps only what controls actually need and
//! expresses it as a trait, so a widgetset can back it with anything from a
//! GPU surface to a character grid.
//!
//! The trait has a few primitives (rectangles, lines, text, images, filled
//! paths).  `TCanvas`'s stateful API (`Pen`, `Brush`, `MoveTo`/`LineTo`,
//! `RoundRect`, `Arc`, `Pie`, `PolyBezier`, `TextRect`, `GradientFill`, ...)
//! is [`Painter`], built on those primitives, so it costs nothing to a
//! program that does not draw with it.

use std::sync::Arc;

use crate::types::{Alignment, Color, EnumValue, Font, Point, Rect, Size, TextLayout};

/// Pen styles (`TPenStyle`), reduced to the useful subset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PenStyle {
    Solid,
    Dash,
    Dot,
    Clear,
}

crate::ccl_enum! {
    /// `TPenStyle`: the full set, for [`Pen::style`].
    pub enum PenPattern {
        Solid => "psSolid",
        Dash => "psDash",
        Dot => "psDot",
        DashDot => "psDashDot",
        DashDotDot => "psDashDotDot",
        Clear => "psClear",
        InsideFrame => "psInsideFrame",
    }
}

crate::ccl_enum! {
    /// `TPenEndCap`.
    pub enum PenEndCap {
        Round => "pecRound",
        Square => "pecSquare",
        Flat => "pecFlat",
    }
}

crate::ccl_enum! {
    /// `TPenJoinStyle`.
    pub enum PenJoinStyle {
        Round => "pjsRound",
        Bevel => "pjsBevel",
        Miter => "pjsMiter",
    }
}

crate::ccl_enum! {
    /// `TBrushStyle`.
    pub enum BrushStyle {
        Solid => "bsSolid",
        Clear => "bsClear",
        Horizontal => "bsHorizontal",
        Vertical => "bsVertical",
        FDiagonal => "bsFDiagonal",
        BDiagonal => "bsBDiagonal",
        Cross => "bsCross",
        DiagCross => "bsDiagCross",
    }
}

crate::ccl_enum! {
    /// `TFillMode`: how overlapping parts of a polygon fill.
    pub enum FillRule {
        EvenOdd => "fmAlternate",
        NonZero => "fmWinding",
    }
}

crate::ccl_enum! {
    /// `TGradientDirection` (plus a radial gradient).
    pub enum GradientDirection {
        Vertical => "gdVertical",
        Horizontal => "gdHorizontal",
        Radial => "gdRadial",
    }
}

crate::ccl_enum! {
    /// How an image is resampled when stretched (`TResamplingMode`).
    pub enum ImageFilter {
        Nearest => "rmNearest",
        Bilinear => "rmBilinear",
        Box => "rmBox",
    }
}

impl PenPattern {
    /// The on/off lengths of one period, in pen widths (`None`: solid).
    pub fn dashes(self) -> Option<&'static [f64]> {
        match self {
            PenPattern::Dash => Some(&[3.0, 1.0]),
            PenPattern::Dot => Some(&[1.0, 1.0]),
            PenPattern::DashDot => Some(&[3.0, 1.0, 1.0, 1.0]),
            PenPattern::DashDotDot => Some(&[3.0, 1.0, 1.0, 1.0, 1.0, 1.0]),
            _ => None,
        }
    }
}

/// `TPen`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pen {
    pub color: Color,
    pub width: i32,
    pub style: PenPattern,
    pub end_cap: PenEndCap,
    pub join_style: PenJoinStyle,
}

impl Default for Pen {
    fn default() -> Self {
        Pen {
            color: Color::BLACK,
            width: 1,
            style: PenPattern::Solid,
            end_cap: PenEndCap::Round,
            join_style: PenJoinStyle::Round,
        }
    }
}

impl Pen {
    pub fn new(color: Color, width: i32) -> Self {
        Pen {
            color,
            width,
            ..Pen::default()
        }
    }
    /// Draws nothing (`psClear` or no width).
    pub fn is_clear(&self) -> bool {
        self.style == PenPattern::Clear || self.width <= 0 || self.color == Color::NONE
    }
}

crate::published! {
    impl Pen {
        Color: Color (color);
        Width: Int (width);
        Style: Ident (style);
        EndCap: Ident (end_cap);
        JoinStyle: Ident (join_style);
    }
}

/// `TBrush`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Brush {
    pub color: Color,
    pub style: BrushStyle,
}

impl Default for Brush {
    fn default() -> Self {
        Brush {
            color: Color::WHITE,
            style: BrushStyle::Solid,
        }
    }
}

impl Brush {
    pub fn new(color: Color) -> Self {
        Brush {
            color,
            style: BrushStyle::Solid,
        }
    }
    /// A brush that fills nothing (`bsClear`).
    pub fn clear() -> Self {
        Brush {
            color: Color::WHITE,
            style: BrushStyle::Clear,
        }
    }
    pub fn is_clear(&self) -> bool {
        self.style == BrushStyle::Clear || self.color == Color::NONE
    }
}

crate::published! {
    impl Brush {
        Color: Color (color);
        Style: Ident (style);
    }
}

/// A point with fractional coordinates.  Paths use pixel-edge coordinates:
/// pixel `(x, y)` covers `[x, x + 1) x [y, y + 1)`, its center is
/// `(x + 0.5, y + 0.5)`.
pub type PointF = (f64, f64);

/// `TTextStyle`/`TTextFormat`: how [`draw_text`] lays out text in a
/// rectangle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextStyle {
    pub alignment: Alignment,
    pub layout: TextLayout,
    /// Line breaks are shown as spaces.
    pub single_line: bool,
    /// `WordBreak`: lines wider than the rectangle wrap at spaces.
    pub word_break: bool,
    /// Drawing is clipped to the rectangle.
    pub clipping: bool,
    /// `&x` underlines `x` (`&&` is `&`).
    pub show_prefix: bool,
    /// A line too wide ends in `...`.
    pub end_ellipsis: bool,
    /// A path too wide keeps its file name: `C:\...\file.txt`.
    pub path_ellipsis: bool,
    /// Tabs become spaces up to the next multiple of 8 characters.
    pub expand_tabs: bool,
}

impl Default for TextStyle {
    fn default() -> Self {
        TextStyle {
            alignment: Alignment::LeftJustify,
            layout: TextLayout::Top,
            single_line: false,
            word_break: false,
            clipping: true,
            show_prefix: false,
            end_ellipsis: false,
            path_ellipsis: false,
            expand_tabs: false,
        }
    }
}

/// `GetTextMetrics`: the vertical metrics of a font.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FontMetrics {
    /// Line height (ascent + descent).
    pub height: i32,
    /// From the top of the line to the baseline.
    pub ascent: i32,
    /// From the baseline to the bottom of the line.
    pub descent: i32,
    /// `tmInternalLeading`: room for accents inside `ascent`.
    pub internal_leading: i32,
    /// `tmAveCharWidth`.
    pub average_char_width: i32,
}

/// Measures text; implemented by canvases and by widgetsets (for auto-size
/// without a paint context).
pub trait TextMetrics {
    /// `TextExtent`: the size of a single line of `text` in `font`.
    fn text_extent(&self, text: &str, font: &Font) -> Size;
    fn text_height(&self, font: &Font) -> i32 {
        self.text_extent("Wg", font).cy
    }
    fn text_width(&self, text: &str, font: &Font) -> i32 {
        self.text_extent(text, font).cx
    }
    /// The character cell of a fixed-grid device (the text widgetset and
    /// headless metrics); `None` for pixel devices.  Row-based controls use
    /// it so that one row is one cell.
    fn character_cell(&self) -> Option<Size> {
        None
    }
    /// A character grid whose controls may lay out in whole cells (rows a cell high, widths in cells) and draw shapes
    /// in them: the terminal widgetset.
    fn whole_cells(&self) -> bool {
        false
    }
    /// `GetTextMetrics`.  The default estimates the baseline at four fifths
    /// of the line.
    fn font_metrics(&self, font: &Font) -> FontMetrics {
        let ext = self.text_extent("x", font);
        let h = self.text_height(font);
        let ascent = (h * 4 + 2) / 5;
        FontMetrics {
            height: h,
            ascent,
            descent: h - ascent,
            internal_leading: h / 8,
            average_char_width: ext.cx,
        }
    }
}

/// `TCanvas`.  Coordinates are in the control's client space.
pub trait Canvas: TextMetrics {
    /// Paints `color` behind what is already drawn in `r`, keeping the text (readable on it): a selection tint on
    /// a character-grid canvas.  Nothing on a pixel canvas (an overlay there is a frame and handles).
    fn tint_cells(&mut self, _r: Rect, _color: Color) {}
    /// How much a framed control should inset its content so that text does
    /// not touch the frame: frame plus padding.  A character-grid canvas
    /// returns one cell.
    fn frame_thickness(&self) -> Size {
        Size::new(2, 2)
    }
    /// Called by the tree painter ([`crate::bitmap::paint_to`]) after control `id` painted itself and before its
    /// children do; `bounds` is the control in this canvas's coordinates.  Only the terminal canvas uses it (it
    /// draws hover, pressed and cell forms over what the control painted).
    fn control_painted(
        &mut self,
        _app: &crate::app::App,
        _id: crate::component::ComponentId,
        _bounds: Rect,
    ) {
    }
    /// A character grid that can still raster shapes (half blocks, box drawing, braille): a control that has a text
    /// form for the grid may paint its pixel form instead.
    fn raster_cells(&self) -> bool {
        false
    }
    /// The DPI this canvas draws at (`Canvas.PixelsPerInch`); coordinates
    /// stay logical (96 PPI), so it only matters for choosing among images
    /// made for several sizes ([`crate::imglist::ImageList::image_for_ppi`]).
    fn pixels_per_inch(&self) -> i32 {
        crate::dpi::DEFAULT_PPI
    }
    fn fill_rect(&mut self, r: Rect, color: Color);
    /// A one pixel frame just inside `r`.
    fn frame_rect(&mut self, r: Rect, color: Color);
    fn line(&mut self, from: Point, to: Point, color: Color, style: PenStyle);
    /// Draws a single line of text with its top-left corner at `pos`.
    fn text_out(&mut self, pos: Point, text: &str, font: &Font, color: Color);
    /// Whether later text forms the font's ligatures (`->`); only widgetsets that shape text honor it (GTK/Pango).
    fn set_ligatures(&mut self, _on: bool) {}
    /// `Frame3D`: raised or lowered bevel of `width` pixels inside `r`.
    fn frame_3d(&mut self, r: Rect, raised: bool, width: i32) {
        let (light, dark) = if raised {
            (
                Color::System(crate::types::SystemColor::BtnHighlight),
                Color::System(crate::types::SystemColor::BtnShadow),
            )
        } else {
            (
                Color::System(crate::types::SystemColor::BtnShadow),
                Color::System(crate::types::SystemColor::BtnHighlight),
            )
        };
        let mut r = r;
        for _ in 0..width.max(1) {
            self.line(
                Point::new(r.left, r.bottom - 1),
                Point::new(r.left, r.top),
                light,
                PenStyle::Solid,
            );
            self.line(
                Point::new(r.left, r.top),
                Point::new(r.right - 1, r.top),
                light,
                PenStyle::Solid,
            );
            self.line(
                Point::new(r.right - 1, r.top),
                Point::new(r.right - 1, r.bottom - 1),
                dark,
                PenStyle::Solid,
            );
            self.line(
                Point::new(r.right - 1, r.bottom - 1),
                Point::new(r.left, r.bottom - 1),
                dark,
                PenStyle::Solid,
            );
            r = r.inflate(-1, -1);
        }
    }
    /// `DrawText`-style aligned text inside `r`.
    fn text_rect(
        &mut self,
        r: Rect,
        text: &str,
        font: &Font,
        color: Color,
        halign: Alignment,
        valign: TextLayout,
    ) {
        let ext = self.text_extent(text, font);
        let x = match halign {
            Alignment::LeftJustify => r.left,
            Alignment::RightJustify => r.right - ext.cx,
            Alignment::Center => r.left + (r.width() - ext.cx) / 2,
        };
        let y = match valign {
            TextLayout::Top => r.top,
            TextLayout::Bottom => r.bottom - ext.cy,
            TextLayout::Center => r.top + (r.height() - ext.cy) / 2,
        };
        self.text_out(Point::new(x, y), text, font, color);
    }
    /// Restricts subsequent drawing to `r` (relative to the origin), or
    /// lifts the restriction, returning the previous clip rectangle in the
    /// current origin's space (so saving and restoring one round-trips).
    fn set_clip(&mut self, r: Option<Rect>) -> Option<Rect>;
    /// A limit (in the surface's space, not the origin's) that every later `set_clip` is kept inside of, so a
    /// control that sets its own clip cannot paint outside what its parents show (the tree painter sets it for
    /// each control); returns the previous limit.  Canvases that do not keep one ignore it.
    fn set_clip_limit(&mut self, _limit: Option<Rect>) -> Option<Rect> {
        None
    }
    /// Translates the origin by `offset`, returning the previous origin.
    fn set_origin(&mut self, origin: Point) -> Point;
    fn origin(&self) -> Point;
    /// The part that will be seen (relative to the origin), when the
    /// canvas knows it: what the window system asked to repaint, within
    /// the clip.  Painters of many small things can skip the rest.
    fn visible_rect(&self) -> Option<Rect> {
        None
    }
    /// A dot of `color` at every multiple of `step` inside `area` (the
    /// designer's grid), from `step` on, over an area already filled with
    /// `back`.  Canvases that can tile a pattern override it: a form has
    /// thousands of dots.
    fn dot_grid(&mut self, area: Rect, step: Size, color: Color, back: Color) {
        let _ = back;
        if step.cx <= 0 || step.cy <= 0 {
            return;
        }
        let vis = self.visible_rect().map_or(area, |v| v.intersect(&area));
        let first = |from: i32, step: i32| {
            if from <= step {
                step
            } else {
                (from + step - 1) / step * step
            }
        };
        let mut y = first(vis.top, step.cy);
        while y < vis.bottom {
            let mut x = first(vis.left, step.cx);
            while x < vis.right {
                self.fill_rect(Rect::bounds(x, y, 1, 1), color);
                x += step.cx;
            }
            y += step.cy;
        }
    }
    /// Connected line segments through `pts`.
    fn polyline(&mut self, pts: &[Point], color: Color, style: PenStyle) {
        for w in pts.windows(2) {
            self.line(w[0], w[1], color, style);
        }
    }
    /// A one pixel line through `pts` in pixel-edge coordinates (a curve:
    /// an arc, an ellipse's outline), which canvases that smooth edges
    /// draw between pixels.  The default rounds it to whole pixels for
    /// [`Canvas::polyline`].
    fn polyline_f(&mut self, pts: &[PointF], color: Color, style: PenStyle) {
        let ip: Vec<Point> = pts
            .iter()
            .map(|p| Point::new(p.0.floor() as i32, p.1.floor() as i32))
            .collect();
        self.polyline(&ip, color, style);
    }
    /// A filled polygon (even-odd), by scan lines.
    fn fill_polygon(&mut self, pts: &[Point], color: Color) {
        if pts.len() < 3 {
            return;
        }
        let (top, bottom) = (
            pts.iter().map(|p| p.y).min().unwrap(),
            pts.iter().map(|p| p.y).max().unwrap(),
        );
        let vis = self.visible_rect();
        let (top, bottom) = match vis {
            Some(v) => (top.max(v.top), bottom.min(v.bottom)),
            None => (top, bottom),
        };
        let mut xs: Vec<i32> = Vec::new();
        for y in top..bottom {
            let fy = y as f64 + 0.5;
            xs.clear();
            for i in 0..pts.len() {
                let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                let (ya, yb) = (a.y as f64, b.y as f64);
                if (ya <= fy && yb > fy) || (yb <= fy && ya > fy) {
                    xs.push(
                        (a.x as f64 + (fy - ya) * (b.x - a.x) as f64 / (yb - ya)).round() as i32,
                    );
                }
            }
            xs.sort_unstable();
            for pair in xs.chunks(2) {
                if let [x0, x1] = pair
                    && x1 > x0
                {
                    self.fill_rect(Rect::new(*x0, y, *x1, y + 1), color);
                }
            }
        }
    }
    /// A filled ellipse inside `r`.
    fn fill_ellipse(&mut self, r: Rect, color: Color) {
        let (cx, cy) = (
            (r.left + r.right) as f64 / 2.0,
            (r.top + r.bottom) as f64 / 2.0,
        );
        let (rx, ry) = (r.width() as f64 / 2.0, r.height() as f64 / 2.0);
        if rx <= 0.0 || ry <= 0.0 {
            return;
        }
        for y in r.top..r.bottom {
            let dy = (y as f64 + 0.5 - cy) / ry;
            let dx = (1.0 - dy * dy).max(0.0).sqrt() * rx;
            self.fill_rect(
                Rect::new((cx - dx).round() as i32, y, (cx + dx).round() as i32, y + 1),
                color,
            );
        }
    }
    /// An ellipse's outline inside `r`.
    fn ellipse(&mut self, r: Rect, color: Color) {
        let (cx, cy) = (
            (r.left + r.right) as f64 / 2.0,
            (r.top + r.bottom) as f64 / 2.0,
        );
        let (rx, ry) = (r.width() as f64 / 2.0 - 0.5, r.height() as f64 / 2.0 - 0.5);
        let n = ((rx + ry) * 2.0).max(12.0) as usize;
        let pts: Vec<Point> = (0..=n)
            .map(|i| {
                let a = i as f64 / n as f64 * std::f64::consts::TAU;
                Point::new(
                    (cx + rx * a.cos()).round() as i32,
                    (cy + ry * a.sin()).round() as i32,
                )
            })
            .collect();
        self.polyline(&pts, color, PenStyle::Solid);
    }
    /// Draws `img` with its top-left corner at `pos`.  Canvases that can
    /// blend draw it with its alpha channel; the default draws runs of
    /// equal pixels with `fill_rect`, pixels with an alpha below 128 being
    /// transparent.
    fn draw_image(&mut self, pos: Point, img: &Image) {
        for y in 0..img.height {
            let mut x = 0;
            while x < img.width {
                let px = img.pixel(x, y);
                if px >> 24 < 128 {
                    x += 1;
                    continue;
                }
                let mut end = x + 1;
                while end < img.width && img.pixel(end, y) == px {
                    end += 1;
                }
                let color = Color::Rgb((px >> 16) as u8, (px >> 8) as u8, px as u8);
                self.fill_rect(
                    Rect::new(pos.x + x, pos.y + y, pos.x + end, pos.y + y + 1),
                    color,
                );
                x = end;
            }
        }
    }
    /// Fills a path of closed contours (pixel-edge coordinates relative to
    /// the origin, see [`PointF`]).  The default fills the pixels whose
    /// centers are inside with `fill_rect`, a row at a time.
    fn fill_path(&mut self, path: &[Vec<PointF>], color: Color, rule: FillRule) {
        for (y, a, b) in path_spans(path, rule, self.visible_rect()) {
            self.fill_rect(Rect::new(a, y, b, y + 1), color);
        }
    }
    /// `AntialiasingMode`: smooth edges for paths drawn from now on, where
    /// the canvas can.  Returns the previous setting.
    fn set_antialias(&mut self, on: bool) -> bool {
        let _ = on;
        false
    }
    /// `Pixels[x, y]`, where the canvas can read back (`None` otherwise).
    fn pixel(&self, p: Point) -> Option<Color> {
        let _ = p;
        None
    }
    /// `Pixels[x, y] := color`.
    fn set_pixel(&mut self, p: Point, color: Color) {
        self.fill_rect(Rect::bounds(p.x, p.y, 1, 1), color);
    }
    /// Underlines `width` pixels of the text line drawn at `from` (an accelerator character) on a
    /// character grid, where a drawn line would hide the text.  Pixel canvases draw a line instead and
    /// ignore this.
    fn underline_span(&mut self, from: Point, width: i32) {
        let _ = (from, width);
    }
    /// `StretchDraw` / `Draw(x, y, g, Opacity)`: the part `src` of `img`
    /// scaled into `dest` with `filter`, `opacity` (255: opaque) times its
    /// own alpha.
    fn draw_image_ex(
        &mut self,
        dest: Rect,
        img: &Image,
        src: Rect,
        opacity: u8,
        filter: ImageFilter,
    ) {
        match prepare_image(dest.size(), img, src, opacity, filter) {
            Some(i) => self.draw_image(dest.top_left(), &i),
            None => self.draw_image(dest.top_left(), img),
        }
    }
    /// Text rotated by `angle` tenths of a degree counter-clockwise about
    /// `pos` (`Font.Orientation`).  Canvases that cannot rotate draw it
    /// level.
    fn text_out_rotated(&mut self, pos: Point, text: &str, font: &Font, color: Color, angle: i32) {
        let _ = angle;
        self.text_out(pos, text, font, color);
    }
    /// Restricts drawing to `rgn` (relative to the origin), or lifts the
    /// restriction.  The default clips to the region's bounds.
    fn set_clip_region(&mut self, rgn: Option<&Region>) {
        self.set_clip(rgn.map(|r| r.bounds()));
    }
}

/// The part `src` of `img` resized to `size`, with `opacity` applied;
/// `None` when that is `img` itself.
pub fn prepare_image(
    size: Size,
    img: &Image,
    src: Rect,
    opacity: u8,
    filter: ImageFilter,
) -> Option<Image> {
    let full = src == Rect::new(0, 0, img.width, img.height);
    if full && size == img.size() && opacity == 255 {
        return None;
    }
    let mut out = if full && size == img.size() {
        img.clone()
    } else {
        resample(img, src, size.cx, size.cy, filter)
    };
    if opacity < 255 {
        out.multiply_alpha(opacity);
    }
    Some(out)
}

/// Clip helpers in the origin-independent form every canvas supports.
fn current_clip(c: &mut dyn Canvas) -> Option<Rect> {
    let o = c.set_origin(Point::default());
    let clip = c.set_clip(None);
    c.set_clip(clip);
    c.set_origin(o);
    clip
}

/// What [`save_state`] remembers: origin and clip rectangle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CanvasState {
    pub origin: Point,
    /// The clip with origin (0, 0).
    pub clip: Option<Rect>,
}

/// `SaveHandleState`: the canvas's origin and clip.
pub fn save_state(c: &mut dyn Canvas) -> CanvasState {
    CanvasState {
        origin: c.origin(),
        clip: current_clip(c),
    }
}

/// `RestoreHandleState`.
pub fn restore_state(c: &mut dyn Canvas, s: CanvasState) {
    c.set_origin(Point::default());
    c.set_clip(s.clip);
    c.set_origin(s.origin);
}

/// `IntersectClipRect`: narrows the clip to `r` (relative to the origin).
pub fn intersect_clip_rect(c: &mut dyn Canvas, r: Rect) {
    let o = c.set_origin(Point::default());
    let abs = r.offset(o.x, o.y);
    let cur = c.set_clip(None);
    c.set_clip(Some(cur.map_or(abs, |k| k.intersect(&abs))));
    c.set_origin(o);
}

/// `ExcludeClipRect`: takes `r` (relative to the origin) out of the clip,
/// as a region; `area` is the clip to start from when none is set.
pub fn exclude_clip_rect(c: &mut dyn Canvas, r: Rect, area: Rect) {
    let cur = current_clip(c)
        .map(|k| k.offset(-c.origin().x, -c.origin().y))
        .unwrap_or(area);
    let mut rgn = Region::from_rect(cur);
    rgn.subtract_rect(r);
    c.set_clip_region(Some(&rgn));
}

// ---------------------------------------------------------------------------
// Regions (TRegion)
// ---------------------------------------------------------------------------

/// `TRegion`: an area made of rectangles that do not overlap.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Region {
    rects: Vec<Rect>,
}

impl Region {
    pub fn new() -> Self {
        Region::default()
    }
    pub fn from_rect(r: Rect) -> Self {
        let mut g = Region::new();
        g.union_rect(r);
        g
    }
    pub fn rects(&self) -> &[Rect] {
        &self.rects
    }
    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }
    /// The smallest rectangle around the region.
    pub fn bounds(&self) -> Rect {
        self.rects.iter().fold(Rect::default(), |a, r| a.union(r))
    }
    pub fn contains(&self, p: Point) -> bool {
        self.rects.iter().any(|r| r.contains(p))
    }
    /// `r` minus `cut`, as up to four rectangles.
    fn cut(r: Rect, cut: Rect) -> Vec<Rect> {
        let i = r.intersect(&cut);
        if i.is_empty() {
            return vec![r];
        }
        let mut out = Vec::with_capacity(4);
        let mut push = |x: Rect| {
            if !x.is_empty() {
                out.push(x)
            }
        };
        push(Rect::new(r.left, r.top, r.right, i.top));
        push(Rect::new(r.left, i.bottom, r.right, r.bottom));
        push(Rect::new(r.left, i.top, i.left, i.bottom));
        push(Rect::new(i.right, i.top, r.right, i.bottom));
        out
    }
    /// `CombineRgn(RGN_OR)` with a rectangle.
    pub fn union_rect(&mut self, r: Rect) {
        if r.is_empty() {
            return;
        }
        let mut pieces = vec![r];
        for have in &self.rects {
            pieces = pieces
                .into_iter()
                .flat_map(|p| Region::cut(p, *have))
                .collect();
        }
        self.rects.extend(pieces);
    }
    /// `CombineRgn(RGN_DIFF)` with a rectangle.
    pub fn subtract_rect(&mut self, r: Rect) {
        self.rects = std::mem::take(&mut self.rects)
            .into_iter()
            .flat_map(|p| Region::cut(p, r))
            .collect();
    }
    /// `CombineRgn(RGN_AND)` with a rectangle.
    pub fn intersect_rect(&mut self, r: Rect) {
        self.rects = std::mem::take(&mut self.rects)
            .into_iter()
            .map(|p| p.intersect(&r))
            .filter(|p| !p.is_empty())
            .collect();
    }
    pub fn union(&mut self, other: &Region) {
        for r in &other.rects {
            self.union_rect(*r);
        }
    }
    pub fn subtract(&mut self, other: &Region) {
        for r in &other.rects {
            self.subtract_rect(*r);
        }
    }
    pub fn offset(&mut self, dx: i32, dy: i32) {
        for r in &mut self.rects {
            *r = r.offset(dx, dy);
        }
    }
}

// ---------------------------------------------------------------------------
// Geometry: filling and stroking paths
// ---------------------------------------------------------------------------

/// The pixel runs `(y, x0, x1)` (`x1` exclusive) whose centers are inside
/// `path`, rows limited to `bounds` when given.
pub fn path_spans(
    path: &[Vec<PointF>],
    rule: FillRule,
    bounds: Option<Rect>,
) -> Vec<(i32, i32, i32)> {
    let mut out = Vec::new();
    let pts = path.iter().flatten();
    let (mut ymin, mut ymax) = (f64::MAX, f64::MIN);
    for p in pts {
        ymin = ymin.min(p.1);
        ymax = ymax.max(p.1);
    }
    if ymin >= ymax {
        return out;
    }
    let (mut top, mut bottom) = ((ymin - 0.5).ceil() as i32, (ymax - 0.5).ceil() as i32);
    let (mut left, mut right) = (i32::MIN, i32::MAX);
    if let Some(b) = bounds {
        top = top.max(b.top);
        bottom = bottom.min(b.bottom);
        left = b.left;
        right = b.right;
    }
    let mut xs: Vec<(f64, i32)> = Vec::new();
    for y in top..bottom {
        let fy = y as f64 + 0.5;
        crossings(path, fy, &mut xs);
        for (a, b) in inside_runs(&xs, rule) {
            let (x0, x1) = (
                ((a - 0.5).ceil() as i32).max(left),
                ((b - 0.5).ceil() as i32).min(right),
            );
            if x1 > x0 {
                out.push((y, x0, x1));
            }
        }
    }
    out
}

/// How much of each pixel of `area` `path` covers (0 to 255, rows of
/// `area.width()`): `sub` sample rows per pixel row, exact across them.
/// Antialiased filling is this, blended in the fill color.
pub fn path_coverage(path: &[Vec<PointF>], rule: FillRule, area: Rect, sub: u32) -> Vec<u8> {
    let (w, h) = (area.width().max(0) as usize, area.height().max(0) as usize);
    let mut out = vec![0u8; w * h];
    if w == 0 || h == 0 {
        return out;
    }
    let (left, right) = (area.left as f64, area.right as f64);
    let step = 1.0 / sub.max(1) as f64;
    let mut cov = vec![0f32; w];
    let mut xs = Vec::new();
    for (row, y) in (area.top..area.bottom).enumerate() {
        cov.iter_mut().for_each(|v| *v = 0.0);
        for s in 0..sub.max(1) {
            crossings(path, y as f64 + (s as f64 + 0.5) * step, &mut xs);
            for (a, b) in inside_runs(&xs, rule) {
                let (a, b) = (a.max(left), b.min(right));
                if b <= a {
                    continue;
                }
                for px in a.floor() as i32..b.ceil() as i32 {
                    let part = (b.min(px as f64 + 1.0) - a.max(px as f64)).max(0.0);
                    cov[(px - area.left) as usize] += (part * step) as f32;
                }
            }
        }
        for (o, v) in out[row * w..(row + 1) * w].iter_mut().zip(&cov) {
            *o = (v.min(1.0) * 255.0).round() as u8;
        }
    }
    out
}

/// The edges of `path` crossing the row at `fy`: `(x, direction)`, sorted.
pub(crate) fn crossings(path: &[Vec<PointF>], fy: f64, xs: &mut Vec<(f64, i32)>) {
    xs.clear();
    for poly in path {
        let n = poly.len();
        if n < 2 {
            continue;
        }
        for i in 0..n {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            let dir = if a.1 <= fy && b.1 > fy {
                1
            } else if b.1 <= fy && a.1 > fy {
                -1
            } else {
                continue;
            };
            xs.push((a.0 + (fy - a.1) * (b.0 - a.0) / (b.1 - a.1), dir));
        }
    }
    // Insertion sort: a row crosses few edges, and it is small code.
    for i in 1..xs.len() {
        let mut j = i;
        while j > 0 && xs[j - 1].0 > xs[j].0 {
            xs.swap(j - 1, j);
            j -= 1;
        }
    }
}

/// The intervals of sorted `crossings` that are inside under `rule`.
pub(crate) fn inside_runs(xs: &[(f64, i32)], rule: FillRule) -> Vec<(f64, f64)> {
    let inside = |w: i32| {
        if rule == FillRule::EvenOdd {
            w & 1 != 0
        } else {
            w != 0
        }
    };
    let mut out = Vec::new();
    let (mut wind, mut start) = (0, 0.0);
    for &(x, d) in xs {
        let was = inside(wind);
        wind += d;
        let is = inside(wind);
        if !was && is {
            start = x;
        } else if was && !is && x > start {
            out.push((start, x));
        }
    }
    out
}

fn signed_area(p: &[PointF]) -> f64 {
    let n = p.len();
    (0..n)
        .map(|i| p[i].0 * p[(i + 1) % n].1 - p[(i + 1) % n].0 * p[i].1)
        .sum::<f64>()
        / 2.0
}

/// Gives every contour the same direction, so that a nonzero fill of
/// overlapping pieces is their union.
fn oriented(mut p: Vec<PointF>) -> Vec<PointF> {
    if signed_area(&p) < 0.0 {
        p.reverse();
    }
    p
}

/// Points on an ellipse with center `c` and radii `r`, from angle `a0` to
/// `a1` (radians, counter-clockwise with y up, as GDI's arcs).
pub fn arc_points(c: PointF, r: PointF, a0: f64, a1: f64) -> Vec<PointF> {
    let sweep = a1 - a0;
    // About one pixel per segment: smooth when drawn at twice the size.
    let n = ((r.0 + r.1) * sweep.abs() / 2.0).clamp(4.0, 1440.0) as usize;
    (0..=n)
        .map(|i| {
            let a = a0 + sweep * i as f64 / n as f64;
            (c.0 + r.0 * a.cos(), c.1 - r.1 * a.sin())
        })
        .collect()
}

/// A full ellipse inside the box `l, t, r, b`.
pub fn ellipse_path(l: f64, t: f64, r: f64, b: f64) -> Vec<PointF> {
    let mut p = arc_points(
        ((l + r) / 2.0, (t + b) / 2.0),
        ((r - l) / 2.0, (b - t) / 2.0),
        0.0,
        std::f64::consts::TAU,
    );
    p.pop();
    p
}

/// A rectangle with corners rounded by ellipses of radii `rx`, `ry`.
pub fn round_rect_path(l: f64, t: f64, r: f64, b: f64, rx: f64, ry: f64) -> Vec<PointF> {
    let (rx, ry) = (rx.clamp(0.0, (r - l) / 2.0), ry.clamp(0.0, (b - t) / 2.0));
    if rx <= 0.0 || ry <= 0.0 {
        return vec![(l, t), (r, t), (r, b), (l, b)];
    }
    use std::f64::consts::{FRAC_PI_2, PI};
    let mut p = arc_points((r - rx, t + ry), (rx, ry), 0.0, FRAC_PI_2);
    p.extend(arc_points((l + rx, t + ry), (rx, ry), FRAC_PI_2, PI));
    p.extend(arc_points((l + rx, b - ry), (rx, ry), PI, 1.5 * PI));
    p.extend(arc_points((r - rx, b - ry), (rx, ry), 1.5 * PI, 2.0 * PI));
    p
}

/// A cubic Bézier from `p0` to `p3`, flattened.
pub fn bezier_points(p0: PointF, p1: PointF, p2: PointF, p3: PointF) -> Vec<PointF> {
    let d = |a: PointF, b: PointF| ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
    let n = ((d(p0, p1) + d(p1, p2) + d(p2, p3)) / 3.0).clamp(4.0, 256.0) as usize;
    (0..=n)
        .map(|i| {
            let t = i as f64 / n as f64;
            let u = 1.0 - t;
            let (a, b, c, e) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            (
                a * p0.0 + b * p1.0 + c * p2.0 + e * p3.0,
                a * p0.1 + b * p1.1 + c * p2.1 + e * p3.1,
            )
        })
        .collect()
}

/// The pieces of the polyline `pts` that a dashed pen draws (the whole
/// line for a solid one).  `dashes` are lengths in pixels.
pub fn dash_runs(pts: &[PointF], closed: bool, dashes: Option<&[f64]>) -> Vec<Vec<PointF>> {
    if pts.is_empty() {
        return Vec::new();
    }
    let mut all: Vec<PointF> = pts.to_vec();
    if closed && pts.len() > 2 {
        all.push(pts[0]);
    }
    let Some(dashes) = dashes.filter(|d| d.iter().sum::<f64>() > 0.0) else {
        return vec![all];
    };
    let mut out = Vec::new();
    let (mut k, mut left, mut on) = (0, dashes[0], true);
    let mut cur: Vec<PointF> = vec![all[0]];
    for w in all.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        let mut pos = 0.0;
        while len - pos > left {
            pos += left;
            let p = (a.0 + (b.0 - a.0) * pos / len, a.1 + (b.1 - a.1) * pos / len);
            if on {
                cur.push(p);
                out.push(std::mem::take(&mut cur));
            } else {
                cur = vec![p];
            }
            on = !on;
            k = (k + 1) % dashes.len();
            left = dashes[k];
        }
        left -= len - pos;
        if on {
            cur.push(b);
        }
    }
    if on && cur.len() > 1 {
        out.push(cur);
    }
    out
}

/// The outline of `pts` stroked with `pen` (width over 1), as contours to
/// fill with [`FillRule::NonZero`].
pub fn stroke_outline(pts: &[PointF], closed: bool, pen: &Pen) -> Vec<Vec<PointF>> {
    let w = pen.width.max(1) as f64;
    let hw = w / 2.0;
    let mut out = Vec::new();
    let dashes: Option<Vec<f64>> = pen
        .style
        .dashes()
        .map(|d| d.iter().map(|v| v * w).collect());
    let solid_closed = closed && dashes.is_none();
    for run in dash_runs(pts, closed, dashes.as_deref()) {
        let mut run = run;
        run.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9);
        if run.len() == 1 {
            // A dot: a cap on its own.
            if pen.end_cap != PenEndCap::Flat {
                out.push(oriented(square_or_round(run[0], hw, pen.end_cap)));
            }
            continue;
        }
        let n = run.len();
        let dir = |i: usize| {
            let (a, b) = (run[i], run[i + 1]);
            let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
            ((b.0 - a.0) / len, (b.1 - a.1) / len)
        };
        for i in 0..n - 1 {
            let (dx, dy) = dir(i);
            let (nx, ny) = (-dy * hw, dx * hw);
            let (mut a, mut b) = (run[i], run[i + 1]);
            if pen.end_cap == PenEndCap::Square && !solid_closed {
                if i == 0 {
                    a = (a.0 - dx * hw, a.1 - dy * hw);
                }
                if i == n - 2 {
                    b = (b.0 + dx * hw, b.1 + dy * hw);
                }
            }
            out.push(oriented(vec![
                (a.0 + nx, a.1 + ny),
                (b.0 + nx, b.1 + ny),
                (b.0 - nx, b.1 - ny),
                (a.0 - nx, a.1 - ny),
            ]));
        }
        // Joins at the inner vertices, and where a closed outline meets
        // its start.
        let mut joins: Vec<(usize, usize, usize)> = (1..n - 1).map(|i| (i - 1, i, i)).collect();
        if solid_closed {
            joins.push((n - 2, n - 1, 0));
        }
        for (pi, v, ni) in joins {
            let (d1, d2) = (dir(pi), dir(ni));
            let p = run[v];
            match pen.join_style {
                PenJoinStyle::Round => out.push(oriented(square_or_round(p, hw, PenEndCap::Round))),
                style => {
                    let cross = d1.0 * d2.1 - d1.1 * d2.0;
                    if cross.abs() < 1e-9 {
                        continue;
                    }
                    let s = -cross.signum();
                    let n1 = (-d1.1 * hw * s, d1.0 * hw * s);
                    let n2 = (-d2.1 * hw * s, d2.0 * hw * s);
                    let (e1, e2) = ((p.0 + n1.0, p.1 + n1.1), (p.0 + n2.0, p.1 + n2.1));
                    let mut poly = vec![p, e1];
                    if style == PenJoinStyle::Miter {
                        let (mx, my) = (n1.0 + n2.0, n1.1 + n2.1);
                        let ml = (mx * mx + my * my).sqrt();
                        let cos_half = ml / (2.0 * hw);
                        if cos_half > 0.1 {
                            let k = hw / cos_half / ml;
                            poly.push((p.0 + mx * k, p.1 + my * k));
                        }
                    }
                    poly.push(e2);
                    out.push(oriented(poly));
                }
            }
        }
        if !solid_closed && pen.end_cap == PenEndCap::Round {
            out.push(oriented(square_or_round(run[0], hw, PenEndCap::Round)));
            out.push(oriented(square_or_round(run[n - 1], hw, PenEndCap::Round)));
        }
    }
    out
}

fn square_or_round(p: PointF, hw: f64, cap: PenEndCap) -> Vec<PointF> {
    if cap == PenEndCap::Round {
        let mut c = arc_points(p, (hw, hw), 0.0, std::f64::consts::TAU);
        c.pop();
        c
    } else {
        vec![
            (p.0 - hw, p.1 - hw),
            (p.0 + hw, p.1 - hw),
            (p.0 + hw, p.1 + hw),
            (p.0 - hw, p.1 + hw),
        ]
    }
}

// ---------------------------------------------------------------------------
// Painter: TCanvas with Pen, Brush, Font and a pen position
// ---------------------------------------------------------------------------

/// `TCanvas`'s stateful drawing API over any [`Canvas`]:
///
/// ```ignore
/// let mut p = Painter::new(canvas);
/// p.pen = Pen::new(Color::RED, 3);
/// p.brush.style = BrushStyle::Clear;
/// p.move_to(10, 10);
/// p.line_to(100, 40);
/// p.round_rect(Rect::new(10, 50, 110, 100), 16, 16);
/// ```
///
/// Closed figures are filled with `brush` and outlined with `pen`; the
/// outline stays inside the figure's rectangle (`psInsideFrame`).
pub struct Painter<'c> {
    pub canvas: &'c mut dyn Canvas,
    pub pen: Pen,
    pub brush: Brush,
    pub font: Font,
    /// `TextStyle` of [`Painter::text_rect`].
    pub text_style: TextStyle,
    /// `Polygon`'s fill mode.
    pub fill_rule: FillRule,
    pen_pos: Point,
}

impl<'c> Painter<'c> {
    pub fn new(canvas: &'c mut dyn Canvas) -> Self {
        Painter {
            canvas,
            pen: Pen::default(),
            brush: Brush::default(),
            font: Font::default(),
            text_style: TextStyle::default(),
            fill_rule: FillRule::EvenOdd,
            pen_pos: Point::default(),
        }
    }

    /// `PenPos`.
    pub fn pen_pos(&self) -> Point {
        self.pen_pos
    }
    /// `MoveTo`.
    pub fn move_to(&mut self, x: i32, y: i32) {
        self.pen_pos = Point::new(x, y);
    }
    /// `LineTo`: a line from the pen position (its last pixel left out,
    /// as GDI does), which moves there.
    pub fn line_to(&mut self, x: i32, y: i32) {
        let to = Point::new(x, y);
        self.line(self.pen_pos, to);
        self.pen_pos = to;
    }
    /// `Line(p1, p2)`.
    pub fn line(&mut self, from: Point, to: Point) {
        self.polyline(&[from, to]);
    }
    /// `Polyline`.
    pub fn polyline(&mut self, pts: &[Point]) {
        let f: Vec<PointF> = pts.iter().map(|p| centre(*p)).collect();
        self.stroke(&f, false, pts);
    }
    /// `Polygon`: filled with the brush by `fill_rule`, outlined with the
    /// pen.
    pub fn polygon(&mut self, pts: &[Point]) {
        if pts.len() < 2 {
            return;
        }
        let edges: Vec<PointF> = pts.iter().map(|p| (p.x as f64, p.y as f64)).collect();
        self.fill_with_brush(&[edges], self.fill_rule);
        let mut closed: Vec<Point> = pts.to_vec();
        closed.push(pts[0]);
        let f: Vec<PointF> = pts.iter().map(|p| centre(*p)).collect();
        self.stroke(&f, true, &closed);
    }
    /// `PolyBezier`: `1 + 3n` points, each segment from the last point
    /// through two control points.
    pub fn poly_bezier(&mut self, pts: &[Point]) {
        let f = bezier_polyline(pts);
        self.stroke(&f, false, &[]);
    }
    /// `PolyBezierTo`: from the pen position through `3n` points.
    pub fn poly_bezier_to(&mut self, pts: &[Point]) {
        let mut all = vec![self.pen_pos];
        all.extend_from_slice(pts);
        self.poly_bezier(&all);
        if let Some(last) = pts.last() {
            self.pen_pos = *last;
        }
    }
    /// `Rectangle`.
    pub fn rectangle(&mut self, r: Rect) {
        let (l, t, rr, b) = (r.left as f64, r.top as f64, r.right as f64, r.bottom as f64);
        self.fill_with_brush(&[vec![(l, t), (rr, t), (rr, b), (l, b)]], FillRule::NonZero);
        if self.pen.is_clear() {
            return;
        }
        if self.pen.width <= 1 && self.pen.style.dashes().is_none() {
            self.canvas.frame_rect(r, self.pen.color);
            return;
        }
        let h = self.pen.width.max(1) as f64 / 2.0;
        let path = vec![
            (l + h, t + h),
            (rr - h, t + h),
            (rr - h, b - h),
            (l + h, b - h),
        ];
        let ints = [
            Point::new(r.left, r.top),
            Point::new(r.right - 1, r.top),
            Point::new(r.right - 1, r.bottom - 1),
            Point::new(r.left, r.bottom - 1),
            Point::new(r.left, r.top),
        ];
        self.stroke(&path, true, &ints);
    }
    /// `FillRect`: `r` in the brush.
    pub fn fill_rect(&mut self, r: Rect) {
        let (l, t, rr, b) = (r.left as f64, r.top as f64, r.right as f64, r.bottom as f64);
        self.fill_with_brush(&[vec![(l, t), (rr, t), (rr, b), (l, b)]], FillRule::NonZero);
    }
    /// `FrameRect`: a one pixel frame in the brush color.
    pub fn frame_rect(&mut self, r: Rect) {
        self.canvas.frame_rect(r, self.brush.color);
    }
    /// `RoundRect`: corners rounded by ellipses `rx` x `ry` (their
    /// diameters, as in GDI).
    pub fn round_rect(&mut self, r: Rect, rx: i32, ry: i32) {
        let (l, t, rr, b) = (r.left as f64, r.top as f64, r.right as f64, r.bottom as f64);
        let (rx, ry) = (rx as f64 / 2.0, ry as f64 / 2.0);
        self.fill_with_brush(&[round_rect_path(l, t, rr, b, rx, ry)], FillRule::NonZero);
        let h = self.pen.width.max(1) as f64 / 2.0;
        let path = round_rect_path(
            l + h,
            t + h,
            rr - h,
            b - h,
            (rx - h).max(0.0),
            (ry - h).max(0.0),
        );
        self.stroke(&path, true, &[]);
    }
    /// `Ellipse`.
    pub fn ellipse(&mut self, r: Rect) {
        let (l, t, rr, b) = (r.left as f64, r.top as f64, r.right as f64, r.bottom as f64);
        self.fill_with_brush(&[ellipse_path(l, t, rr, b)], FillRule::NonZero);
        let h = self.pen.width.max(1) as f64 / 2.0;
        self.stroke(&ellipse_path(l + h, t + h, rr - h, b - h), true, &[]);
    }
    /// The angles (radians) of the radials through `start` and `end` of
    /// the ellipse in `r`, counter-clockwise from `start`.
    fn radial_angles(r: Rect, start: Point, end: Point) -> (f64, f64) {
        let (cx, cy) = (
            (r.left + r.right) as f64 / 2.0,
            (r.top + r.bottom) as f64 / 2.0,
        );
        let ang = |p: Point| (cy - p.y as f64).atan2(p.x as f64 - cx);
        let (a0, mut a1) = (ang(start), ang(end));
        if a1 <= a0 {
            a1 += std::f64::consts::TAU;
        }
        (a0, a1)
    }
    fn arc_path(r: Rect, a0: f64, a1: f64, inset: f64) -> Vec<PointF> {
        let (cx, cy) = (
            (r.left + r.right) as f64 / 2.0,
            (r.top + r.bottom) as f64 / 2.0,
        );
        let (rx, ry) = (
            (r.width() as f64 / 2.0 - inset).max(0.0),
            (r.height() as f64 / 2.0 - inset).max(0.0),
        );
        arc_points((cx, cy), (rx, ry), a0, a1)
    }
    /// `Arc`: the part of the ellipse in `r` counter-clockwise from the
    /// radial through `start` to the one through `end`.
    pub fn arc(&mut self, r: Rect, start: Point, end: Point) {
        let (a0, a1) = Self::radial_angles(r, start, end);
        self.arc_angles(r, a0.to_degrees(), (a1 - a0).to_degrees());
    }
    /// An arc from `start` degrees, `sweep` degrees counter-clockwise.
    pub fn arc_angles(&mut self, r: Rect, start: f64, sweep: f64) {
        let h = self.pen.width.max(1) as f64 / 2.0;
        let p = Self::arc_path(r, start.to_radians(), (start + sweep).to_radians(), h);
        self.stroke(&p, false, &[]);
    }
    /// `AngleArc`: a line from the pen position to the start of an arc of
    /// a circle, then the arc; the pen ends at the arc's end.
    pub fn angle_arc(&mut self, x: i32, y: i32, radius: i32, start: f64, sweep: f64) {
        let r = radius as f64;
        let mut p = vec![centre(self.pen_pos)];
        p.extend(arc_points(
            (x as f64 + 0.5, y as f64 + 0.5),
            (r, r),
            start.to_radians(),
            (start + sweep).to_radians(),
        ));
        let last = *p.last().unwrap();
        self.stroke(&p, false, &[]);
        self.pen_pos = Point::new(last.0.floor() as i32, last.1.floor() as i32);
    }
    /// `Chord`: an arc closed by a straight line, filled.
    pub fn chord(&mut self, r: Rect, start: Point, end: Point) {
        let (a0, a1) = Self::radial_angles(r, start, end);
        self.closed_arc(r, a0, a1, false);
    }
    /// `Pie`: an arc closed through the center, filled.
    pub fn pie(&mut self, r: Rect, start: Point, end: Point) {
        let (a0, a1) = Self::radial_angles(r, start, end);
        self.closed_arc(r, a0, a1, true);
    }
    /// `RadialPie`: a pie from `start` to `start + sweep`, both in 1/16
    /// of a degree.
    pub fn radial_pie(&mut self, r: Rect, start: i32, sweep: i32) {
        let a0 = (start as f64 / 16.0).to_radians();
        self.closed_arc(r, a0, a0 + (sweep as f64 / 16.0).to_radians(), true);
    }
    fn closed_arc(&mut self, r: Rect, a0: f64, a1: f64, pie: bool) {
        let centre = (
            (r.left + r.right) as f64 / 2.0,
            (r.top + r.bottom) as f64 / 2.0,
        );
        let mut fill = Self::arc_path(r, a0, a1, 0.0);
        if pie {
            fill.push(centre);
        }
        self.fill_with_brush(&[fill], FillRule::NonZero);
        let h = self.pen.width.max(1) as f64 / 2.0;
        let mut outline = Self::arc_path(r, a0, a1, h);
        if pie {
            outline.push(centre);
        }
        self.stroke(&outline, true, &[]);
    }
    /// `DrawFocusRect`: a dotted frame.
    pub fn draw_focus_rect(&mut self, r: Rect) {
        draw_focus_rect(self.canvas, r);
    }
    /// `GradientFill`: `r` shaded from `start` to `stop`.
    pub fn gradient_fill(&mut self, r: Rect, start: Color, stop: Color, dir: GradientDirection) {
        gradient_fill(self.canvas, r, start, stop, dir);
    }
    /// `Pixels[x, y]` (`None` where the canvas cannot read back).
    pub fn pixel(&self, x: i32, y: i32) -> Option<Color> {
        self.canvas.pixel(Point::new(x, y))
    }
    pub fn set_pixel(&mut self, x: i32, y: i32, color: Color) {
        self.canvas.set_pixel(Point::new(x, y), color);
    }
    /// `TextOut` in `font` (and its color).  A solid brush fills behind
    /// the text first, as in Delphi; `bsClear` leaves the background.
    pub fn text_out(&mut self, x: i32, y: i32, text: &str) {
        let pos = Point::new(x, y);
        if !self.brush.is_clear() {
            let ext = self.canvas.text_extent(text, &self.font);
            self.canvas
                .fill_rect(Rect::bounds(x, y, ext.cx, ext.cy), self.brush.color);
        }
        let color = text_color(&self.font);
        self.canvas.text_out(pos, text, &self.font, color);
        self.pen_pos = Point::new(x + self.canvas.text_width(text, &self.font), y);
    }
    /// Text rotated by `angle` tenths of a degree (`Font.Orientation`).
    pub fn text_out_rotated(&mut self, x: i32, y: i32, text: &str, angle: i32) {
        let color = text_color(&self.font);
        self.canvas
            .text_out_rotated(Point::new(x, y), text, &self.font, color, angle);
    }
    /// `TextRect(r, text, TextStyle)`: returns the rectangle the text
    /// takes.
    pub fn text_rect(&mut self, r: Rect, text: &str) -> Rect {
        let color = text_color(&self.font);
        draw_text(
            self.canvas,
            r,
            text,
            &self.font,
            color,
            &self.text_style,
            false,
        )
    }
    /// `DrawText(.., DT_CALCRECT)`: the rectangle `text` would take in
    /// `r`, without drawing.
    pub fn calc_text_rect(&mut self, r: Rect, text: &str) -> Rect {
        draw_text(
            self.canvas,
            r,
            text,
            &self.font,
            Color::DEFAULT,
            &self.text_style,
            true,
        )
    }
    pub fn text_extent(&self, text: &str) -> Size {
        self.canvas.text_extent(text, &self.font)
    }
    pub fn text_width(&self, text: &str) -> i32 {
        self.canvas.text_width(text, &self.font)
    }
    pub fn text_height(&self, text: &str) -> i32 {
        self.canvas
            .text_extent(if text.is_empty() { "Wg" } else { text }, &self.font)
            .cy
    }
    /// `GetTextMetrics`.
    pub fn text_metrics(&self) -> FontMetrics {
        self.canvas.font_metrics(&self.font)
    }
    /// `Draw(x, y, image)`.
    pub fn draw(&mut self, x: i32, y: i32, img: &Image) {
        self.canvas.draw_image(Point::new(x, y), img);
    }
    /// `Draw(x, y, image, Opacity)`.
    pub fn draw_opacity(&mut self, x: i32, y: i32, img: &Image, opacity: u8) {
        self.canvas.draw_image_ex(
            Rect::bounds(x, y, img.width, img.height),
            img,
            Rect::new(0, 0, img.width, img.height),
            opacity,
            ImageFilter::Nearest,
        );
    }
    /// `StretchDraw`: `img` scaled into `r`, smoothly.
    pub fn stretch_draw(&mut self, r: Rect, img: &Image) {
        let filter = if r.width() < img.width || r.height() < img.height {
            ImageFilter::Box
        } else {
            ImageFilter::Bilinear
        };
        self.canvas
            .draw_image_ex(r, img, Rect::new(0, 0, img.width, img.height), 255, filter);
    }
    /// `CopyRect`: part `src` of `img` into `dest`.
    pub fn copy_rect(&mut self, dest: Rect, img: &Image, src: Rect) {
        self.canvas
            .draw_image_ex(dest, img, src, 255, ImageFilter::Nearest);
    }
    /// `AntialiasingMode := amOn / amOff`; returns the previous mode.
    pub fn set_antialias(&mut self, on: bool) -> bool {
        self.canvas.set_antialias(on)
    }
    /// `ClipRect` (with origin (0, 0)).
    pub fn save(&mut self) -> CanvasState {
        save_state(self.canvas)
    }
    pub fn restore(&mut self, s: CanvasState) {
        restore_state(self.canvas, s);
    }
    pub fn intersect_clip_rect(&mut self, r: Rect) {
        intersect_clip_rect(self.canvas, r);
    }
    /// `FillRgn`.
    pub fn fill_region(&mut self, rgn: &Region) {
        for r in rgn.rects() {
            self.fill_rect(*r);
        }
    }
    /// `FloodFill` where the canvas can read back pixels: the area of
    /// `x, y`'s color (`surface`) or up to `border` (otherwise) in the
    /// brush color, within `area`.
    pub fn flood_fill(&mut self, x: i32, y: i32, color: Color, surface: bool, area: Rect) {
        let Some(start) = self.canvas.pixel(Point::new(x, y)) else {
            return;
        };
        let fill = self.brush.color;
        let inside = |c: Color| if surface { c == start } else { c != color };
        if !area.contains(Point::new(x, y)) || !inside(start) || (surface && start == fill) {
            return;
        }
        let mut seen = vec![false; (area.width() * area.height()) as usize];
        let mut stack = vec![Point::new(x, y)];
        while let Some(p) = stack.pop() {
            let i = ((p.y - area.top) * area.width() + p.x - area.left) as usize;
            if seen[i] {
                continue;
            }
            seen[i] = true;
            if !self.canvas.pixel(p).is_some_and(inside) {
                continue;
            }
            self.canvas.set_pixel(p, fill);
            for q in [
                p.offset(1, 0),
                p.offset(-1, 0),
                p.offset(0, 1),
                p.offset(0, -1),
            ] {
                if area.contains(q) {
                    stack.push(q);
                }
            }
        }
    }

    /// Fills `path` with the brush (solid or hatched).
    pub fn fill_with_brush(&mut self, path: &[Vec<PointF>], rule: FillRule) {
        if self.brush.is_clear() {
            return;
        }
        if self.brush.style == BrushStyle::Solid {
            self.canvas.fill_path(path, self.brush.color, rule);
            return;
        }
        let style = self.brush.style;
        let hit = |x: i32, y: i32| {
            let h = y.rem_euclid(8) == 0;
            let v = x.rem_euclid(8) == 0;
            let f = (x - y).rem_euclid(8) == 0;
            let b = (x + y).rem_euclid(8) == 0;
            match style {
                BrushStyle::Horizontal => h,
                BrushStyle::Vertical => v,
                BrushStyle::FDiagonal => b,
                BrushStyle::BDiagonal => f,
                BrushStyle::Cross => h || v,
                BrushStyle::DiagCross => f || b,
                _ => true,
            }
        };
        let o = self.canvas.origin();
        for (y, a, b) in path_spans(path, rule, self.canvas.visible_rect()) {
            if matches!(style, BrushStyle::Horizontal | BrushStyle::Cross)
                && (y + o.y).rem_euclid(8) == 0
            {
                self.canvas
                    .fill_rect(Rect::new(a, y, b, y + 1), self.brush.color);
                continue;
            }
            for x in a..b {
                if hit(x + o.x, y + o.y) {
                    self.canvas
                        .fill_rect(Rect::new(x, y, x + 1, y + 1), self.brush.color);
                }
            }
        }
    }

    /// Strokes `path` with the pen.  `ints` is the same line in whole
    /// pixels, drawn with `Canvas::line` for one pixel pens (crisp, and the
    /// native dash patterns); empty to use rounded `path`.
    pub fn stroke(&mut self, path: &[PointF], closed: bool, ints: &[Point]) {
        if self.pen.is_clear() || path.is_empty() {
            return;
        }
        if self.pen.width <= 1 {
            if ints.is_empty()
                && matches!(self.pen.style, PenPattern::Solid | PenPattern::InsideFrame)
            {
                // A curve (or a figure's outline): between pixels where the
                // canvas can.
                let mut pts = path.to_vec();
                if closed {
                    pts.push(path[0]);
                }
                self.canvas
                    .polyline_f(&pts, self.pen.color, PenStyle::Solid);
                return;
            }
            let owned: Vec<Point>;
            let pts = if ints.is_empty() {
                owned = path
                    .iter()
                    .chain(closed.then(|| &path[0]))
                    .map(|p| Point::new(p.0.floor() as i32, p.1.floor() as i32))
                    .collect();
                &owned[..]
            } else {
                ints
            };
            let native = match self.pen.style {
                PenPattern::Dash => Some(PenStyle::Dash),
                PenPattern::Dot => Some(PenStyle::Dot),
                PenPattern::DashDot | PenPattern::DashDotDot => None,
                _ => Some(PenStyle::Solid),
            };
            match native {
                Some(style) => self.canvas.polyline(pts, self.pen.color, style),
                None => {
                    let f: Vec<PointF> = pts.iter().map(|p| (p.x as f64, p.y as f64)).collect();
                    let dashes: Vec<f64> = self
                        .pen
                        .style
                        .dashes()
                        .unwrap_or(&[1.0])
                        .iter()
                        .map(|v| v * 2.0)
                        .collect();
                    for run in dash_runs(&f, false, Some(&dashes)) {
                        let ip: Vec<Point> = run
                            .iter()
                            .map(|p| Point::new(p.0.round() as i32, p.1.round() as i32))
                            .collect();
                        self.canvas.polyline(&ip, self.pen.color, PenStyle::Solid);
                    }
                }
            }
            return;
        }
        let outline = stroke_outline(path, closed, &self.pen);
        self.canvas
            .fill_path(&outline, self.pen.color, FillRule::NonZero);
    }
}

fn centre(p: Point) -> PointF {
    (p.x as f64 + 0.5, p.y as f64 + 0.5)
}

fn bezier_polyline(pts: &[Point]) -> Vec<PointF> {
    let mut out: Vec<PointF> = Vec::new();
    if let Some(first) = pts.first() {
        out.push(centre(*first));
    }
    for seg in pts.windows(4).step_by(3) {
        let mut b = bezier_points(
            centre(seg[0]),
            centre(seg[1]),
            centre(seg[2]),
            centre(seg[3]),
        );
        b.remove(0);
        out.extend(b);
    }
    out
}

fn text_color(font: &Font) -> Color {
    if font.color == Color::DEFAULT {
        Color::WINDOW_TEXT
    } else {
        font.color
    }
}

/// `DrawFocusRect`: a dotted frame inside `r`.
pub fn draw_focus_rect(c: &mut dyn Canvas, r: Rect) {
    if r.is_empty() {
        return;
    }
    let col = Color::WINDOW_TEXT;
    let (l, t, rr, b) = (r.left, r.top, r.right - 1, r.bottom - 1);
    c.line(Point::new(l, t), Point::new(rr + 1, t), col, PenStyle::Dot);
    c.line(Point::new(l, b), Point::new(rr + 1, b), col, PenStyle::Dot);
    c.line(Point::new(l, t + 2), Point::new(l, b), col, PenStyle::Dot);
    c.line(Point::new(rr, t + 2), Point::new(rr, b), col, PenStyle::Dot);
}

/// `GradientFill`: `r` shaded from `start` (top, left or center) to `stop`.
pub fn gradient_fill(
    c: &mut dyn Canvas,
    r: Rect,
    start: Color,
    stop: Color,
    dir: GradientDirection,
) {
    if r.is_empty() {
        return;
    }
    let (s, e) = (start.to_rgb_default(), stop.to_rgb_default());
    let mix = |t: f64| {
        let m = |a: u8, b: u8| {
            (a as f64 + (b as f64 - a as f64) * t)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Color::Rgb(m(s.0, e.0), m(s.1, e.1), m(s.2, e.2))
    };
    match dir {
        GradientDirection::Vertical | GradientDirection::Horizontal => {
            let vertical = dir == GradientDirection::Vertical;
            let n = if vertical { r.height() } else { r.width() };
            let mut i = 0;
            while i < n {
                let col = mix(if n > 1 {
                    i as f64 / (n - 1) as f64
                } else {
                    0.0
                });
                let mut j = i + 1;
                while j < n && mix(j as f64 / (n - 1) as f64) == col {
                    j += 1;
                }
                let band = if vertical {
                    Rect::new(r.left, r.top + i, r.right, r.top + j)
                } else {
                    Rect::new(r.left + i, r.top, r.left + j, r.bottom)
                };
                c.fill_rect(band, col);
                i = j;
            }
        }
        GradientDirection::Radial => {
            let (cx, cy) = (
                (r.left + r.right) as f64 / 2.0,
                (r.top + r.bottom) as f64 / 2.0,
            );
            let (rx, ry) = (r.width() as f64 / 2.0, r.height() as f64 / 2.0);
            let vis = c.visible_rect().map_or(r, |v| v.intersect(&r));
            for y in vis.top..vis.bottom {
                let dy = (y as f64 + 0.5 - cy) / ry;
                let mut x = vis.left;
                let at = |x: i32| {
                    let dx = (x as f64 + 0.5 - cx) / rx;
                    mix((dx * dx + dy * dy).sqrt().min(1.0))
                };
                while x < vis.right {
                    let col = at(x);
                    let mut end = x + 1;
                    while end < vis.right && at(end) == col {
                        end += 1;
                    }
                    c.fill_rect(Rect::new(x, y, end, y + 1), col);
                    x = end;
                }
            }
        }
    }
}

/// One laid-out line: its text and the byte index of the underlined
/// (`&`-prefixed) character in it.
struct TextLine {
    text: String,
    underline: Option<usize>,
}

/// Splits `text` into the lines [`draw_text`] shows in `width`.
fn layout_text(
    text: &str,
    width: i32,
    style: &TextStyle,
    measure: &dyn Fn(&str) -> i32,
) -> Vec<TextLine> {
    // Prefix characters: `&&` is `&`, `&x` underlines `x`.
    let mut plain = String::with_capacity(text.len());
    let mut mark: Option<usize> = None;
    let mut chars = text.chars().peekable();
    let mut col = 0;
    while let Some(ch) = chars.next() {
        match ch {
            '&' if style.show_prefix => {
                if chars.peek() == Some(&'&') {
                    chars.next();
                    plain.push('&');
                } else {
                    if mark.is_none() && chars.peek().is_some() {
                        mark = Some(plain.len());
                    }
                    // Nothing shown: the tab column stays.
                    continue;
                }
            }
            '\t' if style.expand_tabs => {
                let n = 8 - col % 8;
                plain.extend(std::iter::repeat_n(' ', n));
                col += n;
                continue;
            }
            '\r' => continue,
            '\n' if style.single_line => plain.push(' '),
            c => plain.push(c),
        }
        col = if plain.ends_with('\n') { 0 } else { col + 1 };
    }
    // Lines as byte ranges of `plain`.
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    let mut start = 0;
    for (i, c) in plain
        .char_indices()
        .chain(std::iter::once((plain.len(), '\n')))
    {
        if c != '\n' {
            continue;
        }
        if style.word_break && width > 0 && !style.single_line {
            let mut ls = start;
            while ls < i && measure(&plain[ls..i]) > width {
                // The longest run of whole words that fits (at least one).
                let mut cut = None;
                for (j, ch) in plain[ls..i].char_indices() {
                    if ch == ' ' && j > 0 {
                        if measure(&plain[ls..ls + j]) <= width {
                            cut = Some(ls + j);
                        } else {
                            break;
                        }
                    }
                }
                let Some(cut) =
                    cut.or_else(|| plain[ls..i].find(' ').filter(|j| *j > 0).map(|j| ls + j))
                else {
                    break;
                };
                ranges.push((ls, cut));
                ls = cut;
                while ls < i && plain.as_bytes()[ls] == b' ' {
                    ls += 1;
                }
            }
            ranges.push((ls, i));
        } else {
            ranges.push((start, i));
        }
        start = i + 1;
    }
    ranges
        .into_iter()
        .map(|(a, b)| {
            let mut line = plain[a..b].to_string();
            let mut underline = mark.filter(|m| (a..b).contains(m)).map(|m| m - a);
            if (style.end_ellipsis || style.path_ellipsis) && width > 0 && measure(&line) > width {
                underline = None;
                line = ellipsize(&line, width, style.path_ellipsis, measure);
            }
            TextLine {
                text: line,
                underline,
            }
        })
        .collect()
}

/// `line` shortened with `...` to fit `width`: at the end, or (a path)
/// before its last component.
fn ellipsize(line: &str, width: i32, path: bool, measure: &dyn Fn(&str) -> i32) -> String {
    let fit = |s: &str, w: i32| -> usize {
        let ends: Vec<usize> = s.char_indices().map(|(i, c)| i + c.len_utf8()).collect();
        let (mut lo, mut hi) = (0, ends.len());
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if measure(&s[..ends[mid - 1]]) <= w {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        if lo == 0 { 0 } else { ends[lo - 1] }
    };
    if path && let Some(sep) = line.rfind(['\\', '/']) {
        let tail = &line[sep..];
        let room = width - measure("...") - measure(tail);
        if room > 0 {
            let head = &line[..sep];
            return format!("{}...{}", &head[..fit(head, room)], tail);
        }
    }
    let room = width - measure("...");
    format!("{}...", &line[..fit(line, room.max(0))])
}

/// `TextRect` / `DrawText`: `text` laid out in `r` by `style`, drawn in
/// `color` unless `calc_only`.  Returns the rectangle the text takes
/// (`DT_CALCRECT`: same left and top as `r`).
pub fn draw_text(
    c: &mut dyn Canvas,
    r: Rect,
    text: &str,
    font: &Font,
    color: Color,
    style: &TextStyle,
    calc_only: bool,
) -> Rect {
    let lines = {
        let m = &*c;
        layout_text(text, r.width(), style, &|s: &str| m.text_width(s, font))
    };
    let lh = c.text_height(font);
    let widths: Vec<i32> = lines.iter().map(|l| c.text_width(&l.text, font)).collect();
    let total_h = lh * lines.len() as i32;
    let max_w = widths.iter().copied().max().unwrap_or(0);
    if calc_only {
        return Rect::bounds(r.left, r.top, max_w, total_h);
    }
    let top = match style.layout {
        TextLayout::Top => r.top,
        TextLayout::Center => r.top + (r.height() - total_h) / 2,
        TextLayout::Bottom => r.bottom - total_h,
    };
    let saved = style.clipping.then(|| {
        let s = save_state(c);
        intersect_clip_rect(c, r);
        s
    });
    let mut used = Rect::default();
    let ascent = if lines.iter().any(|l| l.underline.is_some()) {
        c.font_metrics(font).ascent
    } else {
        0
    };
    for (i, (line, w)) in lines.iter().zip(&widths).enumerate() {
        let x = match style.alignment {
            Alignment::LeftJustify => r.left,
            Alignment::RightJustify => r.right - w,
            Alignment::Center => r.left + (r.width() - w) / 2,
        };
        let y = top + i as i32 * lh;
        c.text_out(Point::new(x, y), &line.text, font, color);
        if let Some(u) = line.underline {
            let x0 = x + c.text_width(&line.text[..u], font);
            let ch_end = line.text[u..]
                .chars()
                .next()
                .map_or(u, |ch| u + ch.len_utf8());
            let x1 = x + c.text_width(&line.text[..ch_end], font);
            c.line(
                Point::new(x0, y + ascent + 1),
                Point::new(x1, y + ascent + 1),
                color,
                PenStyle::Solid,
            );
        }
        used = used.union(&Rect::bounds(x, y, *w, lh));
    }
    if let Some(s) = saved {
        restore_state(c, s);
    }
    used
}

// ---------------------------------------------------------------------------
// Images
// ---------------------------------------------------------------------------

/// What makes an image with a vector source (an icon of `ccl::icons`)
/// sharp at any DPI: installed by the module that knows the source, so
/// that canvases need not.
#[derive(Clone, Copy)]
pub struct VectorHooks {
    /// The image re-rendered at `w` x `h` device pixels in the colors of
    /// now (`None`: not a vector image).
    pub render: fn(&Image, i32, i32) -> Option<std::rc::Rc<Image>>,
    /// The disabled look of a vector image, still a vector image.
    pub grayed: fn(&Image) -> Option<Image>,
}

static VECTOR_HOOKS: std::sync::OnceLock<VectorHooks> = std::sync::OnceLock::new();

/// Installs the [`VectorHooks`] (once; later calls are ignored).
pub fn set_vector_hooks(h: VectorHooks) {
    let _ = VECTOR_HOOKS.set(h);
}

/// `img` rendered from its vector source at `w` x `h` device pixels, when
/// it has one (an icon image): what canvases draw instead of scaling the
/// pixels.  Cheap for other images (no hooks, or not an SVG).
#[inline]
pub fn vector_image(img: &Image, w: i32, h: i32) -> Option<std::rc::Rc<Image>> {
    let e = img.encoded.as_deref()?;
    if e.format != crate::picture::ImageFormat::Svg || w <= 0 || h <= 0 {
        return None;
    }
    (VECTOR_HOOKS.get()?.render)(img, w, h)
}

/// Whether `img` is drawn from a vector source ([`vector_image`]).
pub fn has_vector_source(img: &Image) -> bool {
    img.encoded.is_some() && vector_image(img, img.width.max(1), img.height.max(1)).is_some()
}

/// The encoded form an image was decoded from (a PNG file's bytes, ...),
/// kept so that saving a form writes the file as it was.
#[derive(Clone, PartialEq, Eq)]
pub struct Encoded {
    pub format: crate::picture::ImageFormat,
    /// What `Picture.Data` holds: the bytes, with a format tag.
    pub data: Vec<u8>,
    /// The encoded file inside `data`.
    pub payload: std::ops::Range<usize>,
    /// The pixels when decoded (see [`Image::stamp`]); 0 when they could
    /// not be.
    pub stamp: u64,
    /// The file, when it is a resource compiled into the program (`data`
    /// then only names it).
    pub resource: Option<&'static [u8]>,
}

impl Encoded {
    /// The encoded file (PNG, JPEG, ...).
    pub fn bytes(&self) -> &[u8] {
        self.resource.unwrap_or(&self.data[self.payload.clone()])
    }
}

impl std::fmt::Debug for Encoded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Encoded({:?}, {} bytes)",
            self.format,
            self.bytes().len()
        )
    }
}

/// A small ARGB bitmap (`TBitmap` for glyphs and image lists).
#[derive(Clone, Default)]
pub struct Image {
    pub width: i32,
    pub height: i32,
    /// Row-major `0xAARRGGBB` pixels (not premultiplied).
    pub pixels: Vec<u32>,
    /// The file it was decoded from, while the pixels are unchanged.
    pub(crate) encoded: Option<Arc<Encoded>>,
}

impl PartialEq for Image {
    fn eq(&self, o: &Self) -> bool {
        self.width == o.width && self.height == o.height && self.pixels == o.pixels
    }
}
impl Eq for Image {}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("Image");
        d.field("width", &self.width)
            .field("height", &self.height)
            .field("pixels", &self.pixels);
        if let Some(e) = &self.encoded {
            d.field("encoded", e);
        }
        d.finish()
    }
}

impl Image {
    pub fn new(width: i32, height: i32) -> Self {
        Image {
            width,
            height,
            pixels: vec![0; width.max(0) as usize * height.max(0) as usize],
            encoded: None,
        }
    }
    /// An image of one color.
    pub fn filled(width: i32, height: i32, argb: u32) -> Self {
        Image {
            width,
            height,
            pixels: vec![argb; width.max(0) as usize * height.max(0) as usize],
            encoded: None,
        }
    }
    pub fn pixel(&self, x: i32, y: i32) -> u32 {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return 0;
        }
        self.pixels[(y * self.width + x) as usize]
    }
    pub fn set_pixel(&mut self, x: i32, y: i32, argb: u32) {
        if x >= 0 && y >= 0 && x < self.width && y < self.height {
            self.pixels[(y * self.width + x) as usize] = argb;
        }
    }
    pub fn size(&self) -> Size {
        Size::new(self.width, self.height)
    }
    /// `Empty`: no pixels.
    pub fn is_empty(&self) -> bool {
        self.width <= 0 || self.height <= 0
    }
    /// A hash of the size and pixels: whether an image changed since its
    /// file was decoded.
    pub fn stamp(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for v in [self.width as u32, self.height as u32]
            .into_iter()
            .chain(self.pixels.iter().copied())
        {
            h = (h ^ v as u64).wrapping_mul(0x100_0000_01b3);
        }
        h | 1
    }
    /// The encoded file this image was decoded from (`None` when it was
    /// made or changed in memory).
    pub fn encoded(&self) -> Option<&Encoded> {
        let e = self.encoded.as_deref()?;
        (if e.stamp == 0 {
            self.is_empty()
        } else {
            e.stamp == self.stamp()
        })
        .then_some(e)
    }
    /// The image's file format, if it came from a file.
    pub fn format(&self) -> Option<crate::picture::ImageFormat> {
        self.encoded().map(|e| e.format)
    }
    /// A picture whose data no decoder in this program could read: empty,
    /// keeping the data so that saving writes it back.
    pub fn is_undecoded(&self) -> bool {
        self.encoded.as_ref().is_some_and(|e| e.stamp == 0) && self.is_empty()
    }
    /// Attaches the encoded form (`data` with the file at `payload`) to
    /// freshly decoded pixels.
    pub fn with_encoded(
        mut self,
        format: crate::picture::ImageFormat,
        data: Vec<u8>,
        payload: std::ops::Range<usize>,
    ) -> Self {
        let stamp = if self.is_empty() { 0 } else { self.stamp() };
        self.encoded = Some(Arc::new(Encoded {
            format,
            data,
            payload,
            stamp,
            resource: None,
        }));
        self
    }
    /// Forgets the encoded form (the pixels are the image).
    pub fn clear_encoded(&mut self) {
        self.encoded = None;
    }
    /// Builds an image from rows of characters, each looked up in `palette`
    /// (`'.'` and `' '` are transparent).
    pub fn from_art(rows: &[&str], palette: &[(char, u32)]) -> Image {
        let h = rows.len() as i32;
        let w = rows.iter().map(|r| r.chars().count()).max().unwrap_or(0) as i32;
        let mut img = Image::new(w, h);
        for (y, row) in rows.iter().enumerate() {
            for (x, ch) in row.chars().enumerate() {
                if let Some((_, c)) = palette.iter().find(|(k, _)| *k == ch) {
                    img.set_pixel(x as i32, y as i32, *c);
                }
            }
        }
        img
    }
    /// The image as `.rfm` binary data (`Picture.Data = {...}`).  An image
    /// decoded from a file and not changed since writes that file with a
    /// format tag (`TPortableNetworkGraphic` and its size, as a Lazarus
    /// `.lfm` does, or the data it was read from).  Otherwise: `RCLI`,
    /// width and height (16 bits each, little endian), then runs of equal
    /// pixels, each a count byte (1-255) and the `0xAARRGGBB` pixel.
    pub fn to_data(&self) -> Vec<u8> {
        if let Some(e) = self.encoded() {
            return e.data.clone();
        }
        let mut out = b"RCLI".to_vec();
        out.extend((self.width.clamp(0, 0xFFFF) as u16).to_le_bytes());
        out.extend((self.height.clamp(0, 0xFFFF) as u16).to_le_bytes());
        let mut i = 0;
        while i < self.pixels.len() {
            let px = self.pixels[i];
            let run = self.pixels[i..]
                .iter()
                .take(255)
                .take_while(|p| **p == px)
                .count();
            out.push(run as u8);
            out.extend(px.to_le_bytes());
            i += run;
        }
        out
    }
    /// An image written by [`Image::to_data`] (or a Lazarus/Delphi
    /// picture: a tagged or size-prefixed PNG, JPEG, GIF, BMP or ICO);
    /// `None` for other data.  A file no decoder of the program reads (see
    /// [`crate::picture::install_default_decoders`]) gives an empty image
    /// that keeps the data.
    pub fn from_data(data: &[u8]) -> Option<Image> {
        let Some(rest) = data.strip_prefix(b"RCLI") else {
            return crate::picture::from_rfm_data(data);
        };
        if rest.len() < 4 {
            return None;
        }
        let (w, h) = (
            u16::from_le_bytes([rest[0], rest[1]]) as i32,
            u16::from_le_bytes([rest[2], rest[3]]) as i32,
        );
        // Checked before allocating: the size comes from the data (`w * h`
        // can be 4G pixels, more than an `i32` holds).
        let count = w as usize * h as usize;
        if count as u64 > crate::codecs::MAX_IMAGE_PIXELS {
            return None;
        }
        let runs = &rest[4..];
        if runs.len() % 5 != 0 || runs.chunks(5).map(|r| r[0] as usize).sum::<usize>() != count {
            return None;
        }
        let mut img = Image {
            width: w,
            height: h,
            pixels: Vec::with_capacity(count),
            encoded: None,
        };
        for run in runs.chunks(5) {
            let [n, a, b, c, d] = run else { return None };
            img.pixels.extend(std::iter::repeat_n(
                u32::from_le_bytes([*a, *b, *c, *d]),
                *n as usize,
            ));
        }
        Some(img)
    }
    /// The image scaled to `w` x `h` (nearest pixel).
    pub fn scaled(&self, w: i32, h: i32) -> Image {
        let mut out = Image::new(w, h);
        if self.width <= 0 || self.height <= 0 {
            return out;
        }
        for y in 0..h {
            for x in 0..w {
                out.set_pixel(
                    x,
                    y,
                    self.pixel(x * self.width / w.max(1), y * self.height / h.max(1)),
                );
            }
        }
        out
    }
    /// The image scaled to `w` x `h` smoothly: averaging when it shrinks,
    /// bilinear when it grows.
    pub fn scaled_smooth(&self, w: i32, h: i32) -> Image {
        let filter = if w < self.width || h < self.height {
            ImageFilter::Box
        } else {
            ImageFilter::Bilinear
        };
        resample(self, Rect::new(0, 0, self.width, self.height), w, h, filter)
    }
    /// The part `r` of the image.
    pub fn sub_image(&self, r: Rect) -> Image {
        let mut out = Image::new(r.width().max(0), r.height().max(0));
        for y in 0..out.height {
            for x in 0..out.width {
                out.pixels[(y * out.width + x) as usize] = self.pixel(r.left + x, r.top + y);
            }
        }
        out
    }
    /// Draws `src` onto this image at `pos`, blending by alpha times
    /// `opacity`.
    pub fn blend(&mut self, pos: Point, src: &Image, opacity: u8) {
        for y in 0..src.height {
            let dy = pos.y + y;
            if dy < 0 || dy >= self.height {
                continue;
            }
            for x in 0..src.width {
                let dx = pos.x + x;
                if dx < 0 || dx >= self.width {
                    continue;
                }
                let i = (dy * self.width + dx) as usize;
                self.pixels[i] = blend_over(
                    self.pixels[i],
                    src.pixels[(y * src.width + x) as usize],
                    opacity,
                );
            }
        }
        self.encoded = None;
    }
    /// Scales every pixel's alpha by `opacity / 255`.
    pub fn multiply_alpha(&mut self, opacity: u8) {
        for p in &mut self.pixels {
            let a = (*p >> 24) * opacity as u32 / 255;
            *p = (*p & 0x00FF_FFFF) | (a << 24);
        }
        self.encoded = None;
    }
    /// `TransparentColor`: pixels of `color` become transparent (and the
    /// others opaque), as `AddMasked` and `Transparent` bitmaps do.
    pub fn masked(&self, color: Color) -> Image {
        let (r, g, b) = color.to_rgb_default();
        let key = (r as u32) << 16 | (g as u32) << 8 | b as u32;
        let mut out = self.clone();
        for p in &mut out.pixels {
            *p = if *p & 0x00FF_FFFF == key {
                0
            } else {
                *p | 0xFF00_0000
            };
        }
        out.encoded = None;
        out
    }
    /// The picture in one color: every pixel `color`, its own transparency
    /// (a checked tool button's icon in the accent).
    pub fn tinted(&self, color: Color) -> Image {
        let (r, g, b) = color.to_rgb_default();
        let rgb = (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b);
        let mut out = self.clone();
        out.encoded = None;
        for px in &mut out.pixels {
            *px = (*px & 0xFF00_0000) | rgb;
        }
        out
    }
    /// The disabled look: gray, lighter, same transparency.
    pub fn grayed(&self) -> Image {
        // An icon grays as an icon (drawn in the gray text color).
        if let Some(g) = VECTOR_HOOKS.get().and_then(|h| (h.grayed)(self)) {
            return g;
        }
        let mut out = self.clone();
        out.encoded = None;
        for px in &mut out.pixels {
            let a = *px >> 24;
            if a == 0 {
                continue;
            }
            let (r, g, b) = ((*px >> 16) & 0xFF, (*px >> 8) & 0xFF, *px & 0xFF);
            let l = (r * 30 + g * 59 + b * 11) / 100;
            let l = 128 + l / 2;
            *px = (a << 24) | (l << 16) | (l << 8) | l;
        }
        out
    }
}

/// `src` (ARGB, not premultiplied) over `dst`, `src`'s alpha scaled by
/// `opacity`.
pub fn blend_over(dst: u32, src: u32, opacity: u8) -> u32 {
    let sa = (src >> 24) * opacity as u32 / 255;
    if sa == 0 {
        return dst;
    }
    if sa == 255 {
        return src | 0xFF00_0000;
    }
    let da = dst >> 24;
    // out alpha = sa + da (1 - sa)
    let oa = sa * 255 + da * (255 - sa);
    if oa == 0 {
        return 0;
    }
    let ch = |s: u32, d: u32| (s * sa * 255 + d * da * (255 - sa)) / oa;
    let (sr, sg, sb) = ((src >> 16) & 0xFF, (src >> 8) & 0xFF, src & 0xFF);
    let (dr, dg, db) = ((dst >> 16) & 0xFF, (dst >> 8) & 0xFF, dst & 0xFF);
    ((oa / 255) << 24) | (ch(sr, dr) << 16) | (ch(sg, dg) << 8) | ch(sb, db)
}

/// The part `src` of `img` resampled to `w` x `h`.  Filtering works on
/// premultiplied colors, so transparent pixels do not darken the edges.
pub fn resample(img: &Image, src: Rect, w: i32, h: i32, filter: ImageFilter) -> Image {
    let mut out = Image::new(w.max(0), h.max(0));
    let (sw, sh) = (src.width() as f64, src.height() as f64);
    if w <= 0 || h <= 0 || sw <= 0.0 || sh <= 0.0 || img.is_empty() {
        return out;
    }
    let premul = |p: u32| {
        let a = (p >> 24) as f64;
        [
            a,
            ((p >> 16) & 0xFF) as f64 * a / 255.0,
            ((p >> 8) & 0xFF) as f64 * a / 255.0,
            (p & 0xFF) as f64 * a / 255.0,
        ]
    };
    let unpremul = |c: [f64; 4]| {
        let a = c[0].round().clamp(0.0, 255.0);
        if a <= 0.0 {
            return 0;
        }
        let ch = |v: f64| (v * 255.0 / a).round().clamp(0.0, 255.0) as u32;
        ((a as u32) << 24) | (ch(c[1]) << 16) | (ch(c[2]) << 8) | ch(c[3])
    };
    let at = |x: i32, y: i32| {
        img.pixel(
            (src.left + x)
                .clamp(src.left, src.right - 1)
                .clamp(0, img.width - 1),
            (src.top + y)
                .clamp(src.top, src.bottom - 1)
                .clamp(0, img.height - 1),
        )
    };
    let (fx, fy) = (sw / w as f64, sh / h as f64);
    let filter = if filter == ImageFilter::Box && fx <= 1.0 && fy <= 1.0 {
        ImageFilter::Bilinear
    } else {
        filter
    };
    for y in 0..h {
        for x in 0..w {
            let px = match filter {
                ImageFilter::Nearest => at(
                    ((x as f64 + 0.5) * fx) as i32,
                    ((y as f64 + 0.5) * fy) as i32,
                ),
                ImageFilter::Bilinear => {
                    let sx = ((x as f64 + 0.5) * fx - 0.5).max(0.0);
                    let sy = ((y as f64 + 0.5) * fy - 0.5).max(0.0);
                    let (x0, y0) = (sx.floor() as i32, sy.floor() as i32);
                    let (tx, ty) = (sx - x0 as f64, sy - y0 as f64);
                    let (a, b, c, d) = (
                        premul(at(x0, y0)),
                        premul(at(x0 + 1, y0)),
                        premul(at(x0, y0 + 1)),
                        premul(at(x0 + 1, y0 + 1)),
                    );
                    let mut m = [0.0; 4];
                    for k in 0..4 {
                        m[k] = (a[k] * (1.0 - tx) + b[k] * tx) * (1.0 - ty)
                            + (c[k] * (1.0 - tx) + d[k] * tx) * ty;
                    }
                    unpremul(m)
                }
                ImageFilter::Box => {
                    let (x0, x1) = (x as f64 * fx, (x + 1) as f64 * fx);
                    let (y0, y1) = (y as f64 * fy, (y + 1) as f64 * fy);
                    let mut m = [0.0; 4];
                    let mut total = 0.0;
                    for sy in y0.floor() as i32..(y1.ceil() as i32) {
                        let wy = (y1.min(sy as f64 + 1.0) - y0.max(sy as f64)).max(0.0);
                        for sx in x0.floor() as i32..(x1.ceil() as i32) {
                            let wgt = wy * (x1.min(sx as f64 + 1.0) - x0.max(sx as f64)).max(0.0);
                            let p = premul(at(sx, sy));
                            for k in 0..4 {
                                m[k] += p[k] * wgt;
                            }
                            total += wgt;
                        }
                    }
                    if total > 0.0 {
                        for v in &mut m {
                            *v /= total;
                        }
                    }
                    unpremul(m)
                }
            };
            out.pixels[(y * w + x) as usize] = px;
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Color helpers (Graphics.pp / GraphUtil)
// ---------------------------------------------------------------------------

/// `ColorToRGB`: system colors resolved with the default palette.
pub fn color_to_rgb(c: Color) -> (u8, u8, u8) {
    c.to_rgb_default()
}

/// `ColorToString`: `clRed`, `clBtnFace` or `$00BBGGRR`.
pub fn color_to_string(c: Color) -> String {
    c.to_rfm()
}

/// `StringToColor` (`None` for text that is not a color).
pub fn string_to_color(s: &str) -> Option<Color> {
    Color::from_rfm(s.trim())
}

/// `ColorRGBToHLS`: hue, luminance and saturation, each 0..240.
pub fn rgb_to_hls(r: u8, g: u8, b: u8) -> (u16, u16, u16) {
    let (r, g, b) = (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    let d = max - min;
    if d <= 0.0 {
        return (160, (l * 240.0).round() as u16, 0);
    }
    let s = if l <= 0.5 {
        d / (max + min)
    } else {
        d / (2.0 - max - min)
    };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } / 6.0;
    (
        ((h * 240.0).round() as u16) % 240,
        (l * 240.0).round() as u16,
        (s * 240.0).round() as u16,
    )
}

/// `ColorHLSToRGB`: the inverse of [`rgb_to_hls`].
pub fn hls_to_rgb(h: u16, l: u16, s: u16) -> (u8, u8, u8) {
    let (h, l, s) = (
        h as f64 / 240.0,
        (l.min(240)) as f64 / 240.0,
        (s.min(240)) as f64 / 240.0,
    );
    if s <= 0.0 {
        let v = (l * 255.0).round() as u8;
        return (v, v, v);
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let hue = |mut t: f64| {
        t = t.rem_euclid(1.0);
        let v = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        (v * 255.0).round().clamp(0.0, 255.0) as u8
    };
    (hue(h + 1.0 / 3.0), hue(h), hue(h - 1.0 / 3.0))
}

/// `ColorAdjustLuma`: lighter (positive `luma`) or darker, in tenths of a
/// percent (-1000..1000).  `scale`: relative to the current luminance's
/// distance to white or black, else absolute.
pub fn color_adjust_luma(c: Color, luma: i32, scale: bool) -> Color {
    let (r, g, b) = c.to_rgb_default();
    let (h, l, s) = rgb_to_hls(r, g, b);
    let l = l as i32;
    let nl = if scale {
        if luma >= 0 {
            l + (240 - l) * luma / 1000
        } else {
            l + l * luma / 1000
        }
    } else {
        l + 240 * luma / 1000
    };
    let (r, g, b) = hls_to_rgb(h, nl.clamp(0, 240) as u16, s);
    Color::Rgb(r, g, b)
}

/// `Blend`: `a` and `b` mixed, `t` = 0 is `a`, 1 is `b`.
pub fn blend_colors(a: Color, b: Color, t: f64) -> Color {
    let (x, y) = (a.to_rgb_default(), b.to_rgb_default());
    let m = |p: u8, q: u8| (p as f64 + (q as f64 - p as f64) * t.clamp(0.0, 1.0)).round() as u8;
    Color::Rgb(m(x.0, y.0), m(x.1, y.1), m(x.2, y.2))
}

// ---- Theme-aware colors of drawn parts (W2-S) ---------------------------

/// `light` while the current palette (`ccl::styles`) is light; in a dark
/// one `a` mixed with `t` of `b` (system colors, so the mix follows the
/// style).  For the few colors drawn controls pick themselves.
#[inline(never)]
pub fn themed_color(light: Color, a: Color, b: Color, t: f64) -> Color {
    // High contrast: system colors only, no mixes.  A light tint keeps
    // `a` (a fill), a stronger mix becomes `b` (a line, a mark).
    if crate::visuals::hc() {
        return if t >= 0.2 { b } else { a };
    }
    if crate::styles::is_dark() {
        blend_colors(a, b, t)
    } else {
        light
    }
}

/// The track of a drawn scroll bar.
pub fn scroll_track_color() -> Color {
    themed_color(
        Color::Rgb(240, 240, 240),
        Color::WINDOW,
        Color::BTN_FACE,
        0.5,
    )
}

/// The thumb of a drawn scroll bar (`pressed`: being dragged).
pub fn scroll_thumb_color(pressed: bool) -> Color {
    if pressed {
        themed_color(
            Color::Rgb(96, 96, 96),
            Color::WINDOW,
            Color::WINDOW_TEXT,
            0.55,
        )
    } else {
        themed_color(
            Color::Rgb(192, 192, 192),
            Color::WINDOW,
            Color::WINDOW_TEXT,
            0.3,
        )
    }
}

/// A drawn 13 x 13 check box at `b`: `state` 0 unchecked, 1 checked,
/// 2 grayed (list views, tree views, check list boxes, grids).
#[inline(never)]
pub fn paint_check_box(c: &mut dyn Canvas, b: Rect, state: u8, enabled: bool) {
    if crate::visuals::ml::on() && c.character_cell().is_none() {
        // Material: an 18 dp rounded mark around the 13 px box's center.
        use crate::visuals::ml;
        let (cx, cy) = (
            i32::midpoint(b.left, b.right),
            i32::midpoint(b.top, b.bottom),
        );
        let m = Rect::bounds(cx - 9, cy - 9, 18, 18);
        let on = if enabled {
            ml::primary()
        } else {
            ml::disabled(ml::on_surface(), ml::surface())
        };
        if state == 0 {
            ml::ring_rr(c, m, 2, 2, if enabled { ml::outline() } else { on });
        } else {
            ml::fill_rr(c, m, 2, on);
            let fg = if enabled {
                ml::on_primary()
            } else {
                ml::surface()
            };
            if state == 2 {
                ml::stroke(
                    c,
                    &[
                        (f64::from(m.left) + 4.0, f64::from(cy)),
                        (f64::from(m.right) - 4.0, f64::from(cy)),
                    ],
                    2,
                    fg,
                );
            } else {
                ml::check_mark(c, m, 2, fg);
            }
        }
        return;
    }
    c.fill_rect(
        b,
        if enabled {
            Color::WINDOW
        } else {
            Color::BTN_FACE
        },
    );
    c.frame_rect(
        b,
        themed_color(
            Color::Rgb(51, 51, 51),
            Color::WINDOW,
            Color::WINDOW_TEXT,
            0.6,
        ),
    );
    match state {
        1 => {
            let (x0, y0) = (b.left + 3, b.top + 6);
            for d in 0..2 {
                c.line(
                    Point::new(x0, y0 + d),
                    Point::new(x0 + 2, y0 + 2 + d),
                    Color::WINDOW_TEXT,
                    PenStyle::Solid,
                );
                c.line(
                    Point::new(x0 + 2, y0 + 2 + d),
                    Point::new(x0 + 6, y0 - 2 + d),
                    Color::WINDOW_TEXT,
                    PenStyle::Solid,
                );
            }
        }
        2 => c.fill_rect(b.inflate(-3, -3), Color::GRAY),
        _ => {}
    }
}

/// Truncates `text` so that it fits in `width` pixels of `font`.
pub fn fit_text(m: &dyn TextMetrics, text: &str, width: i32, font: &Font) -> String {
    if m.text_width(text, font) <= width {
        return text.to_string();
    }
    // On a grid of character cells the cut shows: the last cell is an ellipsis.
    if m.character_cell().is_some() {
        let ell = m.text_width("\u{2026}", font);
        if width < ell {
            return String::new();
        }
        let mut cut = fit_text_plain(m, text, width - ell, font);
        cut.push('\u{2026}');
        return cut;
    }
    fit_text_plain(m, text, width, font)
}

/// The longest prefix of `text` that fits in `width` pixels (no ellipsis, whatever the metrics).
pub fn fit_text_plain(m: &dyn TextMetrics, text: &str, width: i32, font: &Font) -> String {
    // Binary search for the longest prefix that fits (prefix widths grow
    // with length): O(log n) measurements instead of one per character.
    let ends: Vec<usize> = text.char_indices().map(|(i, c)| i + c.len_utf8()).collect();
    let (mut lo, mut hi) = (0, ends.len()); // `lo` chars fit, `hi + 1` do not
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if m.text_width(&text[..ends[mid - 1]], font) <= width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    text[..if lo == 0 { 0 } else { ends[lo - 1] }].to_string()
}

/// A fixed-advance text metric used by headless widgetsets: every glyph is
/// `cell.cx` wide and lines are `cell.cy` high.
#[derive(Clone, Copy, Debug)]
pub struct MonospaceMetrics {
    pub cell: Size,
}

impl TextMetrics for MonospaceMetrics {
    fn text_extent(&self, text: &str, _font: &Font) -> Size {
        Size::new(text.chars().count() as i32 * self.cell.cx, self.cell.cy)
    }
    fn character_cell(&self) -> Option<Size> {
        Some(self.cell)
    }
}

/// A canvas that records drawing calls as strings – handy in tests.
#[derive(Debug, Default)]
pub struct RecordingCanvas {
    pub ops: Vec<String>,
    origin: Point,
    clip: Option<Rect>,
    /// The character cell (`new` sets 8 x 16); `None` records as a pixel
    /// canvas.
    pub metrics: Option<MonospaceMetrics>,
}

impl RecordingCanvas {
    pub fn new() -> Self {
        RecordingCanvas {
            metrics: Some(MonospaceMetrics {
                cell: Size::new(8, 16),
            }),
            ..Default::default()
        }
    }
}

impl TextMetrics for RecordingCanvas {
    fn text_extent(&self, text: &str, font: &Font) -> Size {
        self.metrics
            .unwrap_or(MonospaceMetrics {
                cell: Size::new(8, 16),
            })
            .text_extent(text, font)
    }
    /// `metrics: None` records as a pixel canvas does (no character cell:
    /// controls draw their fine details), still measuring 8 x 16 cells.
    fn character_cell(&self) -> Option<Size> {
        self.metrics.map(|m| m.cell)
    }
}

impl Canvas for RecordingCanvas {
    fn fill_rect(&mut self, r: Rect, color: Color) {
        self.ops.push(format!(
            "fill {:?} {}",
            r.offset(self.origin.x, self.origin.y),
            color.to_rfm()
        ));
    }
    fn frame_rect(&mut self, r: Rect, color: Color) {
        self.ops.push(format!(
            "frame {:?} {}",
            r.offset(self.origin.x, self.origin.y),
            color.to_rfm()
        ));
    }
    fn line(&mut self, from: Point, to: Point, color: Color, _style: PenStyle) {
        self.ops.push(format!(
            "line {:?}->{:?} {}",
            from.offset(self.origin.x, self.origin.y),
            to.offset(self.origin.x, self.origin.y),
            color.to_rfm()
        ));
    }
    fn text_out(&mut self, pos: Point, text: &str, _font: &Font, color: Color) {
        self.ops.push(format!(
            "text {:?} {:?} {}",
            pos.offset(self.origin.x, self.origin.y),
            text,
            color.to_rfm()
        ));
    }
    fn fill_path(&mut self, path: &[Vec<PointF>], color: Color, rule: FillRule) {
        let o = self.origin;
        let pts: Vec<String> = path
            .iter()
            .map(|p| {
                p.iter()
                    .map(|(x, y)| format!("{},{}", x + o.x as f64, y + o.y as f64))
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        self.ops.push(format!(
            "path {} [{}] {}",
            rule.ident(),
            pts.join(" | "),
            color.to_rfm()
        ));
    }
    fn draw_image_ex(
        &mut self,
        dest: Rect,
        img: &Image,
        src: Rect,
        opacity: u8,
        filter: ImageFilter,
    ) {
        self.ops.push(format!(
            "image {:?} {}x{} {:?} {} {}",
            dest.offset(self.origin.x, self.origin.y),
            img.width,
            img.height,
            src,
            opacity,
            filter.ident()
        ));
    }
    fn text_out_rotated(&mut self, pos: Point, text: &str, _font: &Font, color: Color, angle: i32) {
        self.ops.push(format!(
            "text {:?} {:?} {} @{}",
            pos.offset(self.origin.x, self.origin.y),
            text,
            color.to_rfm(),
            angle
        ));
    }
    fn set_clip(&mut self, r: Option<Rect>) -> Option<Rect> {
        let o = self.origin;
        std::mem::replace(&mut self.clip, r.map(|r| r.offset(o.x, o.y)))
            .map(|c| c.offset(-o.x, -o.y))
    }
    fn set_origin(&mut self, origin: Point) -> Point {
        std::mem::replace(&mut self.origin, origin)
    }
    fn origin(&self) -> Point {
        self.origin
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hostile_rcli_size_is_refused() {
        // CTRLS-01
        assert!(Image::from_data(b"RCLI\xff\xff\xff\xff").is_none());
    }

    #[test]
    fn spans_fill_pixel_centres() {
        let sq = vec![vec![(0.0, 0.0), (4.0, 0.0), (4.0, 2.0), (0.0, 2.0)]];
        assert_eq!(
            path_spans(&sq, FillRule::NonZero, None),
            vec![(0, 0, 4), (1, 0, 4)]
        );
        // Two overlapping squares: even-odd leaves the overlap out.
        let two = vec![
            vec![(0.0, 0.0), (4.0, 0.0), (4.0, 1.0), (0.0, 1.0)],
            vec![(2.0, 0.0), (6.0, 0.0), (6.0, 1.0), (2.0, 1.0)],
        ];
        assert_eq!(
            path_spans(&two, FillRule::EvenOdd, None),
            vec![(0, 0, 2), (0, 4, 6)]
        );
        assert_eq!(path_spans(&two, FillRule::NonZero, None), vec![(0, 0, 6)]);
    }

    #[test]
    fn dashes_split_a_line() {
        let runs = dash_runs(&[(0.0, 0.0), (10.0, 0.0)], false, Some(&[3.0, 1.0]));
        assert_eq!(runs.len(), 3);
        assert_eq!(runs[0], vec![(0.0, 0.0), (3.0, 0.0)]);
        assert_eq!(runs[1], vec![(4.0, 0.0), (7.0, 0.0)]);
    }

    #[test]
    fn regions_subtract_and_union() {
        let mut r = Region::from_rect(Rect::new(0, 0, 10, 10));
        r.subtract_rect(Rect::new(2, 2, 4, 4));
        assert!(!r.contains(Point::new(3, 3)));
        assert!(r.contains(Point::new(5, 5)));
        assert_eq!(
            r.rects()
                .iter()
                .map(|x| x.width() * x.height())
                .sum::<i32>(),
            96
        );
        r.union_rect(Rect::new(0, 0, 10, 10));
        assert_eq!(
            r.rects()
                .iter()
                .map(|x| x.width() * x.height())
                .sum::<i32>(),
            100
        );
    }

    #[test]
    fn hls_round_trips() {
        for (r, g, b) in [(255, 0, 0), (0, 128, 255), (200, 200, 200), (12, 34, 56)] {
            let (h, l, s) = rgb_to_hls(r, g, b);
            let back = hls_to_rgb(h, l, s);
            assert!(
                (back.0 as i32 - r as i32).abs() <= 3
                    && (back.1 as i32 - g as i32).abs() <= 3
                    && (back.2 as i32 - b as i32).abs() <= 3,
                "{:?}",
                ((r, g, b), back)
            );
        }
        assert_eq!(color_adjust_luma(Color::BLACK, 1000, false), Color::WHITE);
    }

    #[test]
    fn text_layout_wraps_and_ellipsizes() {
        let m = |s: &str| s.chars().count() as i32;
        let style = TextStyle {
            word_break: true,
            ..TextStyle::default()
        };
        let lines: Vec<String> = layout_text("one two three", 7, &style, &m)
            .into_iter()
            .map(|l| l.text)
            .collect();
        assert_eq!(lines, vec!["one two", "three"]);
        let style = TextStyle {
            end_ellipsis: true,
            ..TextStyle::default()
        };
        assert_eq!(layout_text("abcdefghij", 6, &style, &m)[0].text, "abc...");
        let style = TextStyle {
            path_ellipsis: true,
            ..TextStyle::default()
        };
        assert_eq!(
            layout_text("C:\\dir\\sub\\file.txt", 14, &style, &m)[0].text,
            "C:...\\file.txt"
        );
        let style = TextStyle {
            show_prefix: true,
            ..TextStyle::default()
        };
        let l = &layout_text("&File && more", 100, &style, &m)[0];
        assert_eq!((l.text.as_str(), l.underline), ("File & more", Some(0)));
        // A mnemonic's `&` takes no tab column.
        let style = TextStyle {
            show_prefix: true,
            expand_tabs: true,
            ..TextStyle::default()
        };
        assert_eq!(
            layout_text("&Open\tX", 100, &style, &m)[0].text,
            "Open    X"
        );
    }
}
