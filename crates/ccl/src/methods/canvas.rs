//! The canvas of a paint-time event, by name: what a handler bound through
//! a [`DynHandler`](super::DynHandler) draws with.  `TCanvas`'s stateful
//! API ([`Painter`]): a pen, a brush and a font, `MoveTo`/`LineTo`,
//! figures filled with the brush and outlined with the pen, text, images.

use super::{Arg, ArgKind, MethodError, MethodInfo, MethodResult, kind};
use crate::app::App;
use crate::component::ComponentId;
use crate::graphics::{BrushStyle, Canvas, GradientDirection, Image, Painter, PenPattern};
use crate::types::{Color, EnumValue, Font, Point};

/// A canvas being painted, with the application (shared) to find images
/// and components.
pub struct PaintCanvas<'a> {
    pub app: &'a App,
    pub painter: Painter<'a>,
}

impl<'a> PaintCanvas<'a> {
    /// Draws on `canvas` with `font` (the control's).
    pub fn new(app: &'a App, canvas: &'a mut dyn Canvas, font: Font) -> Self {
        let mut painter = Painter::new(canvas);
        painter.font = font;
        PaintCanvas { app, painter }
    }
}

pub type CanvasFn = fn(&mut PaintCanvas<'_>, &[Arg]) -> MethodResult;

/// Calls canvas method `name` (`TextOut`, `Rectangle`...).
pub fn canvas_call(pc: &mut PaintCanvas<'_>, name: &str, args: &[Arg]) -> MethodResult {
    let Some(m) = CANVAS.iter().find(|m| m.name.eq_ignore_ascii_case(name)) else {
        return Err(MethodError::NoMethod(format!("Canvas.{name}")));
    };
    if args.len() != m.params.len() {
        return Err(MethodError::BadArgs(format!(
            "{} takes {} argument(s), not {}",
            m.signature(),
            m.params.len(),
            args.len()
        )));
    }
    (m.call)(pc, args)
}

/// The image of `id` (an `ImageList`'s image `index`, an `Image`
/// control's picture).
fn image_of(app: &App, id: Option<ComponentId>, index: i64) -> Option<&Image> {
    let c = app.get_dyn(id?)?;
    if let Some(il) = c.downcast_ref::<crate::imglist::ImageList>() {
        return il.get(index as i32);
    }
    c.downcast_ref::<crate::extctrls::ImageControl>()?.picture()
}

fn points(l: &[String]) -> Vec<Point> {
    l.iter()
        .filter_map(|s| {
            let (x, y) = s.split_once(',')?;
            Some(Point::new(x.trim().parse().ok()?, y.trim().parse().ok()?))
        })
        .collect()
}

macro_rules! canvas_methods {
    ($( $(#[$m:meta])* fn $name:ident ( $c:ident $(, $p:ident : $k:ident)* ) $(-> $rk:ident)? $body:block )*) => {
        /// The canvas methods.
        pub static CANVAS: &[MethodInfo<CanvasFn>] = &[
            $( MethodInfo {
                name: stringify!($name),
                params: &[$((stringify!($p), <kind::$k as kind::Kind>::KIND)),*],
                ret: canvas_methods!(@ret $($rk)?),
                call: {
                    #[allow(unused_variables, unused_mut, unused_assignments, non_snake_case, clippy::unnecessary_cast)]
                    fn __call($c: &mut PaintCanvas<'_>, __a: &[Arg]) -> MethodResult {
                        let mut __i = 0usize;
                        $( let $p = kind::param::<kind::$k>(__a, __i, stringify!($p))?; __i += 1; )*
                        Ok(super::IntoArg::into_arg($body))
                    }
                    __call
                },
            }, )*
        ];
    };
    (@ret) => { ArgKind::Nil };
    (@ret $k:ident) => { <kind::$k as kind::Kind>::KIND };
}

canvas_methods! {
    // ---- pen, brush, font ----
    fn SetPen(c, color: Color, width: Int) {
        c.painter.pen.color = color;
        c.painter.pen.width = width as i32;
    }
    /// `psSolid`, `psDash`, `psDot`, `psDashDot`, `psClear`...
    fn SetPenStyle(c, style: Str) {
        if let Some(s) = PenPattern::from_ident(&style) {
            c.painter.pen.style = s;
        }
    }
    fn SetBrush(c, color: Color) {
        c.painter.brush.color = color;
        c.painter.brush.style = BrushStyle::Solid;
    }
    /// `bsSolid`, `bsClear`, `bsHorizontal`, `bsCross`...
    fn SetBrushStyle(c, style: Str) {
        if let Some(s) = BrushStyle::from_ident(&style) {
            c.painter.brush.style = s;
        }
    }
    fn SetFont(c, name: Str, size: Int, color: Color) {
        if !name.is_empty() {
            c.painter.font.name = name;
        }
        if size > 0 {
            c.painter.font.size = size as i32;
        }
        c.painter.font.color = color;
    }
    /// `[fsBold, fsItalic]`.
    fn SetFontStyle(c, style: Str) {
        if let Some(s) = crate::reflect::Value::Str(style).as_set() {
            c.painter.font.style = s;
        }
    }
    // ---- lines and figures ----
    fn MoveTo(c, x: Int, y: Int) {
        c.painter.move_to(x as i32, y as i32)
    }
    fn LineTo(c, x: Int, y: Int) {
        c.painter.line_to(x as i32, y as i32)
    }
    fn Line(c, x1: Int, y1: Int, x2: Int, y2: Int) {
        c.painter.line(Point::new(x1 as i32, y1 as i32), Point::new(x2 as i32, y2 as i32))
    }
    /// Points as `"x,y"` lines.
    fn Polyline(c, points_: List) {
        c.painter.polyline(&points(&points_))
    }
    fn Polygon(c, points_: List) {
        c.painter.polygon(&points(&points_))
    }
    fn Rectangle(c, r: Rect) {
        c.painter.rectangle(r)
    }
    /// Fills with the brush (no outline).
    fn FillRect(c, r: Rect) {
        c.painter.fill_rect(r)
    }
    fn FrameRect(c, r: Rect) {
        c.painter.frame_rect(r)
    }
    fn RoundRect(c, r: Rect, rx: Int, ry: Int) {
        c.painter.round_rect(r, rx as i32, ry as i32)
    }
    fn Ellipse(c, r: Rect) {
        c.painter.ellipse(r)
    }
    fn Arc(c, r: Rect, start: Point, end: Point) {
        c.painter.arc(r, start, end)
    }
    fn Pie(c, r: Rect, start: Point, end: Point) {
        c.painter.pie(r, start, end)
    }
    fn GradientFill(c, r: Rect, start: Color, stop: Color, horizontal: Bool) {
        c.painter.gradient_fill(r, start, stop, if horizontal { GradientDirection::Horizontal } else { GradientDirection::Vertical })
    }
    fn DrawFocusRect(c, r: Rect) {
        c.painter.draw_focus_rect(r)
    }
    fn SetPixel(c, x: Int, y: Int, color: Color) {
        c.painter.set_pixel(x as i32, y as i32, color)
    }
    fn Pixel(c, x: Int, y: Int) -> Color {
        c.painter.pixel(x as i32, y as i32).unwrap_or(Color::NONE)
    }
    // ---- text ----
    fn TextOut(c, x: Int, y: Int, text: Str) {
        c.painter.text_out(x as i32, y as i32, &text)
    }
    /// In `r`, as the painter's text style lays it out.
    fn TextRect(c, r: Rect, text: Str) {
        c.painter.text_rect(r, &text);
    }
    fn TextWidth(c, text: Str) -> Int {
        c.painter.text_width(&text)
    }
    fn TextHeight(c, text: Str) -> Int {
        c.painter.text_height(&text)
    }
    // ---- images ----
    /// Image `index` of an `ImageList`, or an `Image` control's picture.
    fn Draw(c, x: Int, y: Int, image: Ref, index: Int) -> Bool {
        match image_of(c.app, image, index) {
            Some(img) => {
                c.painter.draw(x as i32, y as i32, img);
                true
            }
            None => false,
        }
    }
    fn StretchDraw(c, r: Rect, image: Ref, index: Int) -> Bool {
        match image_of(c.app, image, index) {
            Some(img) => {
                c.painter.stretch_draw(r, img);
                true
            }
            None => false,
        }
    }
    // ---- state ----
    fn SetAntialias(c, on: Bool) -> Bool {
        c.painter.set_antialias(on)
    }
    fn SetClipRect(c, r: Rect) {
        c.painter.canvas.set_clip(Some(r));
    }
}

#[allow(dead_code)]
fn _kinds(_: ArgKind) {}
