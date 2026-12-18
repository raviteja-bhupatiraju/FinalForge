use ccl::graphics::{Canvas, Image, ImageFilter, PenStyle};
use ccl::ownerdraw::PaintArgs;
use ccl::types::{Color, Point, Rect};

#[cfg(test)]
#[path = "render_tests.rs"]
mod tests;

#[derive(Default)]
pub(super) struct Drawing {
    pub points: Vec<Option<f64>>,
    pub image: Option<Image>,
    pub fit: bool,
}

pub(super) fn plot(canvas: &mut dyn Canvas, args: &PaintArgs, points: &[Option<f64>], dark: bool) {
    let color = if dark {
        Color::Rgb(215, 220, 230)
    } else {
        Color::Rgb(40, 45, 55)
    };
    let values: Vec<_> = points.iter().flatten().copied().collect();
    if values.is_empty() {
        canvas.text_out(
            Point::new(16, 16),
            "Choose a numeric column. Missing values leave gaps in the plot.",
            &args.font,
            color,
        );
        return;
    }
    let low = values.iter().copied().fold(f64::INFINITY, f64::min);
    let high = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let labels = [high, low].map(|value| {
        if value != 0.0 && !(0.001..1e6).contains(&value.abs()) {
            format!("{value:e}")
        } else {
            value.to_string()
        }
    });
    let axis_width = labels
        .iter()
        .map(|label| canvas.text_extent(label, &args.font).cx + 12)
        .max()
        .unwrap_or(80)
        .max(80);
    let area = Rect::new(
        axis_width,
        24,
        (args.rect.right - 20).max(axis_width + 1),
        (args.rect.bottom - 32).max(25),
    );
    canvas.line(
        Point::new(area.left, area.top),
        Point::new(area.left, area.bottom),
        color,
        PenStyle::Solid,
    );
    canvas.line(
        Point::new(area.left, area.bottom),
        Point::new(area.right, area.bottom),
        color,
        PenStyle::Solid,
    );
    canvas.text_out(Point::new(4, area.top), &labels[0], &args.font, color);
    canvas.text_out(
        Point::new(4, area.bottom - 16),
        &labels[1],
        &args.font,
        color,
    );
    canvas.text_out(
        Point::new(area.left, area.bottom + 8),
        "Loaded page index",
        &args.font,
        color,
    );
    let mut previous = None;
    let span = high - low;
    for (index, value) in points.iter().enumerate() {
        let Some(value) = value else {
            previous = None;
            continue;
        };
        let ratio = if high == low {
            0.5
        } else if span.is_finite() && span != 0.0 {
            (*value - low) / span
        } else {
            (*value / 2.0 - low / 2.0) / (high / 2.0 - low / 2.0)
        };
        let point = Point::new(
            area.left
                + (index as f64 / points.len().saturating_sub(1).max(1) as f64
                    * f64::from(area.width())) as i32,
            area.bottom - (ratio * f64::from(area.height())) as i32,
        );
        let blue = Color::Rgb(65, 150, 240);
        if let Some(last) = previous {
            canvas.line(last, point, blue, PenStyle::Solid);
        }
        canvas.fill_rect(Rect::bounds(point.x - 2, point.y - 2, 4, 4), blue);
        previous = Some(point);
    }
}

pub(super) fn image(canvas: &mut dyn Canvas, args: &PaintArgs, drawing: &Drawing) {
    let Some(image) = &drawing.image else {
        canvas.text_out(
            Point::new(12, 12),
            "Load byte values, set dimensions and pixel format, then Render.",
            &args.font,
            Color::Rgb(130, 135, 145),
        );
        return;
    };
    let scale = if drawing.fit {
        (f64::from(args.rect.width()) / f64::from(image.width))
            .min(f64::from(args.rect.height()) / f64::from(image.height))
    } else {
        f64::from(args.rect.width()) / f64::from(image.width)
    };
    let w = (f64::from(image.width) * scale).max(1.0) as i32;
    let h = (f64::from(image.height) * scale).max(1.0) as i32;
    let dest = Rect::bounds(0, 0, w, h);
    for y in (0..h).step_by(12) {
        for x in (0..w).step_by(12) {
            let shade = if (x / 12 + y / 12) % 2 == 0 { 180 } else { 220 };
            canvas.fill_rect(
                Rect::bounds(x, y, 12.min(w - x), 12.min(h - y)),
                Color::Rgb(shade, shade, shade),
            );
        }
    }
    canvas.draw_image_ex(
        dest,
        image,
        Rect::bounds(0, 0, image.width, image.height),
        255,
        ImageFilter::Nearest,
    );
}
