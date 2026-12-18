//! The geometry of overlay marks in device pixels, independent of the
//! platform (the Win32 widgetset places, shapes and repaints marks with
//! it).
//!
//! CCL coordinates are logical; at a fractional scale (125% display
//! scaling) a logical edge falls between device pixels.  One mapping is
//! used for everything about a mark, so the window, its region and the
//! area repainted when it moves cannot disagree: left/top edges floor,
//! right/bottom edges ceil (the device rectangle always contains the
//! scaled logical one, and mapping is monotonic).  At scale 1 it is the
//! identity.

use crate::controls::MarkStyle;
use crate::types::Rect;

/// Slack for a scale like 1.1 whose products are not exact in binary.
const EPS: f64 = 1e-6;

/// A logical left/top edge in device pixels.
pub fn dev_floor(scale: f64, v: i32) -> i32 {
    (v as f64 * scale + EPS).floor() as i32
}

/// A logical right/bottom edge in device pixels.
pub fn dev_ceil(scale: f64, v: i32) -> i32 {
    (v as f64 * scale - EPS).ceil() as i32
}

/// A logical rectangle in device pixels: the smallest device rectangle
/// that contains the scaled one.
pub fn device_rect(scale: f64, r: Rect) -> Rect {
    Rect::new(
        dev_floor(scale, r.left),
        dev_floor(scale, r.top),
        dev_ceil(scale, r.right),
        dev_ceil(scale, r.bottom),
    )
}

/// How far (device pixels) the pixels of a mark can reach past its
/// footprint: a pixel of antialiasing, the rounding of the edge, and one
/// more.
pub fn stale_margin(scale: f64) -> i32 {
    2.max(scale.ceil() as i32 + 1)
}

/// The window rectangle of a mark whose logical rectangle (in the
/// parent's client coordinates, offset included) is `rect`, in device
/// pixels: never empty, and a hairline is one device pixel thick.
pub fn footprint(scale: f64, rect: Rect, style: &MarkStyle) -> Rect {
    let d = device_rect(scale, rect);
    let vertical = rect.height() > rect.width();
    let thin = |at_end: bool| {
        if vertical {
            let x = if at_end { d.right - 1 } else { d.left };
            Rect::new(x, d.top, x + 1, d.bottom.max(d.top + 1))
        } else {
            let y = if at_end { d.bottom - 1 } else { d.top };
            Rect::new(d.left, y, d.right.max(d.left + 1), y + 1)
        }
    };
    match style {
        MarkStyle::Fill | MarkStyle::Label { .. } => Rect::new(
            d.left,
            d.top,
            d.right.max(d.left + 1),
            d.bottom.max(d.top + 1),
        ),
        MarkStyle::Hairline { at_end } => thin(*at_end),
        MarkStyle::Dashed => thin(false),
    }
}

/// What must be repainted in the parent for a mark that was at `rect`
/// (logical, offset included) to leave no pixel behind: its footprint
/// plus the margin.
pub fn stale_rect(scale: f64, rect: Rect, style: &MarkStyle) -> Rect {
    let m = stale_margin(scale);
    footprint(scale, rect, style).inflate(m, m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Color;

    const SCALES: [f64; 6] = [1.0, 1.25, 1.5, 1.75, 2.0, 1.1];

    fn contains(outer: Rect, inner: Rect) -> bool {
        outer.left <= inner.left
            && outer.top <= inner.top
            && outer.right >= inner.right
            && outer.bottom >= inner.bottom
    }

    fn rects() -> Vec<Rect> {
        let mut v = Vec::new();
        for l in [-3, 0, 1, 7, 13, 101] {
            for t in [-1, 0, 2, 9, 57] {
                for w in [0, 1, 2, 3, 6, 7, 19, 120] {
                    for h in [0, 1, 4, 5, 8, 33] {
                        v.push(Rect::bounds(l, t, w, h));
                    }
                }
            }
        }
        v
    }

    fn styles() -> Vec<MarkStyle> {
        vec![
            MarkStyle::Fill,
            MarkStyle::Hairline { at_end: false },
            MarkStyle::Hairline { at_end: true },
            MarkStyle::Dashed,
            MarkStyle::Label {
                text: "x".into(),
                text_color: Color::default(),
                size: 9,
            },
        ]
    }

    #[test]
    fn identity_at_100_percent() {
        for r in rects() {
            assert_eq!(device_rect(1.0, r), r);
        }
        assert_eq!(stale_margin(1.0), 2);
    }

    #[test]
    fn device_rect_contains_scaled_rect() {
        for s in SCALES {
            for r in rects() {
                let d = device_rect(s, r);
                assert!(
                    d.left as f64 <= r.left as f64 * s + 1e-9
                        && d.top as f64 <= r.top as f64 * s + 1e-9
                );
                assert!(
                    d.right as f64 >= r.right as f64 * s - 1e-9
                        && d.bottom as f64 >= r.bottom as f64 * s - 1e-9
                );
                // Never more than a pixel past the scaled edge.
                assert!(r.left as f64 * s - d.left as f64 <= 1.0 + 1e-6);
                assert!(d.right as f64 - r.right as f64 * s <= 1.0 + 1e-6);
            }
        }
    }

    #[test]
    fn mapping_is_monotonic_and_touching_rects_touch() {
        for s in SCALES {
            for v in -50..200 {
                assert!(dev_floor(s, v) <= dev_floor(s, v + 1));
                assert!(dev_ceil(s, v) <= dev_ceil(s, v + 1));
                // A shared logical edge: the rects overlap by at most the rounding.
                assert!(dev_ceil(s, v) - dev_floor(s, v) <= 1);
            }
        }
    }

    #[test]
    fn footprint_is_never_empty_and_inside_the_device_rect_plus_one() {
        for s in SCALES {
            for st in styles() {
                for r in rects() {
                    let f = footprint(s, r, &st);
                    assert!(f.width() >= 1 && f.height() >= 1);
                    let d = device_rect(s, r);
                    assert!(contains(d.inflate(1, 1), f), "{s} {r:?} {st:?}");
                    if matches!(st, MarkStyle::Hairline { .. } | MarkStyle::Dashed) {
                        let thin = if r.height() > r.width() {
                            f.width()
                        } else {
                            f.height()
                        };
                        assert_eq!(thin, 1);
                    }
                }
            }
        }
    }

    #[test]
    fn stale_rect_covers_old_footprint_with_antialiasing_bleed() {
        for s in SCALES {
            for st in styles() {
                for r in rects() {
                    let f = footprint(s, r, &st);
                    let st_r = stale_rect(s, r, &st);
                    // One pixel of bleed on every side is inside.
                    assert!(contains(st_r, f.inflate(1, 1)), "{s} {r:?}");
                    assert!(contains(st_r, f.inflate(stale_margin(s), stale_margin(s))));
                }
            }
        }
    }

    #[test]
    fn marks_moving_a_logical_pixel_at_a_time_are_covered() {
        for s in SCALES {
            for st in styles() {
                for (dx, dy) in [(1, 0), (0, 1), (-1, 0), (0, -1), (1, 1)] {
                    let mut prev = Rect::bounds(10, 10, 6, 6);
                    for step in 0..40 {
                        // The origin (client offset) changes too, by a logical pixel now and then.
                        let off = (step / 7, step / 11);
                        let cur = prev.offset(dx, dy);
                        let old_fp = footprint(s, prev.offset(off.0, off.1), &st);
                        // The previous footprint (old rect, old offset) is inside the stale rect.
                        assert!(contains(
                            stale_rect(s, prev.offset(off.0, off.1), &st),
                            old_fp
                        ));
                        // The new footprint stays within a logical pixel + margin of the old one,
                        // so the old pixels are all repainted or covered by the new window.
                        let new_fp = footprint(s, cur.offset(off.0, off.1), &st);
                        let m = stale_margin(s);
                        let slack = s.ceil() as i32 + 1;
                        assert!(slack <= m);
                        assert!(
                            new_fp.left >= old_fp.left - slack
                                && new_fp.right <= old_fp.right + slack
                        );
                        prev = cur;
                    }
                }
            }
        }
    }
}
