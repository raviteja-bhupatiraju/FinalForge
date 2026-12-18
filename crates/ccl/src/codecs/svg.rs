//! SVG through `resvg` (`image-svg`), rendered at its own size.

use crate::graphics::Image;
use crate::picture::ImageFormat;

/// A decoder for [`crate::picture::register_decoder`].
pub fn decode(bytes: &[u8], format: ImageFormat) -> Option<Image> {
    if format != ImageFormat::Svg {
        return None;
    }
    render(bytes, None)
}

/// `bytes` rendered `size` pixels wide and high (keeping the aspect
/// ratio), or at the document's size.
pub fn render(bytes: &[u8], size: Option<(u32, u32)>) -> Option<Image> {
    let tree = resvg::usvg::Tree::from_data(bytes, &resvg::usvg::Options::default()).ok()?;
    let s = tree.size();
    let (w, h) = size.unwrap_or((s.width().ceil() as u32, s.height().ceil() as u32));
    if !s.width().is_finite()
        || !s.height().is_finite()
        || s.width() <= 0.0
        || s.height() <= 0.0
        || !super::size_ok(w.into(), h.into())
    {
        return None;
    }
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w.max(1), h.max(1))?;
    let scale = (w as f32 / s.width()).min(h as f32 / s.height());
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    // tiny-skia is premultiplied.
    let rgba: Vec<u8> = pixmap
        .data()
        .chunks(4)
        .flat_map(|c| {
            let a = c[3] as u32;
            let un = |v: u8| {
                (v as u32 * 255 + a / 2)
                    .checked_div(a)
                    .map_or(0, |v| v.min(255) as u8)
            };
            [un(c[0]), un(c[1]), un(c[2]), c[3]]
        })
        .collect();
    Some(super::from_rgba(pixmap.width(), pixmap.height(), &rgba))
}
