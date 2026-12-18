//! The layout engine: `TWinControl.AlignControls`, anchors, `AnchorSide`,
//! `ChildSizing` and auto-size.
//!
//! This is a free-standing pass over the registry rather than a method of
//! the parent control, because it touches the parent and all of its
//! children at once.  The application runs it during the sync pass for every
//! parent that requested alignment (`RequestAlign`).

use crate::app::App;
use crate::component::ComponentId;
use crate::controls::{AnchorBase, ControlBase, Dirty, SizeConstraints};
use crate::types::*;

// The measure/arrange protocol and the strategy engine (phase 0 of
// docs/layout-managers-design.md).  A container without a `Layout` strategy
// (all of them today) is laid out by `align_controls` below, unchanged.
#[cfg(feature = "layout-core")]
pub mod engine;
pub mod protocol;
pub mod services;

/// Lays out the children of `parent`.
pub fn align_controls(app: &mut App, parent: ComponentId) {
    // A wide terminal: the pages designed in pixels are stretched to it.
    #[cfg(feature = "tui")]
    crate::widgetsets::tui::fill::fit_children(app, parent);
    let Some(pc) = app.control(parent) else {
        return;
    };
    if pc.ctl().align_disabled() {
        return;
    }
    let client = pc.client_rect();
    let child_sizing = pc.ctl().child_sizing();
    let children: Vec<ComponentId> = pc.ctl().children().to_vec();
    #[cfg(feature = "layout-core")]
    let forced = pc.ctl().dirty().contains(Dirty::LAYOUT | Dirty::MEASURE);
    if let Some(c) = app.control_mut(parent) {
        c.ctl_mut().dirty.remove(Dirty::LAYOUT);
    }
    // A container with a `Layout` strategy is arranged by the engine.
    #[cfg(feature = "layout-core")]
    if engine::run(app, parent, forced) {
        return;
    }

    let visible: Vec<ComponentId> = children
        .iter()
        .copied()
        .filter(|c| app.control(*c).is_some_and(|c| c.ctl().visible()))
        .collect();

    // A panel that places its children itself.
    let sized: Vec<(ComponentId, Size, Rect)> = visible
        .iter()
        .filter_map(|id| {
            app.control(*id).map(|c| {
                (*id, c.ctl().size(), {
                    let b = c.ctl().border_spacing();
                    Rect::new(
                        b.total_left(),
                        b.total_top(),
                        b.total_right(),
                        b.total_bottom(),
                    )
                })
            })
        })
        .collect();
    if let Some(rects) = app
        .control(parent)
        .and_then(|pc| pc.layout_children(client, &sized))
    {
        for ((id, _, _), r) in sized.iter().zip(rects) {
            if let Some(c) = app.control_mut(*id) {
                c.ctl_mut().set_bounds(r.left, r.top, r.width(), r.height());
            }
        }
        return;
    }

    if child_sizing.layout != ControlChildrenLayout::None && child_sizing.controls_per_line > 0 {
        grid_layout(app, client, child_sizing, &visible);
        return;
    }

    let mut remaining = Rect::new(
        client.left + child_sizing.left_right_spacing,
        client.top + child_sizing.top_bottom_spacing,
        client.right - child_sizing.left_right_spacing,
        client.bottom - child_sizing.top_bottom_spacing,
    );

    // ---- aligned controls, in LCL order ----------------------------------
    // Hidden pages are placed too (VCL aligns `csNoDesignVisible`
    // containers): the controls on them are laid out against the size they
    // show with.  They take no room from the others.
    // A set: `contains` on the list made a parent of many children O(n²).
    let visible_set: std::collections::HashSet<ComponentId> = visible.iter().copied().collect();
    let shown = |id: ComponentId| visible_set.contains(&id);
    let placed: Vec<ComponentId> = children
        .iter()
        .copied()
        .filter(|c| shown(*c) || app.control(*c).is_some_and(|c| c.aligned_while_hidden()))
        .collect();
    let order = [
        Align::Top,
        Align::Bottom,
        Align::Left,
        Align::Right,
        Align::Client,
    ];
    for al in order {
        let mut group: Vec<(ComponentId, Rect)> = placed
            .iter()
            .filter_map(|id| {
                app.control(*id)
                    .map(|c| (*id, c.ctl().bounds(), c.ctl().align()))
            })
            .filter(|(_, _, a)| *a == al)
            .map(|(id, b, _)| (id, b))
            .collect();
        // Top and left from the near edge, bottom and right from the far
        // one (`!v` orders them backwards without overflow): one key type,
        // so one copy of the sort.
        let key = |b: &Rect| match al {
            Align::Top => b.top,
            Align::Left => b.left,
            Align::Bottom => !b.top,
            Align::Right => !b.left,
            _ => 0,
        };
        if al != Align::Client {
            group.sort_by_key(|(_, b)| key(b));
        }
        for (id, bounds) in group {
            let Some(c) = app.control(id) else { continue };
            // What a hidden control's placement takes from `remaining` is
            // given back.
            let before = remaining;
            let bs = c.ctl().border_spacing();
            let cons = c.ctl().constraints();
            let new = match al {
                Align::Top => {
                    let (w, h) = cons.apply(
                        remaining.width() - bs.total_left() - bs.total_right(),
                        bounds.height(),
                    );
                    let r = Rect::bounds(
                        remaining.left + bs.total_left(),
                        remaining.top + bs.total_top(),
                        w,
                        h,
                    );
                    remaining.top = r.bottom + bs.total_bottom();
                    r
                }
                Align::Bottom => {
                    let (w, h) = cons.apply(
                        remaining.width() - bs.total_left() - bs.total_right(),
                        bounds.height(),
                    );
                    let r = Rect::bounds(
                        remaining.left + bs.total_left(),
                        remaining.bottom - bs.total_bottom() - h,
                        w,
                        h,
                    );
                    remaining.bottom = r.top - bs.total_top();
                    r
                }
                Align::Left => {
                    let (w, h) = cons.apply(
                        bounds.width(),
                        remaining.height() - bs.total_top() - bs.total_bottom(),
                    );
                    let r = Rect::bounds(
                        remaining.left + bs.total_left(),
                        remaining.top + bs.total_top(),
                        w,
                        h,
                    );
                    remaining.left = r.right + bs.total_right();
                    r
                }
                Align::Right => {
                    let (w, h) = cons.apply(
                        bounds.width(),
                        remaining.height() - bs.total_top() - bs.total_bottom(),
                    );
                    let r = Rect::bounds(
                        remaining.right - bs.total_right() - w,
                        remaining.top + bs.total_top(),
                        w,
                        h,
                    );
                    remaining.right = r.left - bs.total_left();
                    r
                }
                Align::Client => {
                    let (w, h) = cons.apply(
                        remaining.width() - bs.total_left() - bs.total_right(),
                        remaining.height() - bs.total_top() - bs.total_bottom(),
                    );
                    Rect::bounds(
                        remaining.left + bs.total_left(),
                        remaining.top + bs.total_top(),
                        w,
                        h,
                    )
                }
                _ => bounds,
            };
            if !shown(id) {
                remaining = before;
            }
            if let Some(c) = app.control_mut(id) {
                c.ctl_mut().set_bounds_rect(new);
                c.ctl_mut().anchor_base = Some(AnchorBase::new(c.ctl().bounds(), client.size()));
            }
        }
    }

    // ---- anchored controls ------------------------------------------------
    // Two passes so that a control anchored to a sibling that comes later in
    // z-order still settles.  Hidden controls follow their anchors too (as
    // in the VCL), so one shown later is where its design distances put it.
    for _ in 0..2 {
        for id in &children {
            let Some(c) = app.control(*id) else { continue };
            if !matches!(c.ctl().align(), Align::None | Align::Custom) {
                continue;
            }
            let anchors = c.ctl().anchors();
            let uses_sides = AnchorKind::ALL
                .iter()
                .any(|k| anchors.contains(*k) && c.ctl().anchor_side(*k).control.is_some());
            let bounds = c.ctl().bounds();
            let bs = c.ctl().border_spacing();
            let cons = c.ctl().constraints();
            let mut base = AnchorBase::of(c.ctl(), client.size());

            // Anchors without an AnchorSide control keep their distance to
            // the parent's edges (from the base bounds).
            let plain = {
                let dw = client.width() - base.client.cx;
                let dh = client.height() - base.client.cy;
                let mut r = base.bounds;
                let l = anchors.contains(AnchorKind::Left);
                let rt = anchors.contains(AnchorKind::Right);
                let t = anchors.contains(AnchorKind::Top);
                let b = anchors.contains(AnchorKind::Bottom);
                match (l, rt) {
                    (true, true) => r.right += dw,
                    (false, true) => r = r.offset(dw, 0),
                    (true, false) => {}
                    (false, false) => r = r.offset(dw / 2, 0),
                }
                match (t, b) {
                    (true, true) => r.bottom += dh,
                    (false, true) => r = r.offset(0, dh),
                    (true, false) => {}
                    (false, false) => r = r.offset(0, dh / 2),
                }
                let (w, h) = cons.apply(r.width(), r.height());
                Rect::bounds(r.left, r.top, w, h)
            };
            let new = if uses_sides {
                anchor_side_bounds(app, parent, *id, bounds, plain, anchors, bs, cons, client)
            } else {
                plain
            };
            if uses_sides {
                follow_glue(&mut base, c.ctl(), new);
            }
            if let Some(c) = app.control_mut(*id) {
                c.ctl_mut().set_placed_bounds(new, base);
            }
        }
    }
}

/// Takes the glued edges of `placed` into `base`, so that a control whose
/// glue goes (the sibling destroyed, the side cleared) stays where it is.
/// An edge anchored to the parent keeps its designed distance.
fn follow_glue(base: &mut AnchorBase, c: &ControlBase, placed: Rect) {
    let edge = |kind: AnchorKind| {
        let anchored = c.anchors().contains(kind);
        let glued = c.anchor_side(kind).control.is_some();
        (anchored && glued, anchored && !glued)
    };
    // One direction: its base edges and client extent, the placed edges,
    // the present client extent, and each edge's (glued, to the parent).
    let follow = |near: &mut i32,
                  far: &mut i32,
                  client: &mut i32,
                  (placed_near, placed_far): (i32, i32),
                  current: i32,
                  edges: ((bool, bool), (bool, bool))| match edges {
        ((false, _), (false, _)) => {}
        ((true, _), (_, true)) => *near = placed_near,
        ((_, true), (true, _)) => *far = placed_far - (current - *client),
        _ => (*near, *far, *client) = (placed_near, placed_far, current),
    };
    let (bounds, client) = (&mut base.bounds, &mut base.client);
    follow(
        &mut bounds.left,
        &mut bounds.right,
        &mut client.cx,
        (placed.left, placed.right),
        base.current.cx,
        (edge(AnchorKind::Left), edge(AnchorKind::Right)),
    );
    follow(
        &mut bounds.top,
        &mut bounds.bottom,
        &mut client.cy,
        (placed.top, placed.bottom),
        base.current.cy,
        (edge(AnchorKind::Top), edge(AnchorKind::Bottom)),
    );
}

/// Resolves `AnchorSide` glue for one control.
#[allow(clippy::too_many_arguments)]
fn anchor_side_bounds(
    app: &App,
    parent: ComponentId,
    id: ComponentId,
    bounds: Rect,
    plain: Rect,
    anchors: Anchors,
    bs: crate::controls::BorderSpacing,
    cons: SizeConstraints,
    client: Rect,
) -> Rect {
    let c = app.control(id).unwrap();
    // Reference rectangle (in parent client coordinates) for a side.
    let reference =
        |kind: AnchorKind| -> Option<(Rect, AnchorSideReference, crate::controls::BorderSpacing)> {
            let side = c.ctl().anchor_side(kind);
            let target = side.control?;
            if target == parent {
                Some((client, side.side, crate::controls::BorderSpacing::default()))
            } else {
                let t = app.control(target)?;
                Some((t.ctl().bounds(), side.side, t.ctl().border_spacing()))
            }
        };
    // Sides without glue start from the parent-relative result: in LCL an
    // anchor whose AnchorSide has no control is anchored to the parent.
    let mut left = plain.left;
    let mut right = plain.right;
    let mut top = plain.top;
    let mut bottom = plain.bottom;
    let to_parent =
        |kind: AnchorKind| anchors.contains(kind) && c.ctl().anchor_side(kind).control.is_none();
    let mut have_left = false;
    let mut have_right = false;
    let mut have_top = false;
    let mut have_bottom = false;

    if anchors.contains(AnchorKind::Left)
        && let Some((r, side, tbs)) = reference(AnchorKind::Left)
    {
        left = match side {
            AnchorSideReference::Top => r.left + bs.total_left(),
            AnchorSideReference::Bottom => r.right + bs.total_left().max(tbs.total_right()),
            AnchorSideReference::Center => i32::midpoint(r.left, r.right) - bounds.width() / 2,
        };
        have_left = true;
    }
    if anchors.contains(AnchorKind::Right)
        && let Some((r, side, tbs)) = reference(AnchorKind::Right)
    {
        right = match side {
            AnchorSideReference::Top => r.left - bs.total_right().max(tbs.total_left()),
            AnchorSideReference::Bottom => r.right - bs.total_right(),
            AnchorSideReference::Center => i32::midpoint(r.left, r.right) + bounds.width() / 2,
        };
        have_right = true;
    }
    if anchors.contains(AnchorKind::Top)
        && let Some((r, side, tbs)) = reference(AnchorKind::Top)
    {
        top = match side {
            AnchorSideReference::Top => r.top + bs.total_top(),
            AnchorSideReference::Bottom => r.bottom + bs.total_top().max(tbs.total_bottom()),
            AnchorSideReference::Center => i32::midpoint(r.top, r.bottom) - bounds.height() / 2,
        };
        have_top = true;
    }
    if anchors.contains(AnchorKind::Bottom)
        && let Some((r, side, tbs)) = reference(AnchorKind::Bottom)
    {
        bottom = match side {
            AnchorSideReference::Top => r.top - bs.total_bottom().max(tbs.total_top()),
            AnchorSideReference::Bottom => r.bottom - bs.total_bottom(),
            AnchorSideReference::Center => i32::midpoint(r.top, r.bottom) + bounds.height() / 2,
        };
        have_bottom = true;
    }
    // A single horizontal/vertical glue keeps the size, unless the other
    // side is anchored to the parent (then the control stretches).
    if have_left && !have_right && !to_parent(AnchorKind::Right) {
        right = left + bounds.width();
    } else if have_right && !have_left && !to_parent(AnchorKind::Left) {
        left = right - bounds.width();
    }
    if have_top && !have_bottom && !to_parent(AnchorKind::Bottom) {
        bottom = top + bounds.height();
    } else if have_bottom && !have_top && !to_parent(AnchorKind::Top) {
        top = bottom - bounds.height();
    }
    let (w, h) = cons.apply(right - left, bottom - top);
    Rect::bounds(left, top, w, h)
}

/// `ChildSizing` grid layout.
fn grid_layout(
    app: &mut App,
    client: Rect,
    cs: crate::controls::ChildSizing,
    children: &[ComponentId],
) {
    if children.is_empty() {
        return;
    }
    let n = children.len();
    // More cells per line than controls would only add empty columns (and
    // a huge `ControlsPerLine` would allocate and overflow).
    let per_line = (cs.controls_per_line.max(1) as usize).min(n);
    let lines = n.div_ceil(per_line);
    let (cols, rows) = match cs.layout {
        ControlChildrenLayout::TopToBottomThenLeftToRight => (lines, per_line),
        _ => (per_line, lines),
    };
    let cell_of = |i: usize| -> (usize, usize) {
        match cs.layout {
            ControlChildrenLayout::TopToBottomThenLeftToRight => (i / per_line, i % per_line),
            _ => (i % per_line, i / per_line),
        }
    };
    let sizes: Vec<Size> = children
        .iter()
        .map(|c| app.control(*c).map(|c| c.ctl().size()).unwrap_or_default())
        .collect();
    let mut col_w = vec![0i32; cols];
    let mut row_h = vec![0i32; rows];
    for (i, s) in sizes.iter().enumerate() {
        let (c, r) = cell_of(i);
        col_w[c] = col_w[c].max(s.cx);
        row_h[r] = row_h[r].max(s.cy);
    }
    let gaps = |spacing: i32, cells: usize| spacing.saturating_mul(cells as i32 - 1);
    let avail_w = client
        .width()
        .saturating_sub(cs.left_right_spacing.saturating_mul(2))
        .saturating_sub(gaps(cs.horizontal_spacing, cols));
    let avail_h = client
        .height()
        .saturating_sub(cs.top_bottom_spacing.saturating_mul(2))
        .saturating_sub(gaps(cs.vertical_spacing, rows));
    distribute(
        &mut col_w,
        avail_w,
        cs.enlarge_horizontal,
        cs.shrink_horizontal,
    );
    distribute(&mut row_h, avail_h, cs.enlarge_vertical, cs.shrink_vertical);

    let mut col_x = vec![0i32; cols];
    let mut x = client.left.saturating_add(cs.left_right_spacing);
    for c in 0..cols {
        col_x[c] = x;
        x = x
            .saturating_add(col_w[c])
            .saturating_add(cs.horizontal_spacing);
    }
    let mut row_y = vec![0i32; rows];
    let mut y = client.top.saturating_add(cs.top_bottom_spacing);
    for r in 0..rows {
        row_y[r] = y;
        y = y
            .saturating_add(row_h[r])
            .saturating_add(cs.vertical_spacing);
    }
    for (i, id) in children.iter().enumerate() {
        let (c, r) = cell_of(i);
        let stretch_w = cs.enlarge_horizontal != ChildControlResizeStyle::Anchor
            || cs.shrink_horizontal != ChildControlResizeStyle::Anchor;
        let stretch_h = cs.enlarge_vertical != ChildControlResizeStyle::Anchor
            || cs.shrink_vertical != ChildControlResizeStyle::Anchor;
        let w = if stretch_w {
            col_w[c]
        } else {
            sizes[i].cx.min(col_w[c])
        };
        let h = if stretch_h {
            row_h[r]
        } else {
            sizes[i].cy.min(row_h[r])
        };
        if let Some(ctl) = app.control_mut(*id) {
            ctl.ctl_mut().set_bounds(col_x[c], row_y[r], w, h);
            ctl.ctl_mut().anchor_base = Some(AnchorBase::new(ctl.ctl().bounds(), client.size()));
        }
    }
}

fn distribute(
    cells: &mut [i32],
    avail: i32,
    enlarge: ChildControlResizeStyle,
    shrink: ChildControlResizeStyle,
) {
    let total: i32 = cells.iter().fold(0i32, |a, c| a.saturating_add(*c));
    let n = cells.len() as i32;
    if n == 0 {
        return;
    }
    let style = if avail > total { enlarge } else { shrink };
    match style {
        ChildControlResizeStyle::Anchor => {}
        ChildControlResizeStyle::SameSize => {
            for c in cells.iter_mut() {
                *c = (avail / n).max(0);
            }
        }
        ChildControlResizeStyle::Homogenous => {
            let extra = avail.saturating_sub(total) / n;
            for c in cells.iter_mut() {
                *c = c.saturating_add(extra).max(0);
            }
        }
        ChildControlResizeStyle::Scale => {
            if total > 0 {
                for c in cells.iter_mut() {
                    *c = ((*c as i64 * avail as i64) / total as i64).clamp(0, i32::MAX as i64)
                        as i32;
                }
            }
        }
    }
}

/// `AdjustSize` for one control: applies its preferred size, or for a
/// container, the extent of its children.
pub fn auto_size(app: &mut App, id: ComponentId) {
    let Some(c) = app.control(id) else { return };
    if !c.ctl().auto_size() {
        return;
    }
    let preferred = c.preferred_size(app.metrics());
    let (preferred_given, whole_cells) = (preferred.is_some(), app.metrics().whole_cells());
    let size = match preferred {
        Some(s) => Some(s),
        None => {
            let insets = c.client_insets();
            let cs = c.ctl().child_sizing();
            let mut extent = Rect::default();
            let mut any = false;
            for ch in c.ctl().children() {
                if let Some(cc) = app.control(*ch)
                    && cc.ctl().visible()
                {
                    let b = cc.ctl().bounds();
                    let bs = cc.ctl().border_spacing();
                    let r = Rect::new(
                        b.left - bs.total_left(),
                        b.top - bs.total_top(),
                        b.right + bs.total_right(),
                        b.bottom + bs.total_bottom(),
                    );
                    extent = if any { extent.union(&r) } else { r };
                    any = true;
                }
            }
            any.then(|| {
                Size::new(
                    extent.right + cs.left_right_spacing + insets.left + insets.right,
                    extent.bottom + cs.top_bottom_spacing + insets.top + insets.bottom,
                )
            })
        }
    };
    if let Some(s) = size
        && let Some(c) = app.control_mut(id)
    {
        let b = c.ctl().bounds();
        // (On a character grid a control designed in pixels grows or shrinks about its middle, so it stays on the row of
        // the neighbors it was lined up with.)
        let top = if preferred_given && whole_cells {
            b.top + (b.height() - s.cy).div_euclid(2)
        } else {
            b.top
        };
        c.ctl_mut().set_bounds(b.left, top, s.cx, s.cy);
    }
}
