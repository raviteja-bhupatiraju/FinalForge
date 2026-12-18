//! Runs a container's [`LayoutStrategy`] (feature `layout-core`).
//!
//! `align_controls` calls [`run`] first; a container without a strategy
//! (every container today: `Layout = lyNone`) returns `false` and the
//! legacy engine continues untouched.
//!
//! # No layout thrash
//!
//! Arranging sets the children's bounds; each change asks the parent to
//! align again (the legacy "child moved, re-align the parent" trigger).
//! After a pass the engine stores a *signature* of everything the pass
//! depended on (the client rectangle and every visible child's id, bounds,
//! margin and constraints) in the container.  A later request whose
//! signature is unchanged is the echo of the pass itself and is dropped; a
//! request made by a setter or [`invalidate_measure`] (`Dirty::LAYOUT` or
//! `Dirty::MEASURE` on the container) always arranges.  [`stats`] counts
//! the passes.

use std::cell::Cell;
use std::hash::{Hash, Hasher};

use crate::app::App;
use crate::component::ComponentId;
use crate::controls::{AnchorBase, Dirty};
use crate::layout::protocol::*;
use crate::types::*;

/// Counters of the strategy engine (per thread), for tests and for
/// finding containers that arrange too often.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LayoutStats {
    /// Strategy `arrange` passes run.
    pub arranges: u32,
    /// Requests dropped because nothing the pass depends on changed.
    pub skipped: u32,
}

thread_local! {
    static STATS: Cell<LayoutStats> = const { Cell::new(LayoutStats { arranges: 0, skipped: 0 }) };
}

/// The counters since the last [`reset_stats`].
pub fn stats() -> LayoutStats {
    STATS.with(Cell::get)
}

/// Zeroes the counters.
pub fn reset_stats() {
    STATS.with(|s| s.set(LayoutStats::default()));
}

fn bump(f: impl FnOnce(&mut LayoutStats)) {
    STATS.with(|s| {
        let mut v = s.get();
        f(&mut v);
        s.set(v);
    });
}

fn insets_of(b: crate::controls::BorderSpacing) -> Insets {
    Insets::new(
        b.total_left(),
        b.total_top(),
        b.total_right(),
        b.total_bottom(),
    )
}

/// The visible children of `parent` as a strategy sees them.
fn child_refs(app: &App, parent: ComponentId) -> Vec<ChildRef> {
    let Some(pc) = app.control(parent) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for id in pc.ctl().children() {
        if let Some(c) = app.control(*id)
            && c.ctl().visible()
        {
            out.push(ChildRef {
                id: *id,
                index: out.len(),
                margin: insets_of(c.ctl().border_spacing()),
                constraints: c.ctl().constraints(),
            });
        }
    }
    out
}

fn rtl_of(app: &App, id: ComponentId) -> bool {
    #[cfg(feature = "i18n")]
    {
        crate::i18n::bidi::is_right_to_left(app, id)
    }
    #[cfg(not(feature = "i18n"))]
    {
        let _ = (app, id);
        false
    }
}

fn density_of(app: &App, parent: ComponentId) -> crate::layout::services::Density {
    app.density(app.parent_form(parent).unwrap_or(parent))
}

/// Everything an arrange pass of `parent` depends on, hashed.
fn signature(app: &App, parent: ComponentId, client: Rect, children: &[ChildRef]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    client.hash(&mut h);
    children.len().hash(&mut h);
    for ch in children {
        ch.id.hash(&mut h);
        if let Some(c) = app.control(ch.id) {
            c.ctl().bounds().hash(&mut h);
        }
        ch.margin.hash(&mut h);
        (
            ch.constraints.min_width,
            ch.constraints.min_height,
            ch.constraints.max_width,
            ch.constraints.max_height,
        )
            .hash(&mut h);
    }
    rtl_of(app, parent).hash(&mut h);
    // 0 means "no pass yet".
    h.finish() | 1
}

/// Arranges `parent`'s children with its strategy.  `forced`: a setter or
/// an invalidation asked for it (so the signature does not apply).  Returns
/// whether the container has a strategy (the legacy engine then does
/// nothing).
pub(crate) fn run(app: &mut App, parent: ComponentId, forced: bool) -> bool {
    let Some(strategy) = app.control(parent).and_then(|c| c.ctl().layout_strategy()) else {
        return false;
    };
    let Some(pc) = app.control(parent) else {
        return true;
    };
    let client = pc.client_rect();
    let children = child_refs(app, parent);
    let sig = signature(app, parent, client, &children);
    let last = pc.ctl().ext_props().map_or(0, |e| e.layout_sig);
    if !forced && last == sig {
        bump(|s| s.skipped += 1);
        return true;
    }
    bump(|s| s.arranges += 1);

    let rtl = rtl_of(app, parent);
    let (children, placed) = {
        let mut cx = ArrangeCx::new(app, children, rtl, density_of(app, parent));
        strategy.arrange(&mut cx, client);
        cx.finish()
    };
    let mut applied = Vec::with_capacity(placed.len());
    for (ch, r) in children.iter().zip(placed) {
        let Some(mut r) = r else { continue };
        // Constraints bound what a strategy placed.
        let (w, h) = ch.constraints.apply(r.width(), r.height());
        r = Rect::bounds(r.left, r.top, w, h);
        if rtl {
            // The live logical mirror: strategies think start-to-end.
            r = Rect::bounds(
                client.left + client.right - r.right,
                r.top,
                r.width(),
                r.height(),
            );
        }
        if let Some(c) = app.control_mut(ch.id) {
            c.ctl_mut().set_bounds_rect(r);
            // Switching the container back to `lyNone` keeps these as the
            // anchor base.
            c.ctl_mut().anchor_base = Some(AnchorBase::new(c.ctl().bounds(), client.size()));
        }
        applied.push((ch.id, r));
    }
    for (id, r) in applied {
        app.with_taken(id, |app, c| {
            if let Some(ctl) = c.as_control_mut() {
                ctl.arranged(app, r);
            }
        });
    }
    // The signature after the pass: its own echo matches it.
    let children = child_refs(app, parent);
    let after = signature(app, parent, client, &children);
    if let Some(c) = app.control_mut(parent) {
        c.ctl_mut().dirty.remove(Dirty::LAYOUT | Dirty::MEASURE);
        // The strategy lives in the ext slot, so it exists; going through
        // `get_mut` keeps `run` from linking the slot's installer into
        // programs that never use a strategy.
        if let Some(e) = c.ctl_mut().ext.get_mut::<crate::ctlext::ControlExt>() {
            e.layout_sig = after;
        }
    }
    true
}

/// What `container` wants within `avail`, by its strategy (`None`: it has
/// none).
pub fn measure_container(app: &App, container: ComponentId, avail: Avail) -> Option<Desired> {
    let strategy = app.control(container)?.ctl().layout_strategy()?;
    let children = child_refs(app, container);
    let mut cx = MeasureCx::new(
        app,
        children,
        rtl_of(app, container),
        density_of(app, container),
    );
    Some(strategy.measure(&mut cx, avail))
}

impl App {
    /// A child's desired size may have changed (its text, font, content):
    /// its ancestors with a strategy arrange again, up to and including the
    /// first container without one (whose own alignment then runs).  Any
    /// number of calls before the next sync make one pass per container.
    pub fn invalidate_measure(&mut self, id: impl Into<ComponentId>) {
        let mut cur = self.control(id.into()).and_then(|c| c.ctl().parent());
        for _ in 0..crate::app::MAX_PARENT_DEPTH {
            let Some(p) = cur else { break };
            let Some(c) = self.control_mut(p) else { break };
            let has_strategy = c.ctl().layout_strategy().is_some();
            if has_strategy {
                c.ctl_mut().dirty.insert(Dirty::MEASURE);
            }
            cur = c.ctl().parent();
            self.request_align(p);
            if !has_strategy {
                break;
            }
        }
    }
}
