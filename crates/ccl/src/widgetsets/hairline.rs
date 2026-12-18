//! The device pixels of a one-logical-pixel frame, independent of the
//! platform (the Win32 canvas draws `frame_rect` with it).
//!
//! CCL coordinates are logical.  Mapping both edges of a one-pixel-wide
//! logical rectangle gives one or two device pixels depending on where it
//! lies at 125 %, 150 % and 175 % (the edges round on their own), so a
//! border came out thicker on some sides than on others.  A frame instead
//! has one thickness on all four sides: the whole device pixels of the
//! scale, rounded down, at least one (1 px at 100-175 %, 2 px at 200 %),
//! and its outer edge is where the logical rectangle's edge maps to.

use crate::types::Rect;

/// Slack for a scale like 1.1 whose products are not exact in binary.
const EPS: f64 = 1e-6;

/// A logical coordinate in device pixels (rounded, like the canvas).
pub fn dev(scale: f64, v: i32) -> i32 {
    (v as f64 * scale).round() as i32
}

/// The thickness, in device pixels, of a one-logical-pixel line.
pub fn thickness(scale: f64) -> i32 {
    ((scale + EPS).floor() as i32).max(1)
}

/// The device rectangles (up to four, not overlapping) of the one-pixel
/// frame around logical rectangle `r`.  A rectangle too small to have an
/// inside is one filled rectangle.  Empty for an empty `r`.
pub fn frame_rects(scale: f64, r: Rect) -> Vec<Rect> {
    if r.width() <= 0 || r.height() <= 0 {
        return Vec::new();
    }
    let (l, t, rt, b) = (
        dev(scale, r.left),
        dev(scale, r.top),
        dev(scale, r.right),
        dev(scale, r.bottom),
    );
    let w = thickness(scale);
    if rt - l <= 2 * w || b - t <= 2 * w {
        return vec![Rect::new(l, t, rt, b)];
    }
    vec![
        Rect::new(l, t, rt, t + w),
        Rect::new(l, b - w, rt, b),
        Rect::new(l, t + w, l + w, b - w),
        Rect::new(rt - w, t + w, rt, b - w),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCALES: [f64; 7] = [1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];

    #[test]
    fn thickness_is_whole_device_pixels() {
        let t: Vec<i32> = SCALES.iter().map(|s| thickness(*s)).collect();
        assert_eq!(t, [1, 1, 1, 1, 2, 2, 3]);
        assert_eq!(thickness(0.5), 1);
        // 1.1 * 10 style products are not exact in binary.
        assert_eq!(thickness(96.0 * 2.0 / 96.0), 2);
    }

    #[test]
    fn every_side_has_the_same_thickness_at_every_position() {
        for s in SCALES {
            let w = thickness(s);
            for x in 0..12 {
                for y in 0..12 {
                    let r = Rect::bounds(x, y, 9 + x % 3, 7 + y % 4);
                    let e = frame_rects(s, r);
                    assert_eq!(e.len(), 4, "{s} {r:?}");
                    assert_eq!(e[0].height(), w);
                    assert_eq!(e[1].height(), w);
                    assert_eq!(e[2].width(), w);
                    assert_eq!(e[3].width(), w);
                }
            }
        }
    }

    #[test]
    fn the_frame_is_flush_with_the_mapped_rectangle_and_has_no_overlap() {
        for s in SCALES {
            let r = Rect::new(3, 5, 40, 29);
            let e = frame_rects(s, r);
            let (l, t, rt, b) = (dev(s, 3), dev(s, 5), dev(s, 40), dev(s, 29));
            assert_eq!((e[0].left, e[0].top, e[0].right), (l, t, rt));
            assert_eq!((e[1].left, e[1].bottom, e[1].right), (l, b, rt));
            assert_eq!(e[2].left, l);
            assert_eq!(e[3].right, rt);
            // Sum of the areas equals the ring's area: nothing drawn twice.
            let area: i32 = e.iter().map(|q| q.width() * q.height()).sum();
            let w = thickness(s);
            assert_eq!(
                area,
                (rt - l) * (b - t) - (rt - l - 2 * w) * (b - t - 2 * w),
                "scale {s}"
            );
        }
    }

    #[test]
    fn scale_one_is_the_identity_and_small_frames_fill() {
        let e = frame_rects(1.0, Rect::new(0, 0, 4, 3));
        assert_eq!(
            e,
            vec![
                Rect::new(0, 0, 4, 1),
                Rect::new(0, 2, 4, 3),
                Rect::new(0, 1, 1, 2),
                Rect::new(3, 1, 4, 2)
            ]
        );
        assert_eq!(
            frame_rects(1.0, Rect::new(0, 0, 2, 2)),
            vec![Rect::new(0, 0, 2, 2)]
        );
        assert!(frame_rects(1.5, Rect::new(2, 2, 2, 9)).is_empty());
    }
}
