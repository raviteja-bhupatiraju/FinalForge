//! Where a hint window goes: beside the control that owns it, never over it.
//!
//! A hint that covers its owner (or the list a drop-down opens) is in the way of the click it was meant to
//! help with.  [`place`] is pure and works in any unit (logical pixels, device pixels, character cells), as long
//! as every argument uses the same one.

use crate::types::{Point, Rect, Size};

/// The tallest owner a hint keeps clear of (logical pixels).  A taller control (a memo, a canvas) is a
/// surface, not a button: its hint stays beside the pointer.
pub const MAX_OWNER_HEIGHT: i32 = 64;
/// The gap between an owner and its hint (logical pixels).
pub const GAP: i32 = 4;
/// The height of the pointer image, below its hot spot, that a pointer-only hint clears (logical pixels).
pub const POINTER_HEIGHT: i32 = 16;

/// What a hint is anchored to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HintAnchor {
    /// The owner's rectangle in the form's client coordinates; `None` for a hint of a place (the pointer).
    pub owner: Option<Rect>,
    /// The pointer in the form's client coordinates.
    pub pointer: Point,
    /// The owner opens a list below itself: that side stays clear, so the hint goes above.
    pub drop_down: bool,
}

impl HintAnchor {
    /// A hint of the place under the pointer.
    pub fn at(pointer: Point) -> Self {
        HintAnchor {
            owner: None,
            pointer,
            drop_down: false,
        }
    }

    /// The same anchor moved by `(dx, dy)` (client coordinates to screen coordinates).
    pub fn offset(&self, dx: i32, dy: i32) -> Self {
        HintAnchor {
            owner: self.owner.map(|r| r.offset(dx, dy)),
            pointer: self.pointer.offset(dx, dy),
            drop_down: self.drop_down,
        }
    }

    /// The same anchor with every coordinate mapped by `f` (a unit change); rectangles map by corners.
    pub fn map(&self, f: impl Fn(i32) -> i32) -> Self {
        HintAnchor {
            owner: self
                .owner
                .map(|r| Rect::new(f(r.left), f(r.top), f(r.right), f(r.bottom))),
            pointer: Point::new(f(self.pointer.x), f(self.pointer.y)),
            drop_down: self.drop_down,
        }
    }

    /// The same anchor in character cells of `cell` pixels: the owner covers every cell it touches.
    pub fn to_cells(&self, cell: Size) -> Self {
        let (cx, cy) = (cell.cx.max(1), cell.cy.max(1));
        HintAnchor {
            owner: self.owner.map(|r| {
                Rect::new(
                    r.left.div_euclid(cx),
                    r.top.div_euclid(cy),
                    (r.right + cx - 1).div_euclid(cx),
                    (r.bottom + cy - 1).div_euclid(cy),
                )
            }),
            pointer: Point::new(self.pointer.x.div_euclid(cx), self.pointer.y.div_euclid(cy)),
            drop_down: self.drop_down,
        }
    }

    /// The rectangle to keep clear: the owner, or a rectangle under the pointer's hot spot.
    pub fn keep_clear(&self, pointer_height: i32) -> Rect {
        self.owner.unwrap_or_else(|| {
            Rect::new(
                self.pointer.x,
                self.pointer.y,
                self.pointer.x + 1,
                self.pointer.y + pointer_height,
            )
        })
    }
}

fn hint_at(x: i32, y: i32, size: Size) -> Rect {
    Rect::bounds(x, y, size.cx, size.cy)
}

/// Moves a rectangle of `size` with its top-left at `(x, y)` so it lies inside `area` (its top-left wins when it
/// is larger than `area`).
fn clamp_inside(x: i32, y: i32, size: Size, area: Rect) -> Rect {
    let x = x.min(area.right - size.cx).max(area.left);
    let y = y.min(area.bottom - size.cy).max(area.top);
    hint_at(x, y, size)
}

fn inside(r: Rect, area: Rect) -> bool {
    r.left >= area.left && r.top >= area.top && r.right <= area.right && r.bottom <= area.bottom
}

/// The hint rectangle of a hint of `size` for `anchor` on a screen whose usable part is `area`, `gap` apart from
/// what it keeps clear (`pointer_height` is the clear height below the pointer for a hint without an owner).
///
/// Rules, in order: the hint is below the owner when that fits, else above it; a drop-down's hint is above when
/// that fits (the list opens below), else below; when neither fits it goes beside the owner (right, then left);
/// when nothing fits it is put on the side with more room and clamped on screen.  Horizontally it starts at the
/// pointer, shifted left so it ends at the owner's right edge when it is narrower than the owner and would
/// pass it, and always lies inside `area`.
pub fn place(anchor: &HintAnchor, size: Size, area: Rect, gap: i32, pointer_height: i32) -> Rect {
    let keep = anchor.keep_clear(pointer_height);
    let mut x = anchor.pointer.x;
    if anchor.owner.is_some() && size.cx <= keep.width() {
        x = x.min(keep.right - size.cx);
    }
    x = x.min(area.right - size.cx).max(area.left);
    let below = hint_at(x, keep.bottom + gap, size);
    let above = hint_at(x, keep.top - gap - size.cy, size);
    let vertical = if anchor.drop_down {
        [above, below]
    } else {
        [below, above]
    };
    if let Some(r) = vertical.into_iter().find(|r| inside(*r, area)) {
        return r;
    }
    let y = (anchor.pointer.y - size.cy / 2)
        .min(keep.bottom)
        .max(keep.top - size.cy);
    let sides = [
        hint_at(keep.right + gap, y, size),
        hint_at(keep.left - gap - size.cx, y, size),
    ];
    if let Some(r) = sides.into_iter().find(|r| inside(*r, area)) {
        return clamp_inside(r.left, r.top, size, area);
    }
    // No clear spot: the side with more room, as close as the screen allows.
    let room_below = area.bottom - keep.bottom;
    let room_above = keep.top - area.top;
    let r = if room_below >= room_above {
        below
    } else {
        above
    };
    clamp_inside(r.left, r.top, size, area)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect::new(0, 0, 1000, 800);
    const HINT: Size = Size { cx: 200, cy: 24 };

    fn owner(l: i32, t: i32, r: i32, b: i32, p: Point) -> HintAnchor {
        HintAnchor {
            owner: Some(Rect::new(l, t, r, b)),
            pointer: p,
            drop_down: false,
        }
    }

    fn apart(a: Rect, b: Rect) -> bool {
        a.intersect(&b).is_empty()
    }

    #[test]
    fn below_the_owner_with_a_gap() {
        let a = owner(100, 100, 300, 122, Point::new(150, 110));
        let r = place(&a, HINT, AREA, GAP, POINTER_HEIGHT);
        // As wide as the owner: the right edges line up.
        assert_eq!(r, Rect::bounds(100, 126, 200, 24));
    }

    #[test]
    fn bottom_edge_goes_above() {
        // A status bar row at the bottom of the screen.
        let a = owner(700, 776, 900, 800, Point::new(800, 790));
        let r = place(&a, HINT, AREA, GAP, POINTER_HEIGHT);
        assert_eq!(r.bottom, 776 - GAP);
        assert!(apart(r, a.owner.unwrap()));
        assert!(!r.contains(a.pointer));
        assert!(inside(r, AREA));
    }

    #[test]
    fn bottom_right_control_aligns_right_edges() {
        let a = owner(820, 776, 1000, 800, Point::new(990, 788));
        let r = place(&a, HINT, AREA, GAP, POINTER_HEIGHT);
        assert_eq!(r.right, 1000);
        assert_eq!(r.bottom, 772);
        assert!(inside(r, AREA) && apart(r, a.owner.unwrap()));
    }

    #[test]
    fn narrow_owner_with_wide_hint_stays_on_screen() {
        let a = owner(960, 776, 1000, 800, Point::new(980, 788));
        let r = place(&a, Size::new(300, 24), AREA, GAP, POINTER_HEIGHT);
        assert!(inside(r, AREA) && apart(r, a.owner.unwrap()));
    }

    #[test]
    fn drop_down_hint_is_above_so_the_list_stays_clear() {
        let mut a = owner(100, 300, 300, 322, Point::new(150, 310));
        a.drop_down = true;
        let r = place(&a, HINT, AREA, GAP, POINTER_HEIGHT);
        assert_eq!(r.bottom, 296);
    }

    #[test]
    fn drop_down_at_the_top_falls_back_below() {
        let mut a = owner(0, 0, 200, 22, Point::new(10, 10));
        a.drop_down = true;
        let r = place(&a, HINT, AREA, GAP, POINTER_HEIGHT);
        assert_eq!(r.top, 26);
        assert!(apart(r, a.owner.unwrap()));
    }

    #[test]
    fn top_left_control() {
        let a = owner(0, 0, 80, 22, Point::new(2, 2));
        let r = place(&a, HINT, AREA, GAP, POINTER_HEIGHT);
        assert_eq!((r.left, r.top), (2, 26));
        assert!(!r.contains(a.pointer));
    }

    #[test]
    fn taller_than_above_and_below_goes_beside() {
        let area = Rect::new(0, 0, 600, 100);
        let a = owner(100, 40, 200, 62, Point::new(150, 50));
        let r = place(&a, Size::new(150, 60), area, GAP, POINTER_HEIGHT);
        assert!(apart(r, a.owner.unwrap()), "{r:?}");
        assert!(inside(r, area));
        assert!(!r.contains(a.pointer));
    }

    #[test]
    fn tiny_screen_keeps_the_hint_on_screen_as_far_as_it_fits() {
        let area = Rect::new(0, 0, 100, 30);
        let a = owner(10, 5, 90, 25, Point::new(50, 15));
        let r = place(&a, Size::new(150, 60), area, GAP, POINTER_HEIGHT);
        assert_eq!((r.left, r.top), (0, 0));
    }

    #[test]
    fn pointer_only_hint_is_below_the_pointer_or_above_it() {
        let a = HintAnchor::at(Point::new(300, 200));
        let r = place(&a, HINT, AREA, GAP, POINTER_HEIGHT);
        assert_eq!((r.left, r.top), (300, 220));
        let a = HintAnchor::at(Point::new(300, 790));
        let r = place(&a, HINT, AREA, GAP, POINTER_HEIGHT);
        assert_eq!(r.bottom, 786);
        let a = HintAnchor::at(Point::new(990, 100));
        assert_eq!(place(&a, HINT, AREA, GAP, POINTER_HEIGHT).right, 1000);
    }

    #[test]
    fn never_covers_the_owner_for_a_grid_of_cases() {
        let sizes = [Size::new(40, 20), HINT, Size::new(400, 60)];
        for &(l, t) in &[
            (0, 0),
            (500, 0),
            (900, 0),
            (0, 400),
            (450, 389),
            (900, 778),
            (0, 778),
        ] {
            for s in sizes {
                let o = Rect::bounds(l, t, 100, 22);
                for drop_down in [false, true] {
                    let a = HintAnchor {
                        owner: Some(o),
                        pointer: Point::new(l + 50, t + 11),
                        drop_down,
                    };
                    let r = place(&a, s, AREA, GAP, POINTER_HEIGHT);
                    assert!(apart(r, o), "{o:?} {s:?} {drop_down}: {r:?}");
                    assert!(inside(r, AREA), "{o:?} {s:?}: {r:?}");
                    assert!(!r.contains(a.pointer));
                }
            }
        }
    }
}
