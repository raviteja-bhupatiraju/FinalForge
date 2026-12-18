//! `TBitmap`: an image in memory with its own canvas.  Drawing on it is
//! CCL's (a small software rasterizer: rectangles, lines, paths with
//! optional antialiasing, alpha-blended images); text is the platform's
//! (GDI on Windows, Pango with GTK).  Also `PaintTo` / `GetFormImage`.

use crate::app::App;
use crate::component::ComponentId;
use crate::graphics::*;
use crate::types::{Color, Font, Point, Rect, Size};

/// `TBitmap`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bitmap {
    pub image: Image,
    /// `Transparent`: pixels of `transparent_color` are not drawn.
    pub transparent: bool,
    /// `TransparentColor` (`None`: the bottom-left pixel's, as in VCL).
    pub transparent_color: Option<Color>,
}

impl Bitmap {
    /// A bitmap of `width` x `height` transparent pixels.
    pub fn new(width: i32, height: i32) -> Self {
        Bitmap {
            image: Image::new(width, height),
            ..Default::default()
        }
    }
    /// A bitmap filled with `color`.
    pub fn filled(width: i32, height: i32, color: Color) -> Self {
        Bitmap {
            image: Image::filled(width, height, argb(color)),
            ..Default::default()
        }
    }
    pub fn from_image(image: Image) -> Self {
        Bitmap {
            image,
            ..Default::default()
        }
    }
    pub fn width(&self) -> i32 {
        self.image.width
    }
    pub fn height(&self) -> i32 {
        self.image.height
    }
    /// `SetSize`: keeps the pixels that still fit.
    pub fn set_size(&mut self, width: i32, height: i32) {
        if (width, height) == (self.image.width, self.image.height) {
            return;
        }
        let mut img = Image::new(width, height);
        for y in 0..height.max(0) {
            for x in 0..width.max(0) {
                img.pixels[(y * width + x) as usize] = self.image.pixel(x, y);
            }
        }
        self.image = img;
    }
    /// `Canvas`: draw on the bitmap.
    pub fn canvas(&mut self) -> BitmapCanvas<'_> {
        BitmapCanvas::new(&mut self.image)
    }
    /// The image to draw: with `Transparent`, the transparent color taken
    /// out.
    pub fn to_image(&self) -> Image {
        if !self.transparent {
            return self.image.clone();
        }
        let key = self.transparent_color.unwrap_or_else(|| {
            let p = self.image.pixel(0, self.image.height - 1);
            Color::Rgb((p >> 16) as u8, (p >> 8) as u8, p as u8)
        });
        self.image.masked(key)
    }
    /// `LoadFromFile` (any format a decoder reads).
    pub fn load_from_file(&mut self, path: impl AsRef<std::path::Path>) -> Result<(), String> {
        self.image = crate::picture::load_image(path)?;
        Ok(())
    }
    /// `SaveToFile` (format by extension; PNG and BMP always work).
    pub fn save_to_file(&self, path: impl AsRef<std::path::Path>) -> Result<(), String> {
        crate::picture::save_image(&self.image, path)
    }
}

/// A color as an opaque `0xAARRGGBB` pixel (system colors by the default
/// palette; `clNone` is transparent).
pub fn argb(c: Color) -> u32 {
    if c == Color::NONE {
        return 0;
    }
    let (r, g, b) = c.to_rgb_default();
    0xFF00_0000 | (r as u32) << 16 | (g as u32) << 8 | b as u32
}

/// Text rendered as coverage (0-255 per pixel), for drawing in any
/// color: what the platform's text renderer gives a bitmap.
#[derive(Clone, Debug, Default)]
pub struct TextMask {
    pub width: i32,
    pub height: i32,
    pub coverage: Vec<u8>,
    /// Where the text's top-left corner (its rotation center) is in the
    /// mask.
    pub origin: Point,
}

/// Text on bitmaps, through the platform (`None` when it has none).
pub(crate) fn native_text_mask(text: &str, font: &Font, angle: i32) -> Option<TextMask> {
    // The Qt widgetset, when it is the one running.
    #[cfg(feature = "qt")]
    if let Some(m) = crate::widgetsets::qt::canvas::text_mask(text, font, angle) {
        return Some(m);
    }
    #[cfg(windows)]
    return crate::widgetsets::win32::canvas::text_mask(text, font, angle);
    #[cfg(all(not(windows), feature = "gtk"))]
    return crate::widgetsets::gtk::canvas::text_mask(text, font, angle);
    #[cfg(all(not(windows), not(feature = "gtk")))]
    {
        let _ = (text, font, angle);
        None
    }
}

fn native_text_extent(text: &str, font: &Font) -> Option<Size> {
    #[cfg(feature = "qt")]
    if let Some(s) = crate::widgetsets::qt::canvas::text_extent_96(text, font) {
        return Some(s);
    }
    #[cfg(windows)]
    return Some(crate::widgetsets::win32::canvas::text_extent_96(text, font));
    #[cfg(all(not(windows), feature = "gtk"))]
    return crate::widgetsets::gtk::canvas::text_extent_96(text, font);
    #[cfg(all(not(windows), not(feature = "gtk")))]
    {
        let _ = (text, font);
        None
    }
}

fn native_font_metrics(font: &Font) -> Option<FontMetrics> {
    #[cfg(windows)]
    return Some(crate::widgetsets::win32::canvas::font_metrics_96(font));
    #[cfg(not(windows))]
    {
        let _ = font;
        None
    }
}

/// The canvas of a [`Bitmap`] (or of any [`Image`]).
pub struct BitmapCanvas<'a> {
    img: &'a mut Image,
    origin: Point,
    /// The clip, with origin (0, 0).
    clip: Option<Rect>,
    /// What `clip` is kept inside of (see `Canvas::set_clip_limit`), in image space.
    clip_limit: Option<Rect>,
    region: Option<Region>,
    antialias: bool,
}

impl<'a> BitmapCanvas<'a> {
    pub fn new(img: &'a mut Image) -> Self {
        img.clear_encoded();
        BitmapCanvas {
            img,
            origin: Point::default(),
            clip: None,
            clip_limit: None,
            region: None,
            antialias: false,
        }
    }
    /// The clip in force: `clip` inside `clip_limit`.
    fn eff_clip(&self) -> Option<Rect> {
        match (self.clip, self.clip_limit) {
            (Some(c), Some(l)) => Some(c.intersect(&l)),
            (c, l) => c.or(l),
        }
    }
    /// The image drawn on.
    pub fn image(&self) -> &Image {
        self.img
    }
    /// The drawable part of `r` (relative to the origin), in pixels.
    fn limit(&self, r: Rect) -> Rect {
        let mut a = r.offset(self.origin.x, self.origin.y).intersect(&Rect::new(
            0,
            0,
            self.img.width,
            self.img.height,
        ));
        if let Some(c) = self.eff_clip() {
            a = a.intersect(&c);
        }
        a
    }
    /// Calls `f` for each visible run of pixels of `r` (relative to the
    /// origin): `(y, x0, x1)` in image pixels.
    fn runs(&self, r: Rect, mut f: impl FnMut(i32, i32, i32)) {
        let a = self.limit(r);
        if a.is_empty() {
            return;
        }
        match &self.region {
            None => {
                for y in a.top..a.bottom {
                    f(y, a.left, a.right);
                }
            }
            Some(rgn) => {
                for part in rgn.rects() {
                    let p = part.intersect(&a);
                    // A part beside `a` (overlapping only its rows) would
                    // give runs that end before they start.
                    if p.is_empty() {
                        continue;
                    }
                    for y in p.top..p.bottom {
                        f(y, p.left, p.right);
                    }
                }
            }
        }
    }
    fn visible(&self, x: i32, y: i32) -> bool {
        let p = Point::new(x, y);
        x >= 0
            && y >= 0
            && x < self.img.width
            && y < self.img.height
            && self.eff_clip().is_none_or(|c| c.contains(p))
            && self.region.as_ref().is_none_or(|g| g.contains(p))
    }
    /// Blends `color` with `alpha` (0-255) into image pixel `x, y`.
    fn plot(&mut self, x: i32, y: i32, color: u32, alpha: u8) {
        if alpha == 0 || !self.visible(x, y) {
            return;
        }
        let i = (y * self.img.width + x) as usize;
        self.img.pixels[i] = blend_over(self.img.pixels[i], color, alpha);
    }
    fn blit(&mut self, pos: Point, img: &Image, opacity: u8) {
        let at = pos.offset(self.origin.x, self.origin.y);
        let w = img.width;
        let mut rows = Vec::new();
        self.runs(
            Rect::bounds(pos.x, pos.y, img.width, img.height),
            |y, a, b| rows.push((y, a, b)),
        );
        for (y, a, b) in rows {
            for x in a..b {
                let s = img.pixels[((y - at.y) * w + x - at.x) as usize];
                let i = (y * self.img.width + x) as usize;
                self.img.pixels[i] = blend_over(self.img.pixels[i], s, opacity);
            }
        }
    }
    fn draw_mask(&mut self, pos: Point, m: &TextMask, color: Color) {
        let c = argb(if color == Color::DEFAULT {
            Color::WINDOW_TEXT
        } else {
            color
        });
        let (ox, oy) = (
            pos.x + self.origin.x - m.origin.x,
            pos.y + self.origin.y - m.origin.y,
        );
        for y in 0..m.height {
            for x in 0..m.width {
                let a = m.coverage[(y * m.width + x) as usize];
                self.plot(ox + x, oy + y, c, a);
            }
        }
    }
}

impl TextMetrics for BitmapCanvas<'_> {
    fn text_extent(&self, text: &str, font: &Font) -> Size {
        native_text_extent(text, font).unwrap_or_else(|| {
            MonospaceMetrics {
                cell: Size::new(7, 15),
            }
            .text_extent(text, font)
        })
    }
    fn font_metrics(&self, font: &Font) -> FontMetrics {
        native_font_metrics(font).unwrap_or_else(|| {
            let h = self.text_height(font);
            FontMetrics {
                height: h,
                ascent: h * 4 / 5,
                descent: h - h * 4 / 5,
                internal_leading: h / 8,
                average_char_width: self.text_width("x", font),
            }
        })
    }
}

impl Canvas for BitmapCanvas<'_> {
    fn frame_thickness(&self) -> Size {
        Size::new(2, 2)
    }
    fn fill_rect(&mut self, r: Rect, color: Color) {
        if color == Color::NONE {
            return;
        }
        let c = argb(color);
        let w = self.img.width;
        // Without a clip region the visible part is one rectangle: filled
        // in place, without collecting its rows first.
        if self.region.is_none() {
            let a = self.limit(r);
            if !a.is_empty() {
                for y in a.top..a.bottom {
                    self.img.pixels[(y * w + a.left) as usize..(y * w + a.right) as usize].fill(c);
                }
            }
            return;
        }
        let mut rows = Vec::new();
        self.runs(r, |y, a, b| rows.push((y, a, b)));
        for (y, a, b) in rows {
            self.img.pixels[(y * w + a) as usize..(y * w + b) as usize].fill(c);
        }
    }
    fn frame_rect(&mut self, r: Rect, color: Color) {
        if r.width() <= 0 || r.height() <= 0 {
            return;
        }
        self.fill_rect(Rect::new(r.left, r.top, r.right, r.top + 1), color);
        self.fill_rect(Rect::new(r.left, r.bottom - 1, r.right, r.bottom), color);
        self.fill_rect(
            Rect::new(r.left, r.top + 1, r.left + 1, r.bottom - 1),
            color,
        );
        self.fill_rect(
            Rect::new(r.right - 1, r.top + 1, r.right, r.bottom - 1),
            color,
        );
    }
    fn line(&mut self, from: Point, to: Point, color: Color, style: PenStyle) {
        if style == PenStyle::Clear || color == Color::NONE {
            return;
        }
        let c = argb(color);
        let (on, off) = match style {
            PenStyle::Dash => (4, 2),
            PenStyle::Dot => (1, 1),
            _ => (1, 0),
        };
        // Bresenham, leaving out the last pixel as GDI does (a point when
        // both ends are the same).
        // In i64, and the walk ends once the line has left the drawable
        // rectangle for good (CTRLS-28: a far end point must not hang).
        let mut vr = Rect::new(0, 0, self.img.width, self.img.height);
        if let Some(cl) = self.eff_clip() {
            vr = vr.intersect(&cl);
        }
        let (mut x, mut y) = (
            i64::from(from.x) + i64::from(self.origin.x),
            i64::from(from.y) + i64::from(self.origin.y),
        );
        let (x1, y1) = (
            i64::from(to.x) + i64::from(self.origin.x),
            i64::from(to.y) + i64::from(self.origin.y),
        );
        let (dx, dy) = ((x1 - x).abs(), -(y1 - y).abs());
        let (sx, sy) = ((x1 - x).signum(), (y1 - y).signum());
        let mut err = dx + dy;
        let mut step = 0;
        let mut entered = false;
        loop {
            if (x, y) == (x1, y1) && from != to {
                break;
            }
            let inside = i32::try_from(x)
                .ok()
                .zip(i32::try_from(y).ok())
                .filter(|(px, py)| vr.contains(Point::new(*px, *py)));
            if let Some((px, py)) = inside {
                entered = true;
                if step % (on + off) < on {
                    self.plot(px, py, c, 255);
                }
            } else if entered {
                break;
            }
            if (x, y) == (x1, y1) {
                break;
            }
            step += 1;
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }
    fn text_out(&mut self, pos: Point, text: &str, font: &Font, color: Color) {
        self.text_out_rotated(pos, text, font, color, 0);
    }
    fn text_out_rotated(&mut self, pos: Point, text: &str, font: &Font, color: Color, angle: i32) {
        if text.is_empty() {
            return;
        }
        let color = if color == Color::DEFAULT && font.color != Color::DEFAULT {
            font.color
        } else {
            color
        };
        if let Some(m) = native_text_mask(text, font, angle) {
            self.draw_mask(pos, &m, color);
        }
    }
    fn set_clip(&mut self, r: Option<Rect>) -> Option<Rect> {
        let o = self.origin;
        self.region = None;
        std::mem::replace(&mut self.clip, r.map(|r| r.offset(o.x, o.y)))
            .map(|c| c.offset(-o.x, -o.y))
    }
    fn set_clip_limit(&mut self, limit: Option<Rect>) -> Option<Rect> {
        std::mem::replace(&mut self.clip_limit, limit)
    }
    fn set_clip_region(&mut self, rgn: Option<&Region>) {
        self.clip = None;
        self.region = rgn.map(|g| {
            let mut g = g.clone();
            g.offset(self.origin.x, self.origin.y);
            g
        });
    }
    fn set_origin(&mut self, origin: Point) -> Point {
        std::mem::replace(&mut self.origin, origin)
    }
    fn origin(&self) -> Point {
        self.origin
    }
    fn visible_rect(&self) -> Option<Rect> {
        let mut v = Rect::new(0, 0, self.img.width, self.img.height);
        if let Some(c) = self.eff_clip() {
            v = v.intersect(&c);
        }
        if let Some(g) = &self.region {
            v = v.intersect(&g.bounds());
        }
        Some(v.offset(-self.origin.x, -self.origin.y))
    }
    fn draw_image(&mut self, pos: Point, img: &Image) {
        // An icon: in the colors of now.
        match crate::graphics::vector_image(img, img.width, img.height) {
            Some(v) => self.blit(pos, &v, 255),
            None => self.blit(pos, img, 255),
        }
    }
    fn draw_image_ex(
        &mut self,
        dest: Rect,
        img: &Image,
        src: Rect,
        opacity: u8,
        filter: ImageFilter,
    ) {
        if src == Rect::new(0, 0, img.width, img.height)
            && let Some(v) = crate::graphics::vector_image(img, dest.width(), dest.height())
        {
            return self.blit(dest.top_left(), &v, opacity);
        }
        match prepare_image(dest.size(), img, src, 255, filter) {
            Some(i) => self.blit(dest.top_left(), &i, opacity),
            None => self.blit(dest.top_left(), img, opacity),
        }
    }
    fn fill_path(&mut self, path: &[Vec<PointF>], color: Color, rule: FillRule) {
        if color == Color::NONE {
            return;
        }
        if !self.antialias {
            for (y, a, b) in path_spans(path, rule, self.visible_rect()) {
                self.fill_rect(Rect::new(a, y, b, y + 1), color);
            }
            return;
        }
        // Coverage from four sub-rows per pixel row, exact across.
        let c = argb(color);
        let Some(vis) = self.visible_rect() else {
            return;
        };
        let (mut ymin, mut ymax, mut xmin, mut xmax) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for p in path.iter().flatten() {
            ymin = ymin.min(p.1);
            ymax = ymax.max(p.1);
            xmin = xmin.min(p.0);
            xmax = xmax.max(p.0);
        }
        let top = (ymin.floor() as i32).max(vis.top);
        let bottom = (ymax.ceil() as i32).min(vis.bottom);
        let left = (xmin.floor() as i32).max(vis.left);
        let right = (xmax.ceil() as i32).min(vis.right);
        if left >= right || top >= bottom {
            return;
        }
        let w = (right - left) as usize;
        let cov = path_coverage(path, rule, Rect::new(left, top, right, bottom), 4);
        for (i, a) in cov.iter().enumerate() {
            let (x, y) = (left + (i % w) as i32, top + (i / w) as i32);
            self.plot(x + self.origin.x, y + self.origin.y, c, *a);
        }
    }
    fn set_antialias(&mut self, on: bool) -> bool {
        std::mem::replace(&mut self.antialias, on)
    }
    fn pixel(&self, p: Point) -> Option<Color> {
        let (x, y) = (p.x + self.origin.x, p.y + self.origin.y);
        if x < 0 || y < 0 || x >= self.img.width || y >= self.img.height {
            return None;
        }
        let v = self.img.pixel(x, y);
        Some(Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
    }
    fn set_pixel(&mut self, p: Point, color: Color) {
        let (x, y) = (p.x + self.origin.x, p.y + self.origin.y);
        if self.visible(x, y) {
            self.img.set_pixel(x, y, argb(color));
        }
    }
}

// ---------------------------------------------------------------------------
// PaintTo / GetFormImage
// ---------------------------------------------------------------------------

/// `PaintTo`: draws control `id` and its children on `c`, its top-left
/// corner at `at`.
pub fn paint_to(app: &App, id: ComponentId, c: &mut dyn Canvas, at: Point) {
    let Some(ctl) = app.control(id) else { return };
    let size = Size::new(ctl.ctl().width(), ctl.ctl().height());
    let saved = save_state(c);
    let base = saved.origin.offset(at.x, at.y);
    let clip = Rect::bounds(base.x, base.y, size.cx, size.cy);
    let clip = saved.clip.map_or(clip, |k| k.intersect(&clip));
    // Painting a control (and its children) picks their palettes; the
    // caller's comes back after.
    let palette = crate::styles::current_palette();
    let limit = c.set_clip_limit(None);
    paint_tree(app, id, c, base, clip);
    c.set_clip_limit(limit);
    crate::styles::set_current_palette(palette);
    restore_state(c, saved);
}

fn paint_tree(app: &App, id: ComponentId, c: &mut dyn Canvas, origin: Point, clip: Rect) {
    let Some(ctl) = app.control(id) else { return };
    let Some(info) = app.paint_info(id) else {
        return;
    };
    c.set_origin(Point::default());
    c.set_clip_limit(None);
    c.set_clip(Some(clip));
    c.set_clip_limit(Some(clip));
    c.set_origin(origin);
    c.fill_rect(
        Rect::new(0, 0, ctl.ctl().width(), ctl.ctl().height()),
        info.color,
    );
    ctl.paint_with_app(app, c, &info);
    c.control_painted(
        app,
        id,
        Rect::bounds(origin.x, origin.y, ctl.ctl().width(), ctl.ctl().height()),
    );
    let co = ctl.client_origin();
    let client = origin.offset(co.x, co.y);
    let clip = if ctl.clips_children_to_client() {
        clip.intersect(&Rect::bounds(
            client.x,
            client.y,
            ctl.client_width(),
            ctl.client_height(),
        ))
    } else {
        clip
    };
    for ch in ctl.ctl().children() {
        let Some(cc) = app.control(*ch) else { continue };
        if !cc.ctl().visible() {
            continue;
        }
        let b = cc.ctl().bounds();
        let abs = Rect::bounds(client.x + b.left, client.y + b.top, b.width(), b.height());
        let child_clip = abs.intersect(&clip);
        if !child_clip.is_empty() {
            paint_tree(app, *ch, c, abs.top_left(), child_clip);
        }
    }
}

/// `GetFormImage` / a control's picture: control `id` and its children
/// drawn on a bitmap of its size.
pub fn control_image(app: &App, id: ComponentId) -> Image {
    let Some(ctl) = app.control(id) else {
        return Image::default();
    };
    let mut bmp = Bitmap::filled(
        ctl.ctl().width().max(0),
        ctl.ctl().height().max(0),
        Color::WHITE,
    );
    paint_to(app, id, &mut bmp.canvas(), Point::default());
    bmp.image
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_lines_and_clips() {
        let mut b = Bitmap::filled(10, 10, Color::WHITE);
        {
            let mut c = b.canvas();
            c.fill_rect(Rect::new(2, 2, 5, 5), Color::RED);
            c.set_clip(Some(Rect::new(0, 0, 6, 10)));
            c.line(
                Point::new(0, 8),
                Point::new(10, 8),
                Color::BLUE,
                PenStyle::Solid,
            );
        }
        assert_eq!(b.image.pixel(3, 3), 0xFFFF_0000);
        assert_eq!(b.image.pixel(5, 8), 0xFF00_00FF);
        assert_eq!(b.image.pixel(6, 8), 0xFFFF_FFFF, "clipped");
        assert_eq!(b.image.pixel(1, 1), 0xFFFF_FFFF);
    }

    // Ticket CTRLS-28.
    #[test]
    fn a_line_to_infinity_returns_quickly() {
        let mut b = Bitmap::filled(10, 10, Color::WHITE);
        {
            let mut c = b.canvas();
            c.line(
                Point::new(0, 5),
                Point::new(i32::MAX, 5),
                Color::BLUE,
                PenStyle::Solid,
            );
        }
        assert_eq!(b.image.pixel(9, 5), 0xFF00_00FF);
    }

    #[test]
    fn a_region_part_beside_the_fill_is_skipped() {
        let mut b = Bitmap::filled(10, 10, Color::WHITE);
        {
            let mut c = b.canvas();
            let mut g = crate::graphics::Region::from_rect(Rect::new(0, 0, 3, 10));
            g.union_rect(Rect::new(7, 0, 10, 10));
            c.set_clip_region(Some(&g));
            // Shares rows with both parts, columns with neither.
            c.fill_rect(Rect::new(4, 2, 6, 4), Color::RED);
            c.fill_rect(Rect::new(1, 2, 8, 4), Color::BLUE);
        }
        assert_eq!(b.image.pixel(5, 3), 0xFFFF_FFFF);
        assert_eq!(b.image.pixel(1, 3), 0xFF00_00FF);
        assert_eq!(b.image.pixel(7, 3), 0xFF00_00FF);
    }

    #[test]
    fn antialiased_edges_are_partial() {
        let mut b = Bitmap::filled(10, 10, Color::WHITE);
        {
            let mut c = b.canvas();
            c.set_antialias(true);
            c.fill_path(
                &[vec![(0.0, 0.0), (5.5, 0.0), (5.5, 10.0), (0.0, 10.0)]],
                Color::BLACK,
                FillRule::NonZero,
            );
        }
        assert_eq!(b.image.pixel(2, 2), 0xFF00_0000);
        let half = b.image.pixel(5, 2) & 0xFF;
        assert!((120..=135).contains(&half), "{half}");
        assert_eq!(b.image.pixel(6, 2), 0xFFFF_FFFF);
    }
}
