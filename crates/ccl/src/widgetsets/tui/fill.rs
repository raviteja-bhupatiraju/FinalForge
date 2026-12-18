//! Wide terminals: the pages of a form designed in pixels (a 1180 px wide gallery, say) have fixed-width
//! groups and controls that leave much of a 200 column screen blank.  Where a control sits on a tab
//! sheet and the form is wider than it was designed for, the left and right aligned panels and the
//! controls placed by hand (anchored to the left only) are stretched by the ratio of the two widths.
//! Controls anchored to the right (or both sides), the client and top/bottom aligned ones already follow
//! the width.  Below the design width nothing changes (the factor is 1), so 80 to 147 columns lay out as
//! designed.
//!
//! The designed bounds are kept in `ControlBase::fit_orig` (designed, applied), so the layout is the same
//! at any width, whatever the sequence of sizes: a size the layout did not set is taken as a new design.

use crate::app::App;
use crate::component::ComponentId;
use crate::types::{Align, AnchorKind, Rect};

/// The width the pages are designed for, in logical pixels (147 cells).
const DESIGN_WIDTH: i32 = 1180;
/// How much wider than designed a form is stretched for (a 5 times wider screen is no use).
const MAX_FACTOR: i32 = 3;

/// The stretch (numerator, denominator) for the children of `parent`, when it is on a tab sheet of a form
/// shown on a character-cell widgetset.
pub(crate) fn factor(app: &App, parent: ComponentId) -> Option<(i32, i32)> {
    app.metrics().character_cell()?;
    let mut id = parent;
    let mut on_sheet = false;
    loop {
        if app.get_dyn(id)?.class_name() == "TabSheet" {
            on_sheet = true;
        }
        match app.control(id)?.ctl().parent() {
            Some(p) => id = p,
            None => break,
        }
    }
    if !on_sheet {
        return None;
    }
    let w = app.control(id)?.ctl().width();
    Some((
        w.clamp(DESIGN_WIDTH, DESIGN_WIDTH * MAX_FACTOR),
        DESIGN_WIDTH,
    ))
}

/// Sets `id`'s width (and its left edge, unless `width_only`: a left or right aligned panel is placed by the
/// layout) to the designed ones times the factor.
fn stretch(app: &mut App, id: ComponentId, (num, den): (i32, i32), width_only: bool) {
    let cx = app.metrics().character_cell().map_or(1, |c| c.cx.max(1));
    let Some(c) = app.control_mut(id) else { return };
    let b = c.ctl().bounds();
    let (ol, ow) = match c.ctl().fit_orig {
        Some([ol, ow, al, aw]) if b.width() == aw && (width_only || b.left == al) => (ol, ow),
        _ => (b.left, b.width()),
    };
    // Whole cells, so that what sits inside keeps its place on the cell grid.
    let snap = |v: i32| (v * num / den + cx / 2) / cx * cx;
    let w = if ow > 0 { snap(ow).max(ow) } else { ow };
    let l = if width_only {
        b.left
    } else if num == den {
        ol
    } else {
        ol * num / den / cx * cx
    };
    if l != b.left || w != b.width() {
        c.ctl_mut()
            .set_bounds_rect(Rect::bounds(l, b.top, w, b.height()));
    }
    let now = c.ctl().bounds();
    c.ctl_mut().fit_orig = Some([ol, ow, now.left, now.width()]);
}

thread_local! {
    /// Group boxes grown to their content: (designed height, height the growth set).
    static GROWN: std::cell::RefCell<std::collections::HashMap<ComponentId, (i32, i32)>> = Default::default();
}

/// A group box aligned to the top or bottom of its parent, designed in pixels for a tool bar of one row, on a
/// character canvas where the bar wraps to more rows: the group grows by what the bar gained, so that the
/// controls under the bar stay whole (and returns to the designed height when the bar fits one row again).
/// Pixel widgetsets lay out as designed.
fn grow_to_content(app: &mut App, group: ComponentId) {
    use crate::types::Align as A;
    if app.metrics().character_cell().is_none()
        || app
            .get_dyn(group)
            .is_none_or(|c| c.class_name() != "GroupBox")
    {
        return;
    }
    let Some(gc) = app.control(group) else { return };
    if !matches!(gc.ctl().align(), A::Top | A::Bottom) {
        return;
    }
    let Some(parent) = gc.ctl().parent() else {
        return;
    };
    let (cur, client_h) = (gc.ctl().height(), gc.client_rect().height());
    let spacing = 2 * gc.ctl().child_sizing().top_bottom_spacing;
    // The room the children need: the rows above and below the client one, and what the client one holds.
    let mut need = spacing;
    let mut bars = false;
    for &id in gc.ctl().children() {
        let Some(c) = app.control(id) else { continue };
        if !c.ctl().visible() {
            continue;
        }
        let bs = c.ctl().border_spacing();
        match c.ctl().align() {
            A::Top | A::Bottom => {
                bars |= app.get_dyn(id).is_some_and(|d| d.class_name() == "ToolBar");
                need += bs.total_top() + c.ctl().height() + bs.total_bottom();
            }
            A::Client => {
                let inner = c
                    .ctl()
                    .children()
                    .iter()
                    .filter_map(|k| app.control(*k))
                    .filter(|k| k.ctl().visible())
                    .map(|k| k.ctl().bounds().bottom)
                    .max()
                    .unwrap_or(0);
                need += bs.total_top() + inner + bs.total_bottom();
            }
            _ => {}
        }
    }
    if !bars {
        return;
    }
    let designed = GROWN.with(|g| {
        g.borrow()
            .get(&group)
            .filter(|(_, applied)| *applied == cur)
            .map_or(cur, |(d, _)| *d)
    });
    // Whole rows, and a row over: the pixel distances above and below the bar each round up to a row.
    let cy = app.metrics().character_cell().map_or(1, |c| c.cy.max(1));
    let wanted = need + (cur - client_h);
    let target = if wanted <= designed {
        designed
    } else {
        (wanted + cy - 1) / cy * cy + cy
    };
    GROWN.with(|g| g.borrow_mut().insert(group, (designed, target)));
    if target != cur {
        if let Some(c) = app.control_mut(group) {
            let b = c.ctl().bounds();
            c.ctl_mut().set_bounds(b.left, b.top, b.width(), target);
        }
        app.request_align(parent);
    }
}

/// Stretches the children of `parent` (before it aligns them): the left and right aligned ones by their
/// width, and the ones placed by hand.
pub(crate) fn fit_children(app: &mut App, parent: ComponentId) {
    grow_to_content(app, parent);
    // Only plain containers: a flow or grid panel places its children itself.
    if !app.get_dyn(parent).is_some_and(|c| {
        matches!(
            c.class_name(),
            "TabSheet"
                | "Panel"
                | "GroupBox"
                | "ScrollBox"
                | "CaptionPanel"
                | "CardPanel"
                | "CategoryPanel"
        )
    }) {
        return;
    }
    let Some(f) = factor(app, parent) else { return };
    let Some(pc) = app.control(parent) else {
        return;
    };
    let children: Vec<ComponentId> = pc.ctl().children().to_vec();
    for id in children {
        let Some(c) = app.control(id) else { continue };
        let ctl = c.ctl();
        if ctl.auto_size() || app.form(id).is_some() {
            continue;
        }
        match ctl.align() {
            Align::Left | Align::Right => stretch(app, id, f, true),
            Align::None if !ctl.anchors().contains(AnchorKind::Right) => stretch(app, id, f, false),
            _ => {}
        }
    }
}
