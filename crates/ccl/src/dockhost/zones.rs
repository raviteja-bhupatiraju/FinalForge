//! Where a dragged tab lands: the hit test of the drop zones of a set of groups, and the part of
//! the screen the drop would take (the translucent preview).  Pure.
//!
//! Over a group's tab strip the tab goes into that strip.  Over its body, the middle merges the
//! tab into the group and an edge (the outer quarter next to it) splits the group on that side.
//! With several groups, the outer edge of the whole area (a thin band, at its left, right and
//! bottom) splits the whole area: the tab gets a new group along that edge.

use crate::types::{Point, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    /// The split goes into a column (stacked) for the top and the bottom.
    pub fn vertical(self) -> bool {
        matches!(self, Side::Top | Side::Bottom)
    }
    /// The new group goes before the one it splits (left, top).
    pub fn before(self) -> bool {
        matches!(self, Side::Left | Side::Top)
    }
}

/// A group on screen: its number, its rectangle (tab strip included) and the strip's height.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupArea {
    pub id: u32,
    pub rect: Rect,
    pub strip: i32,
}

impl GroupArea {
    /// The rectangle below the tab strip.
    pub fn body(&self) -> Rect {
        Rect::new(
            self.rect.left,
            (self.rect.top + self.strip).min(self.rect.bottom),
            self.rect.right,
            self.rect.bottom,
        )
    }
}

/// What a drop does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropTarget {
    /// Into the tab strip of a group (the view finds the tab it goes before).
    Strip { group: u32 },
    /// Merged into a group as a tab.
    Centre { group: u32 },
    /// A new group beside a group.
    Edge { group: u32, side: Side },
    /// A new group along an outer edge of the whole area.
    Outer { side: Side },
}

/// The part of a group's body that is an edge zone.
pub const EDGE_FRACTION: f64 = 0.25;

/// The width of the outer band of an area `len` pixels long.
pub fn outer_band(len: i32) -> i32 {
    ((f64::from(len) * 0.08) as i32).clamp(10, 28)
}

/// The union of the groups' rectangles.
pub fn bounds(groups: &[GroupArea]) -> Option<Rect> {
    let first = groups.first()?;
    Some(groups.iter().fold(first.rect, |a, g| {
        Rect::new(
            a.left.min(g.rect.left),
            a.top.min(g.rect.top),
            a.right.max(g.rect.right),
            a.bottom.max(g.rect.bottom),
        )
    }))
}

/// What a tab dropped at `pos` (all in the same coordinates) would do; `None` outside the groups.
pub fn hit_test(groups: &[GroupArea], pos: Point) -> Option<DropTarget> {
    let all = bounds(groups)?;
    if !all.contains(pos) {
        return None;
    }
    let g = groups.iter().find(|g| g.rect.contains(pos))?;
    if pos.y < g.rect.top + g.strip {
        // The strip beats the outer band, or no tab could be put in a strip at the edge.
        return Some(DropTarget::Strip { group: g.id });
    }
    if groups.len() > 1 {
        let (bx, by) = (outer_band(all.width()), outer_band(all.height()));
        if pos.x < all.left + bx {
            return Some(DropTarget::Outer { side: Side::Left });
        }
        if pos.x >= all.right - bx {
            return Some(DropTarget::Outer { side: Side::Right });
        }
        if pos.y >= all.bottom - by {
            return Some(DropTarget::Outer { side: Side::Bottom });
        }
    }
    let body = g.body();
    let (w, h) = (body.width().max(1), body.height().max(1));
    let (fx, fy) = (
        f64::from(pos.x - body.left) / f64::from(w),
        f64::from(pos.y - body.top) / f64::from(h),
    );
    let edges = [
        (fx, Side::Left),
        (1.0 - fx, Side::Right),
        (fy, Side::Top),
        (1.0 - fy, Side::Bottom),
    ];
    let (d, side) = edges
        .into_iter()
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .expect("four edges");
    Some(if d < EDGE_FRACTION {
        DropTarget::Edge { group: g.id, side }
    } else {
        DropTarget::Centre { group: g.id }
    })
}

/// The part of the screen the drop would take; `None` for a strip (the strip shows a bar).
pub fn preview(groups: &[GroupArea], target: DropTarget) -> Option<Rect> {
    let half = |r: Rect, side: Side| match side {
        Side::Left => Rect::new(r.left, r.top, r.left + r.width() / 2, r.bottom),
        Side::Right => Rect::new(r.right - r.width() / 2, r.top, r.right, r.bottom),
        Side::Top => Rect::new(r.left, r.top, r.right, r.top + r.height() / 2),
        Side::Bottom => Rect::new(r.left, r.bottom - r.height() / 2, r.right, r.bottom),
    };
    match target {
        DropTarget::Strip { .. } => None,
        DropTarget::Centre { group } => groups.iter().find(|g| g.id == group).map(GroupArea::body),
        DropTarget::Edge { group, side } => groups
            .iter()
            .find(|g| g.id == group)
            .map(|g| half(g.body(), side)),
        DropTarget::Outer { side } => {
            let all = bounds(groups)?;
            let third = |len: i32| len / 3;
            Some(match side {
                Side::Left => {
                    Rect::new(all.left, all.top, all.left + third(all.width()), all.bottom)
                }
                Side::Right => Rect::new(
                    all.right - third(all.width()),
                    all.top,
                    all.right,
                    all.bottom,
                ),
                Side::Top => Rect::new(all.left, all.top, all.right, all.top + third(all.height())),
                Side::Bottom => Rect::new(
                    all.left,
                    all.bottom - third(all.height()),
                    all.right,
                    all.bottom,
                ),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(id: u32, l: i32, t: i32, r: i32, b: i32) -> GroupArea {
        GroupArea {
            id,
            rect: Rect::new(l, t, r, b),
            strip: 24,
        }
    }

    fn one() -> Vec<GroupArea> {
        vec![area(0, 0, 0, 800, 224)]
    }

    fn two() -> Vec<GroupArea> {
        vec![area(0, 0, 0, 400, 224), area(1, 400, 0, 800, 224)]
    }

    #[test]
    fn the_strip_takes_the_tab_in() {
        assert_eq!(
            hit_test(&one(), Point::new(300, 10)),
            Some(DropTarget::Strip { group: 0 })
        );
        assert_eq!(
            hit_test(&two(), Point::new(401, 0)),
            Some(DropTarget::Strip { group: 1 })
        );
    }

    #[test]
    fn the_middle_merges_and_an_edge_splits() {
        let g = one();
        assert_eq!(
            hit_test(&g, Point::new(400, 120)),
            Some(DropTarget::Centre { group: 0 })
        );
        assert_eq!(
            hit_test(&g, Point::new(790, 120)),
            Some(DropTarget::Edge {
                group: 0,
                side: Side::Right
            })
        );
        assert_eq!(
            hit_test(&g, Point::new(5, 120)),
            Some(DropTarget::Edge {
                group: 0,
                side: Side::Left
            })
        );
        assert_eq!(
            hit_test(&g, Point::new(400, 220)),
            Some(DropTarget::Edge {
                group: 0,
                side: Side::Bottom
            })
        );
        // Just under the strip: the top edge.
        assert_eq!(
            hit_test(&g, Point::new(400, 26)),
            Some(DropTarget::Edge {
                group: 0,
                side: Side::Top
            })
        );
        // The edge begins a quarter in.
        assert_eq!(
            hit_test(&g, Point::new(199, 120)),
            Some(DropTarget::Edge {
                group: 0,
                side: Side::Left
            })
        );
        assert_eq!(
            hit_test(&g, Point::new(201, 120)),
            Some(DropTarget::Centre { group: 0 })
        );
    }

    #[test]
    fn the_corner_goes_to_the_nearer_edge() {
        let g = one();
        // Near the bottom-right corner but closer (in share) to the bottom.
        assert_eq!(
            hit_test(&g, Point::new(700, 222)),
            Some(DropTarget::Edge {
                group: 0,
                side: Side::Bottom
            })
        );
        assert_eq!(
            hit_test(&g, Point::new(799, 150)),
            Some(DropTarget::Edge {
                group: 0,
                side: Side::Right
            })
        );
    }

    #[test]
    fn with_several_groups_the_outer_band_splits_the_whole_area() {
        let g = two();
        assert_eq!(
            hit_test(&g, Point::new(3, 100)),
            Some(DropTarget::Outer { side: Side::Left })
        );
        assert_eq!(
            hit_test(&g, Point::new(797, 100)),
            Some(DropTarget::Outer { side: Side::Right })
        );
        assert_eq!(
            hit_test(&g, Point::new(300, 222)),
            Some(DropTarget::Outer { side: Side::Bottom })
        );
        // The middle seam is the inner groups' own edges, not the outer band.
        assert_eq!(
            hit_test(&g, Point::new(395, 100)),
            Some(DropTarget::Edge {
                group: 0,
                side: Side::Right
            })
        );
        assert_eq!(
            hit_test(&g, Point::new(405, 100)),
            Some(DropTarget::Edge {
                group: 1,
                side: Side::Left
            })
        );
        // A lone group has no outer band (its edge is the same).
        assert_eq!(
            hit_test(&one(), Point::new(3, 100)),
            Some(DropTarget::Edge {
                group: 0,
                side: Side::Left
            })
        );
    }

    #[test]
    fn outside_is_no_target() {
        assert_eq!(hit_test(&one(), Point::new(900, 10)), None);
        assert_eq!(hit_test(&one(), Point::new(-1, 10)), None);
        assert_eq!(hit_test(&[], Point::new(1, 1)), None);
    }

    #[test]
    fn the_preview_is_the_half_the_tab_would_take() {
        let g = one();
        let body = Rect::new(0, 24, 800, 224);
        assert_eq!(preview(&g, DropTarget::Centre { group: 0 }), Some(body));
        assert_eq!(
            preview(
                &g,
                DropTarget::Edge {
                    group: 0,
                    side: Side::Right
                }
            ),
            Some(Rect::new(400, 24, 800, 224))
        );
        assert_eq!(
            preview(
                &g,
                DropTarget::Edge {
                    group: 0,
                    side: Side::Left
                }
            ),
            Some(Rect::new(0, 24, 400, 224))
        );
        assert_eq!(
            preview(
                &g,
                DropTarget::Edge {
                    group: 0,
                    side: Side::Top
                }
            ),
            Some(Rect::new(0, 24, 800, 124))
        );
        assert_eq!(
            preview(
                &g,
                DropTarget::Edge {
                    group: 0,
                    side: Side::Bottom
                }
            ),
            Some(Rect::new(0, 124, 800, 224))
        );
        assert_eq!(preview(&g, DropTarget::Strip { group: 0 }), None);
        assert_eq!(
            preview(
                &g,
                DropTarget::Edge {
                    group: 5,
                    side: Side::Left
                }
            ),
            None
        );
    }

    #[test]
    fn the_outer_preview_is_a_third_of_the_area() {
        let g = two();
        assert_eq!(
            preview(&g, DropTarget::Outer { side: Side::Right }),
            Some(Rect::new(534, 0, 800, 224))
        );
        assert_eq!(
            preview(&g, DropTarget::Outer { side: Side::Left }),
            Some(Rect::new(0, 0, 266, 224))
        );
        assert_eq!(
            preview(&g, DropTarget::Outer { side: Side::Bottom }),
            Some(Rect::new(0, 150, 800, 224))
        );
    }

    #[test]
    fn the_band_is_thin_but_never_a_hair() {
        assert_eq!(outer_band(100), 10);
        assert_eq!(outer_band(300), 24);
        assert_eq!(outer_band(2000), 28);
    }

    #[test]
    fn a_split_goes_with_its_side() {
        assert!(Side::Top.vertical() && Side::Bottom.vertical() && !Side::Left.vertical());
        assert!(
            Side::Left.before()
                && Side::Top.before()
                && !Side::Right.before()
                && !Side::Bottom.before()
        );
    }

    #[test]
    fn a_strip_taller_than_its_group_has_no_body() {
        let g = GroupArea {
            id: 0,
            rect: Rect::new(0, 0, 100, 20),
            strip: 24,
        };
        assert_eq!(g.body().height(), 0);
    }
}
