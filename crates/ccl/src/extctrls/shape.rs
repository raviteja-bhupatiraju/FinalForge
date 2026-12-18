//! `Bevel` and `Shape`.

use super::*;
use crate::graphics::{
    Brush, FillRule, Painter, Pen, PointF, crossings, ellipse_path, inside_runs, round_rect_path,
};
use crate::ownerdraw::{PaintArgs, PaintEvent};

// ---------------------------------------------------------------------------
// Bevel / Shape / Image / PaintBox
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    pub enum BevelShape {
        Box => "bsBox",
        Frame => "bsFrame",
        TopLine => "bsTopLine",
        BottomLine => "bsBottomLine",
        LeftLine => "bsLeftLine",
        RightLine => "bsRightLine",
        Spacer => "bsSpacer",
    }
}

crate::ccl_enum! {
    pub enum BevelStyle {
        Lowered => "bsLowered",
        Raised => "bsRaised",
    }
}

/// `Bevel`: a sunken or raised box, frame or line.
#[derive(Debug)]
pub struct Bevel {
    pub(crate) ctl: ControlBase,
    pub(crate) shape: BevelShape,
    pub(crate) style: BevelStyle,
    /// `OnPaint`: after the bevel is drawn.
    pub on_paint: PaintEvent<PaintArgs>,
}

impl Default for Bevel {
    fn default() -> Self {
        Bevel {
            ctl: ControlBase::with_size(50, 50),
            shape: BevelShape::Box,
            style: BevelStyle::Lowered,
            on_paint: PaintEvent::new(),
        }
    }
}

impl Bevel {
    crate::property! {
        /// `Shape`: box, frame, one of the lines, or an invisible spacer.
        shape, set_shape: BevelShape => Dirty::PAINT;
        /// `Style`: lowered or raised.
        style, set_style: BevelStyle => Dirty::PAINT;
    }
}

crate::impl_component!(Bevel, class = "Bevel", control = ctl);
impl Component for Bevel {}

impl Control for Bevel {
    fn accepts_children(&self) -> bool {
        false
    }
    fn can_focus(&self) -> bool {
        false
    }
    fn paint(&self, c: &mut dyn Canvas, _info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        let (a, b) = match self.style {
            BevelStyle::Lowered => (
                Color::System(SystemColor::BtnShadow),
                Color::System(SystemColor::BtnHighlight),
            ),
            BevelStyle::Raised => (
                Color::System(SystemColor::BtnHighlight),
                Color::System(SystemColor::BtnShadow),
            ),
        };
        let hline = |c: &mut dyn Canvas, y: i32| {
            c.line(
                Point::new(r.left, y),
                Point::new(r.right - 1, y),
                a,
                PenStyle::Solid,
            );
            c.line(
                Point::new(r.left, y + 1),
                Point::new(r.right - 1, y + 1),
                b,
                PenStyle::Solid,
            );
        };
        let vline = |c: &mut dyn Canvas, x: i32| {
            c.line(
                Point::new(x, r.top),
                Point::new(x, r.bottom - 1),
                a,
                PenStyle::Solid,
            );
            c.line(
                Point::new(x + 1, r.top),
                Point::new(x + 1, r.bottom - 1),
                b,
                PenStyle::Solid,
            );
        };
        match self.shape {
            BevelShape::Box => c.frame_3d(r, self.style == BevelStyle::Raised, 1),
            BevelShape::Frame => {
                c.frame_rect(r, a);
                c.frame_rect(r.inflate(-1, -1), b);
            }
            BevelShape::TopLine => hline(c, r.top),
            BevelShape::BottomLine => hline(c, r.bottom - 2),
            BevelShape::LeftLine => vline(c, r.left),
            BevelShape::RightLine => vline(c, r.right - 2),
            BevelShape::Spacer => {
                if self.ctl.base.is_designing() {
                    c.frame_rect(r, Color::GRAY);
                }
            }
        }
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        self.paint(c, info);
        if self.on_paint.is_assigned() {
            self.on_paint.fire(app, self, c, &mut PaintArgs::new(info));
        }
    }
}

crate::published! {
    impl Bevel {
        @base ctl;
        Shape: Ident (shape, set_shape);
        Style: Ident (style, set_style);
        OnPaint: Event (on_paint);
    }
}

crate::ccl_enum! {
    /// `TShapeType`.
    pub enum ShapeType {
        Rectangle => "stRectangle",
        Square => "stSquare",
        RoundRect => "stRoundRect",
        RoundSquare => "stRoundSquare",
        Ellipse => "stEllipse",
        Circle => "stCircle",
        Diamond => "stDiamond",
        Triangle => "stTriangle",
        SquaredDiamond => "stSquaredDiamond",
        TriangleDown => "stTriangleDown",
        TriangleLeft => "stTriangleLeft",
        TriangleRight => "stTriangleRight",
        Star => "stStar",
        StarDown => "stStarDown",
        Polygon => "stPolygon",
    }
}

/// `OnShapePoints`: the corners of an `stPolygon` shape inside `rect`
/// (a paint-time event).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShapePointsArgs {
    pub rect: Rect,
    pub points: Vec<Point>,
}

/// `Shape`: a geometric figure filled with `Brush` and outlined with `Pen`.
#[derive(Debug)]
pub struct Shape {
    pub(crate) ctl: ControlBase,
    pub(crate) shape: ShapeType,
    pub(crate) pen: Pen,
    pub(crate) brush: Brush,
    /// `OnShapePoints`: the polygon of `stPolygon`.
    pub on_shape_points: PaintEvent<ShapePointsArgs>,
    /// `OnShapeClick`: a click inside the figure (not just the control).
    pub on_shape_click: Event<()>,
    /// `OnPaint`: after the figure is drawn.
    pub on_paint: PaintEvent<PaintArgs>,
}

impl Default for Shape {
    fn default() -> Self {
        Shape {
            ctl: ControlBase::with_size(65, 65),
            shape: ShapeType::Rectangle,
            pen: Pen::default(),
            brush: Brush::default(),
            on_shape_points: PaintEvent::new(),
            on_shape_click: Event::new(),
            on_paint: PaintEvent::new(),
        }
    }
}

impl Shape {
    crate::property! {
        /// `Shape`: the geometric figure drawn.
        shape, set_shape: ShapeType => Dirty::PAINT;
    }
    /// `Pen`.
    pub fn pen(&self) -> &Pen {
        &self.pen
    }
    /// `Pen`, to change (repaints).
    pub fn pen_mut(&mut self) -> &mut Pen {
        self.ctl.mark_dirty(Dirty::PAINT);
        &mut self.pen
    }
    /// `Brush`.
    pub fn brush(&self) -> &Brush {
        &self.brush
    }
    pub fn brush_mut(&mut self) -> &mut Brush {
        self.ctl.mark_dirty(Dirty::PAINT);
        &mut self.brush
    }
    /// `Brush.Color`: the fill color.
    pub fn brush_color(&self) -> Color {
        self.brush.color
    }
    pub fn set_brush_color(&mut self, v: Color) {
        self.brush_mut().color = v;
    }
    /// `Pen.Color`: the outline color.
    pub fn pen_color(&self) -> Color {
        self.pen.color
    }
    pub fn set_pen_color(&mut self, v: Color) {
        self.pen_mut().color = v;
    }
    /// `Pen.Width`: the outline thickness; 0 draws no outline.
    pub fn pen_width(&self) -> i32 {
        self.pen.width
    }
    pub fn set_pen_width(&mut self, v: i32) {
        self.pen_mut().width = v;
    }

    /// The rectangle the figure is drawn in (square for the square kinds).
    fn figure_rect(&self) -> Rect {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        if matches!(
            self.shape,
            ShapeType::Square
                | ShapeType::RoundSquare
                | ShapeType::Circle
                | ShapeType::SquaredDiamond
        ) {
            let s = r.width().min(r.height());
            return Rect::bounds((r.width() - s) / 2, (r.height() - s) / 2, s, s);
        }
        r
    }

    /// The corners of a polygon kind inside `l, t, r, b`.
    fn polygon_points(&self, l: f64, t: f64, r: f64, b: f64, polygon: &[Point]) -> Vec<PointF> {
        let (cx, cy) = ((l + r) / 2.0, (t + b) / 2.0);
        match self.shape {
            ShapeType::Diamond | ShapeType::SquaredDiamond => {
                vec![(cx, t), (r, cy), (cx, b), (l, cy)]
            }
            ShapeType::Triangle => vec![(cx, t), (r, b), (l, b)],
            ShapeType::TriangleDown => vec![(l, t), (r, t), (cx, b)],
            ShapeType::TriangleLeft => vec![(l, cy), (r, t), (r, b)],
            ShapeType::TriangleRight => vec![(l, t), (r, cy), (l, b)],
            ShapeType::Star | ShapeType::StarDown => {
                let down = self.shape == ShapeType::StarDown;
                let (rx, ry) = ((r - l) / 2.0, (b - t) / 2.0);
                (0..10)
                    .map(|i| {
                        let a = std::f64::consts::PI * (i as f64 / 5.0)
                            + if down {
                                std::f64::consts::FRAC_PI_2
                            } else {
                                -std::f64::consts::FRAC_PI_2
                            };
                        let k = if i % 2 == 0 { 1.0 } else { 0.382 };
                        (cx + rx * k * a.cos(), cy + ry * k * a.sin())
                    })
                    .collect()
            }
            _ => polygon.iter().map(|p| (p.x as f64, p.y as f64)).collect(),
        }
    }

    /// The figure's outline for filling and hit testing.
    fn figure_path(&self, r: Rect, polygon: &[Point]) -> Vec<PointF> {
        let (l, t, rr, b) = (r.left as f64, r.top as f64, r.right as f64, r.bottom as f64);
        match self.shape {
            ShapeType::Rectangle | ShapeType::Square => vec![(l, t), (rr, t), (rr, b), (l, b)],
            ShapeType::RoundRect | ShapeType::RoundSquare => {
                let rad = (r.width().min(r.height()) as f64 / 4.0).max(1.0);
                round_rect_path(l, t, rr, b, rad, rad)
            }
            ShapeType::Ellipse | ShapeType::Circle => ellipse_path(l, t, rr, b),
            _ => self.polygon_points(l, t, rr, b, polygon),
        }
    }

    /// Whether `p` (client coordinates) is inside the figure.
    pub fn hit_test(&self, p: Point) -> bool {
        let path = vec![self.figure_path(self.figure_rect(), &[])];
        let mut xs = Vec::new();
        crossings(&path, p.y as f64 + 0.5, &mut xs);
        let x = p.x as f64 + 0.5;
        inside_runs(&xs, FillRule::NonZero)
            .iter()
            .any(|(a, b)| x >= *a && x < *b)
    }
}

/// Registers `ShapePointsArgs` as a paint-time argument type.
pub(crate) fn register_shape_classes(_classes: &mut crate::component::ClassRegistry) {
    crate::event::register_paint_args_type::<ShapePointsArgs>("ccl::extctrls::ShapePointsArgs");
}

crate::impl_component!(Shape, class = "Shape", control = ctl);
impl Component for Shape {}

impl Control for Shape {
    fn accepts_children(&self) -> bool {
        false
    }
    fn can_focus(&self) -> bool {
        false
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl_mut().on_mouse_down, app, self, args);
        if self.on_shape_click.is_assigned() && self.hit_test(Point::new(args.x, args.y)) {
            crate::fire!(self.on_shape_click, app, self, &mut ());
        }
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        let full = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(full, info.color);
        let r = self.figure_rect();
        if c.character_cell().is_some() {
            c.frame_rect(r, self.pen.color);
            return;
        }
        let mut polygon = Vec::new();
        if self.shape == ShapeType::Polygon && self.on_shape_points.is_assigned() {
            let mut args = ShapePointsArgs {
                rect: r,
                points: Vec::new(),
            };
            self.on_shape_points.fire(app, self, c, &mut args);
            polygon = args.points;
        }
        let mut p = Painter::new(c);
        p.pen = self.pen.clone();
        // The Material look: the default black pen is the outline tone, 2 dp.
        if crate::visuals::ml::on() && self.pen.color == Color::BLACK {
            p.pen.color = crate::visuals::ml::outline();
            p.pen.width = p.pen.width.max(2);
        }
        p.brush = self.brush.clone();
        // The Material look: the default white brush is the tonal fill (a white disc in the dark theme is glaring).
        if crate::visuals::ml::on()
            && self.brush.color == Color::WHITE
            && self.brush.style == crate::graphics::BrushStyle::Solid
        {
            p.brush.color = crate::visuals::ml::tonal();
        }
        match self.shape {
            ShapeType::Rectangle | ShapeType::Square => p.rectangle(r),
            ShapeType::RoundRect | ShapeType::RoundSquare => {
                let d = r.width().min(r.height()) / 2;
                p.round_rect(r, d, d);
            }
            ShapeType::Ellipse | ShapeType::Circle => p.ellipse(r),
            _ => {
                p.fill_with_brush(&[self.figure_path(r, &polygon)], FillRule::NonZero);
                // The outline inside the figure's rectangle.
                let h = self.pen.width.max(1) as f64 / 2.0;
                let inner = if self.shape == ShapeType::Polygon {
                    polygon
                        .iter()
                        .map(|q| (q.x as f64 + 0.5, q.y as f64 + 0.5))
                        .collect()
                } else {
                    self.polygon_points(
                        r.left as f64 + h,
                        r.top as f64 + h,
                        r.right as f64 - h,
                        r.bottom as f64 - h,
                        &[],
                    )
                };
                p.stroke(&inner, true, &[]);
            }
        }
        if self.on_paint.is_assigned() {
            self.on_paint.fire(app, self, c, &mut PaintArgs::new(info));
        }
    }
}

crate::published! {
    impl Shape {
        @base ctl;
        Shape: Ident (shape, set_shape);
        Brush: Object (brush, brush_mut);
        Pen: Object (pen, pen_mut);
        // The names before `Pen`/`Brush` were objects, still read.
        #[nostore] BrushColor: Color { get(s) s.brush.color; set(s, v) s.set_brush_color(v); }
        #[nostore] PenColor: Color { get(s) s.pen.color; set(s, v) s.set_pen_color(v); }
        #[nostore] PenWidth: Int { get(s) s.pen.width; set(s, v) { let w: i32 = v; s.set_pen_width(w) }; }
        OnShapePoints: Event (on_shape_points);
        OnShapeClick: Event (on_shape_click);
        OnPaint: Event (on_paint);
    }
}
