//! UI size: fonts of every control scaled by a percentage.
//!
//! The setting `a11y.scale` is a percentage (`125`), or empty to follow the
//! OS's text size ("Make text bigger" on Windows, GTK's text scaling:
//! [`App::text_scale_factor`]).  [`apply`] resizes the font of every control
//! that has one of its own and of every top-level form (the rest inherit
//! with `ParentFont`).  The first font a control is seen with is its base;
//! a control whose font was changed by the IDE since (the editor font in
//! Options) gets the new one as its base, so scaling never compounds and
//! 100% restores exactly.
//!
//! The layout follows the font: [`apply`] also scales the *geometry* of
//! every form and control the IDE made with pixel constants (tool bar
//! height, splitters, panels, dialog sizes, a dialog's controls; CCL's
//! `change_scale`, the same step Delphi takes at another DPI), by the same
//! percentage, once for each control; what is made later is scaled when it
//! is first seen.  Exceptions are the form being designed (the user's design
//! is never touched, fonts included) and the Options pages, whose layout
//! measures its text ([`exempt`], [`px`]).  Code that places controls with
//! pixel constants of its own wraps them in [`px`].

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use ccl::app::App;
use ccl::comctrls::{PageControl, TabControl, ToolBar, ToolButton};
use ccl::component::ComponentId;
use ccl::extctrls::GroupBox;
use ccl::picture::IconRef;
use ccl::types::Font;

/// The point size a font with size 0 ("the platform's") is taken to have.
pub const DEFAULT_POINTS: i32 = 9;
pub const MIN_PERCENT: i32 = 75;
pub const MAX_PERCENT: i32 = 300;

/// The choices Options offers.
pub const CHOICES: &[i32] = &[100, 125, 150, 175, 200];

thread_local! {
    /// Controls whose geometry was scaled (to [`GEOMETRY`] percent).
    static SEEN: RefCell<HashSet<ComponentId>> = RefCell::new(HashSet::new());
    /// The percentage every control in `SEEN` is scaled to.
    static GEOMETRY: std::cell::Cell<i32> = const { std::cell::Cell::new(100) };
    /// The font each control with a font of its own had when the pass last looked: a form taken
    /// out while its commands run is not in the registry, its children still need its font.
    static KNOWN: RefCell<HashMap<ComponentId, ccl::types::Font>> = RefCell::new(HashMap::new());
    /// Subtrees whose layout measures text itself (the Options pages).
    static EXEMPT: RefCell<HashSet<ComponentId>> = RefCell::new(HashSet::new());
    /// Control -> (the font before scaling, the size applied).
    static SCALED: RefCell<HashMap<ComponentId, (Font, i32)>> = RefCell::new(HashMap::new());
    static CURRENT: std::cell::Cell<i32> = const { std::cell::Cell::new(100) };
}

/// Whether the geometry of `id` has been scaled to the percentage in force already (a control
/// not yet seen is scaled, from its 100% size, by the next pass).
pub fn geometry_scaled(id: ComponentId) -> bool {
    SEEN.with(|s| s.borrow().contains(&id))
}

/// The percentage in force (100 until [`set_current`]).
pub fn current() -> i32 {
    CURRENT.with(std::cell::Cell::get)
}

/// `n` layout pixels at the percentage in force (for code that places
/// controls with pixel constants).
pub fn px(n: i32) -> i32 {
    px_at(n, current())
}

/// `n` layout pixels at `percent`.
pub fn px_at(n: i32, percent: i32) -> i32 {
    ccl::dpi::mul_div(n, percent, 100)
}

/// Marks `id`'s subtree as laid out by measuring (its geometry is not
/// scaled by [`apply`]; its own bounds are).
pub fn exempt(id: ComponentId) {
    EXEMPT.with(|e| e.borrow_mut().insert(id));
}

/// Records the percentage the IDE runs at (so that forms made later are
/// scaled by [`refresh`]).
pub fn set_current(percent: i32) {
    CURRENT.with(|c| c.set(percent));
}

/// Whether any control is scaled now.
pub fn any_scaled() -> bool {
    SCALED.with(|s| !s.borrow().is_empty())
}

/// [`apply`] at the percentage in force, when that changes anything: new
/// forms and controls (dialogs, pages) take the size.
pub fn refresh(app: &mut App) -> usize {
    let p = current();
    if p == 100 && !any_scaled() {
        return 0;
    }
    apply(app, p)
}

/// The percentage the setting means: its number clamped, or the OS's text
/// scale when empty or `system`.
pub fn effective_percent(setting: &str, app: &App) -> i32 {
    let s = setting.trim().trim_end_matches('%');
    match s.parse::<i32>() {
        Ok(p) => p.clamp(MIN_PERCENT, MAX_PERCENT),
        Err(_) => ((app.text_scale_factor() * 100.0).round() as i32).clamp(100, MAX_PERCENT),
    }
}

/// The size `base` points get at `percent`.
pub fn scaled_size(base: i32, percent: i32) -> i32 {
    let b = if base <= 0 { DEFAULT_POINTS } else { base };
    ((f64::from(b) * f64::from(percent) / 100.0).round() as i32).clamp(1, 96)
}

/// Scales the fonts to `percent`; returns how many controls changed.
pub fn apply(app: &mut App, percent: i32) -> usize {
    SCALED.with(|s| s.borrow_mut().retain(|id, _| app.exists(*id)));
    let design = design_controls(app);
    let ids: Vec<ComponentId> = app
        .registry
        .iter()
        .filter_map(|(id, c)| {
            c.as_control()
                .filter(|c| !c.ctl().parent_font() || c.ctl().parent().is_none())
                .map(|_| id)
        })
        .filter(|id| !design.contains(id))
        .collect();
    let mut changed = 0;
    for id in ids {
        let Some(cur) = app.control(id).map(|c| c.ctl().font().clone()) else {
            continue;
        };
        let base = SCALED.with(|s| match s.borrow().get(&id) {
            Some((orig, applied)) if cur.size == *applied && cur.name == orig.name => orig.clone(),
            _ => cur.clone(),
        });
        let want = if percent == 100 {
            base.size
        } else {
            scaled_size(base.size, percent)
        };
        let mut now = cur.clone();
        if want != cur.size {
            let mut f = cur.clone();
            f.size = want;
            now = f.clone();
            if let Some(c) = app.control_mut(id) {
                c.ctl_mut().set_font(f);
            }
            changed += 1;
        }
        KNOWN.with(|k| k.borrow_mut().insert(id, now));
        SCALED.with(|s| {
            let mut s = s.borrow_mut();
            if percent == 100 {
                s.remove(&id);
            } else {
                s.insert(id, (base, want));
            }
        });
    }
    // Fonts are resolved up the tree to the main form: not while it is taken out (the IDE's idle runs
    // with it out; the pass is repeated when it is back).
    changed += pin_main_children(app, percent);
    changed += mirror_inherited_fonts(app, &design);
    scale_geometry(app, percent);
    scale_toolbars(app, percent);
    scale_tab_strips(app, percent);
    if changed > 0 {
        repaint_all(app);
    }
    let boxes = scale_group_boxes(app, percent);
    if boxes || changed > 0 {
        // Fonts or group box strips changed: the measured pages place their rows again.
        relayout_measured_pages(app);
    }
    changed
}

/// Marks every control as having a new font and look, so that all repaint (a control that
/// inherits its font does not always hear that a form's changed).
pub fn repaint_all(app: &mut App) {
    let ids: Vec<ComponentId> = app
        .registry
        .iter()
        .filter(|(_, c)| c.as_control().is_some())
        .map(|(id, _)| id)
        .collect();
    for id in ids {
        if let Some(c) = app.control_mut(id) {
            c.ctl_mut()
                .mark_dirty(ccl::controls::Dirty::FONT | ccl::controls::Dirty::PAINT);
        }
    }
}

/// How a page of the options places its rows again (the IDE shell registers it: `options_layout::relayout_page`).
pub type RelayoutPage = fn(&mut App, ComponentId);

thread_local! {
    static RELAYOUT: std::cell::Cell<Option<RelayoutPage>> = const { std::cell::Cell::new(None) };
}

/// Sets how pages are placed again (the shell does this when it opens).
pub fn set_relayout_hook(f: RelayoutPage) {
    RELAYOUT.with(|r| r.set(Some(f)));
}

/// Places the rows of the pages that measure their text again (text, font or size changed).
pub fn relayout_measured_pages(app: &mut App) {
    let pages: Vec<ComponentId> = EXEMPT.with(|e| e.borrow().iter().copied().collect());
    for p in pages {
        if app.exists(p)
            && let Some(f) = RELAYOUT.with(std::cell::Cell::get)
        {
            f(app, p);
        }
    }
}

/// A group box's caption strip is as tall as its (scaled) caption; whether any changed.
fn scale_group_boxes(app: &mut App, percent: i32) -> bool {
    let design = design_controls(app);
    let boxes: Vec<ComponentId> = app
        .registry
        .iter()
        .filter(|(id, c)| c.as_any().is::<GroupBox>() && !design.contains(id))
        .map(|(id, _)| id)
        .collect();
    let mut any = false;
    for id in boxes {
        let Some(font) = resolved_font(app, id) else {
            continue;
        };
        let th = app.metrics().text_height(&font);
        let want = if percent == 100 { 16 } else { 16.max(th + 2) };
        if let Some(g) = app.get_mut::<GroupBox>(id)
            && g.caption_height() != want
        {
            g.set_caption_height(want);
            any = true;
        }
    }
    any
}

thread_local! {
    /// Tab strip -> its tab height before scaling.
    static TABS: RefCell<HashMap<ComponentId, i32>> = RefCell::new(HashMap::new());
}

/// A tab is as tall as its (scaled) caption: the strips' fixed height clipped the text of a larger font.
fn scale_tab_strips(app: &mut App, percent: i32) {
    let design = design_controls(app);
    TABS.with(|t| t.borrow_mut().retain(|id, _| app.exists(*id)));
    let strips: Vec<(ComponentId, bool)> = app
        .registry
        .iter()
        .filter(|(id, c)| {
            (c.as_any().is::<PageControl>() || c.as_any().is::<TabControl>())
                && !design.contains(id)
        })
        .map(|(id, c)| (id, c.as_any().is::<PageControl>()))
        .collect();
    for (id, page) in strips {
        let Some(font) = resolved_font(app, id) else {
            continue;
        };
        let th = app.metrics().text_height(&font);
        let have = if page {
            app.get::<PageControl>(id).map(|p| p.tab_height())
        } else {
            app.get::<TabControl>(id).map(|p| p.tab_height())
        };
        let Some(have) = have else { continue };
        let base = TABS.with(|t| t.borrow().get(&id).copied()).unwrap_or(have);
        let want = if percent == 100 {
            base
        } else {
            base.max(th + 8)
        };
        if want != have {
            if page {
                if let Some(p) = app.get_mut::<PageControl>(id) {
                    p.set_tab_height(want);
                }
            } else if let Some(p) = app.get_mut::<TabControl>(id) {
                p.set_tab_height(want);
            }
        }
        TABS.with(|t| {
            if percent == 100 && want == base {
                t.borrow_mut().remove(&id);
            } else {
                t.borrow_mut().entry(id).or_insert(base);
            }
        });
    }
}

thread_local! {
    /// Tool bar -> (button width, button height, icon size) before scaling.
    static BARS: RefCell<HashMap<ComponentId, (i32, i32, i32)>> = RefCell::new(HashMap::new());
}

/// Tool bar buttons and their icons follow the UI size (geometry scaling
/// leaves them: they are a property of the bar, not bounds).
fn scale_toolbars(app: &mut App, percent: i32) {
    let design = design_controls(app);
    BARS.with(|b| b.borrow_mut().retain(|id, _| app.exists(*id)));
    let bars: Vec<ComponentId> = app
        .registry
        .iter()
        .filter(|(id, c)| c.as_any().is::<ToolBar>() && !design.contains(id))
        .map(|(id, _)| id)
        .collect();
    for id in bars {
        let (bw, bh, kids) = match app.get::<ToolBar>(id) {
            Some(t) => (t.button_width, t.button_height, t.ctl.children().to_vec()),
            None => continue,
        };
        let base = BARS
            .with(|b| b.borrow().get(&id).copied())
            .unwrap_or((bw, bh, IconRef::SIZE));
        let (w, h, icon) = (
            px_at(base.0, percent),
            px_at(base.1, percent),
            px_at(base.2, percent),
        );
        if let Some(t) = app.get_mut::<ToolBar>(id)
            && (t.button_width, t.button_height) != (w, h)
        {
            t.set_button_width(w);
            t.set_button_height(h);
        }
        for k in kids {
            if let Some(b) = app.get_mut::<ToolButton>(k)
                && b.icon_size() != icon
            {
                b.set_icon_size(icon);
            }
        }
        BARS.with(|b| {
            if percent == 100 {
                b.borrow_mut().remove(&id);
            } else {
                b.borrow_mut().insert(id, base);
            }
        });
    }
}

thread_local! {
    /// The main form's direct children whose font was made their own (see [`pin_main_children`]).
    static PINNED: RefCell<HashSet<ComponentId>> = RefCell::new(HashSet::new());
}

/// The IDE's own form is taken out of the registry while its commands run, and anything painted
/// then finds no font to inherit through it (it draws in the default size, and stays so until
/// something repaints it).  While the UI size is not 100%, the form's direct children carry
/// the form's font as their own instead (they are scaled with the other controls that have one),
/// so the chain of parents ends in them.  At 100% they inherit again.
fn pin_main_children(app: &mut App, percent: i32) -> usize {
    let Some(main) = app.main_form() else {
        return 0;
    };
    let Some(form_font) = app.control(main).map(|c| c.ctl().font().clone()) else {
        return 0;
    };
    let base = SCALED
        .with(|s| s.borrow().get(&main).map(|(orig, _)| orig.clone()))
        .unwrap_or_else(|| form_font.clone());
    let kids: Vec<ComponentId> = app
        .registry
        .iter()
        .filter(|(_, c)| {
            c.as_control()
                .is_some_and(|c| c.ctl().parent() == Some(main))
        })
        .map(|(id, _)| id)
        .collect();
    let mut n = 0;
    for id in kids {
        let pinned = PINNED.with(|p| p.borrow().contains(&id));
        if percent == 100 {
            if pinned {
                PINNED.with(|p| p.borrow_mut().remove(&id));
                SCALED.with(|s| s.borrow_mut().remove(&id));
                if let Some(c) = app.control_mut(id) {
                    c.ctl_mut().set_parent_font(true);
                    n += 1;
                }
            }
            continue;
        }
        if !pinned && app.control(id).is_some_and(|c| c.ctl().parent_font()) {
            if let Some(c) = app.control_mut(id) {
                c.ctl_mut().set_font(form_font.clone());
            }
            PINNED.with(|p| p.borrow_mut().insert(id));
            SCALED.with(|s| s.borrow_mut().insert(id, (base.clone(), form_font.size)));
            KNOWN.with(|k| k.borrow_mut().insert(id, form_font.clone()));
            n += 1;
        }
    }
    n
}

/// `App::effective_font`, or `None` when the chain of parents passes a form that is taken out
/// (the IDE's own, while its commands and idle run): the font cannot be known then.
fn resolved_font(app: &App, id: ComponentId) -> Option<ccl::types::Font> {
    let mut cur = id;
    for _ in 0..64 {
        let Some(c) = app.control(cur) else {
            return KNOWN.with(|k| k.borrow().get(&cur).cloned());
        };
        let Some(parent) = c.ctl().parent() else {
            return Some(c.ctl().font().clone());
        };
        if !c.ctl().parent_font() {
            return Some(c.ctl().font().clone());
        }
        cur = parent;
    }
    None
}

/// A control that takes its parent's font (`ParentFont`) keeps its own `Font` equal to
/// what it shows, as Delphi does: CCL's `preferred_size` of a label or a button, and
/// the IDE's text measuring, read the control's own font and would size the control for
/// the unscaled one.  `ParentFont` stays on, so the control still follows its parent.
fn mirror_inherited_fonts(app: &mut App, design: &HashSet<ComponentId>) -> usize {
    let ids: Vec<ComponentId> = app
        .registry
        .iter()
        .filter_map(|(id, c)| {
            c.as_control()
                .filter(|c| c.ctl().parent_font() && c.ctl().parent().is_some())
                .map(|_| id)
        })
        .filter(|id| !design.contains(id))
        .collect();
    mirror_ids(app, ids)
}

/// [`mirror_inherited_fonts`] for the controls below `root` (a page about to be laid out: it
/// measures its text, so every control must carry the font it shows).
pub fn mirror_fonts_under(app: &mut App, root: ComponentId) -> usize {
    let ids: Vec<ComponentId> = app
        .descendants(root)
        .into_iter()
        .filter(|id| app.control(*id).is_some_and(|c| c.ctl().parent_font()))
        .collect();
    mirror_ids(app, ids)
}

/// [`mirror_inherited_fonts`] for the one control `id`.
pub fn mirror_font_of(app: &mut App, id: ComponentId) -> usize {
    mirror_ids(app, vec![id])
}

fn mirror_ids(app: &mut App, ids: Vec<ComponentId>) -> usize {
    let mut n = 0;
    for id in ids {
        let Some(eff) = resolved_font(app, id) else {
            continue;
        };
        let own = app.control(id).map(|c| c.ctl().font().clone());
        if own.as_ref().is_some_and(|f| *f != eff)
            && let Some(c) = app.control_mut(id)
        {
            c.ctl_mut().set_font(eff);
            c.ctl_mut().set_parent_font(true);
            n += 1;
        }
    }
    n
}

/// The form being designed and everything in it: the user's design.
fn design_controls(app: &App) -> HashSet<ComponentId> {
    let hosts: Vec<ComponentId> = app
        .registry
        .iter()
        .filter(|(_, c)| c.as_any().is::<crate::designer::DesignHost>())
        .map(|(id, _)| id)
        .collect();
    let mut out = HashSet::new();
    for h in hosts {
        out.insert(h);
        out.extend(app.descendants(h));
    }
    out
}

fn parent_of(app: &App, id: ComponentId) -> Option<ComponentId> {
    app.control(id).and_then(|c| c.ctl().parent())
}

/// Whether anything below `id` is in `set`.
fn has_below(app: &App, id: ComponentId, set: &HashSet<ComponentId>) -> bool {
    app.control(id).is_some_and(|c| {
        c.ctl()
            .children()
            .iter()
            .any(|k| set.contains(k) || has_below(app, *k, set))
    })
}

/// Scales `id`'s bounds (its size only when `keep_position`, the position
/// having been made by code that measured scaled neighbors).
fn scale_bounds(app: &mut App, id: ComponentId, m: i32, d: i32, keep_position: bool) {
    let Some(c) = app.control_mut(id) else { return };
    let r = c.ctl().bounds();
    let s = |v: i32| ccl::dpi::mul_div(v, m, d);
    let (l, t) = if keep_position {
        (r.left, r.top)
    } else {
        (s(r.left), s(r.top))
    };
    c.ctl_mut().set_bounds(l, t, s(r.width()), s(r.height()));
}

/// Scales the tree at `id` by `m / d` without touching `skip` (the design,
/// the measured pages): a subtree free of them goes through `change_scale`,
/// the controls above them only have their bounds scaled.
fn scale_tree(
    app: &mut App,
    id: ComponentId,
    m: i32,
    d: i32,
    skip: &HashSet<ComponentId>,
    keep_position: bool,
) {
    if skip.contains(&id) {
        // A measured page keeps its content but takes its own new size.
        if !design_root_of(app, id) {
            scale_bounds(app, id, m, d, keep_position);
        }
        return;
    }
    if !has_below(app, id, skip) {
        let top = parent_of(app, id).is_none();
        let r = app.control(id).map(|c| c.ctl().bounds());
        app.change_scale(id, m, d);
        if let (false, Some(r)) = (top, r)
            && keep_position
            && let Some(c) = app.control_mut(id)
        {
            let n = c.ctl().bounds();
            c.ctl_mut().set_bounds(r.left, r.top, n.width(), n.height());
        }
        return;
    }
    scale_bounds(app, id, m, d, keep_position);
    let kids: Vec<ComponentId> = app
        .control(id)
        .map(|c| c.ctl().children().to_vec())
        .unwrap_or_default();
    for k in kids {
        scale_tree(app, k, m, d, skip, false);
    }
}

fn design_root_of(app: &App, id: ComponentId) -> bool {
    app.get::<crate::designer::DesignHost>(id).is_some()
}

/// Brings the geometry of every control to `percent`: what is new is first
/// scaled to the percentage the rest has, then everything changes together.
fn scale_geometry(app: &mut App, percent: i32) {
    let had = GEOMETRY.with(std::cell::Cell::get);
    let nothing_seen = SEEN.with(|s| s.borrow().is_empty());
    if percent == 100 && had == 100 && nothing_seen {
        return;
    }
    SEEN.with(|s| s.borrow_mut().retain(|id| app.exists(*id)));
    EXEMPT.with(|s| s.borrow_mut().retain(|id| app.exists(*id)));
    let design = design_controls(app);
    let mut skip: HashSet<ComponentId> = design
        .iter()
        .copied()
        .filter(|id| design_root_of(app, *id))
        .collect();
    let mut frozen = design;
    EXEMPT.with(|e| {
        for page in e.borrow().iter() {
            skip.insert(*page);
            frozen.extend(app.descendants(*page));
        }
    });
    let all: Vec<ComponentId> = app
        .registry
        .iter()
        .filter(|(_, c)| c.as_control().is_some())
        .map(|(id, _)| id)
        .collect();
    let main = app.main_form();
    // 1. New subtrees, to the percentage the rest is at.
    let fresh: Vec<ComponentId> = SEEN.with(|s| {
        let s = s.borrow();
        all.iter()
            .copied()
            .filter(|id| {
                !s.contains(id)
                    && !frozen.contains(id)
                    && parent_of(app, *id).is_none_or(|p| s.contains(&p))
            })
            .collect()
    });
    for id in fresh {
        if had != 100 {
            let size = app
                .control(id)
                .filter(|_| parent_of(app, id).is_none() && Some(id) == main)
                .map(|c| c.ctl().bounds());
            scale_tree(app, id, had, 100, &skip, parent_of(app, id).is_some());
            // The main window keeps the size the desktop gave it.
            if let (Some(r), Some(c)) = (size, app.control_mut(id)) {
                c.ctl_mut().set_bounds(r.left, r.top, r.width(), r.height());
            }
        }
        SEEN.with(|s| {
            let mut s = s.borrow_mut();
            s.insert(id);
        });
        for k in app.descendants(id) {
            SEEN.with(|s| s.borrow_mut().insert(k));
        }
    }
    // 2. Everything to the new percentage.
    if percent != had {
        let tops: Vec<ComponentId> = all
            .iter()
            .copied()
            .filter(|id| parent_of(app, *id).is_none())
            .collect();
        for id in tops {
            let size = app
                .control(id)
                .filter(|_| Some(id) == main)
                .map(|c| c.ctl().bounds());
            scale_tree(app, id, percent, had, &skip, false);
            if let (Some(r), Some(c)) = (size, app.control_mut(id)) {
                c.ctl_mut().set_bounds(r.left, r.top, r.width(), r.height());
            }
        }
        GEOMETRY.with(|g| g.set(percent));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaled_size_rounds_scales_percent_and_caps_at_96() {
        assert_eq!(scaled_size(10, 150), 15);
        assert_eq!(scaled_size(0, 200), 18);
        assert_eq!(scaled_size(9, 125), 11);
        assert_eq!(scaled_size(9, 100), 9);
        assert_eq!(scaled_size(500, 300), 96);
    }
}
