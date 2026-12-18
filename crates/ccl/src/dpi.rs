//! Per-monitor DPI (Delphi 10.3+ `PerMonitorV2`).
//!
//! CCL coordinates are logical pixels at 96 PPI: bounds, border spacing,
//! constraints and `.rfm` files all use them, and a font size is in points.
//! The widgetset maps them to device pixels per window, at the DPI of the
//! monitor the form is on (Win32: `GetDpiForWindow`), so a form designed at
//! 96 PPI shows at 150 % on a 144 DPI monitor and is rescaled, sharp, when
//! it moves to a monitor with another DPI or a Remote Desktop session
//! reconnects at another scale (`WM_DPICHANGED`).  Its logical bounds do
//! not change, so anchors keep their proportions; fonts are made again at
//! the new DPI, native controls get them (`WM_SETFONT`) and custom-painted
//! controls paint on a canvas at the new DPI ([`crate::graphics::Canvas::pixels_per_inch`]).
//!
//! What the program sees:
//!
//! * `PixelsPerInch` / `Scaled` in an `.rfm` (or a converted `.dfm`): a
//!   form designed at another PPI is scaled to 96 when it loads (unless
//!   `Scaled = False`) and saved at 96 (in an [`App::lean`] program once
//!   it calls [`scale_loaded_designs`]);
//! * [`App::form_ppi`] (`CurrentPPI`): the DPI of the form's monitor;
//! * [`App::on_before_monitor_dpi_changed`] /
//!   [`App::on_after_monitor_dpi_changed`] (`OnBeforeMonitorDpiChanged` /
//!   `OnAfterMonitorDpiChanged`) around a change
//!   ([`App::monitor_dpi_changed`]);
//! * [`App::scale_for_ppi`] / [`App::change_scale`] (`ScaleForPPI`,
//!   `ChangeScale`): scale a form's design (bounds, border spacing,
//!   constraints, child sizing, anchor bases) by hand.

use std::sync::atomic::{AtomicU8, Ordering};

use crate::app::App;
use crate::component::ComponentId;
use crate::controls::{AnchorBase, Dirty};
use crate::types::*;

/// The PPI of CCL's logical pixels (and of a form designed at 100 %).
pub const DEFAULT_PPI: i32 = 96;

/// How the process tells Windows it handles DPI (`<dpiAwareness>` in
/// Delphi's manifest options).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DpiAwareness {
    /// Windows draws every window at 96 DPI and stretches it (blurry).
    Unaware,
    /// One DPI, the system's at start-up; other monitors are stretched.
    System,
    /// `PerMonitorV2` (the default): every form follows its monitor.
    PerMonitor,
}

static AWARENESS: AtomicU8 = AtomicU8::new(2);

/// Chooses the process's DPI awareness: call it before the widgetset is
/// made (`default_widgetset`, `App::new`).  The default is
/// [`DpiAwareness::PerMonitor`].
pub fn set_dpi_awareness(a: DpiAwareness) {
    AWARENESS.store(a as u8, Ordering::Relaxed);
}

/// The awareness [`set_dpi_awareness`] chose.
pub fn dpi_awareness() -> DpiAwareness {
    match AWARENESS.load(Ordering::Relaxed) {
        0 => DpiAwareness::Unaware,
        1 => DpiAwareness::System,
        _ => DpiAwareness::PerMonitor,
    }
}

/// `MulDiv(v, m, d)`: `v * m / d`, rounded half away from zero.
#[inline(never)]
pub fn mul_div(v: i32, m: i32, d: i32) -> i32 {
    if d == 0 {
        return v;
    }
    let p = v as i64 * m as i64;
    // Half the divisor added away from zero on the product's side: the
    // quotient (of either sign) rounds away from zero.
    let h = (d as i64).abs() / 2;
    let r = if p < 0 {
        (p - h) / d as i64
    } else {
        (p + h) / d as i64
    };
    r.clamp(i32::MIN as i64, i32::MAX as i64) as i32
}

/// The pixel height (`Font.Height`, negative: the em height) of a font of
/// `size` points at `ppi` (`size` 0: the default 9 points).
pub fn font_height(size: i32, ppi: i32) -> i32 {
    let size = if size <= 0 { 9 } else { size };
    -mul_div(size, ppi, 72)
}

fn scale_rect_edges(r: Rect, m: i32, d: i32) -> Rect {
    Rect::new(
        mul_div(r.left, m, d),
        mul_div(r.top, m, d),
        mul_div(r.right, m, d),
        mul_div(r.bottom, m, d),
    )
}

impl App {
    /// `CurrentPPI` (`Monitor.PixelsPerInch`): the DPI of the monitor
    /// `form` is on, as the widgetset last reported it (the screen's until
    /// then).
    pub fn form_ppi(&self, form: impl Into<ComponentId>) -> i32 {
        let screen = if self.screen.pixels_per_inch > 0 {
            self.screen.pixels_per_inch
        } else {
            DEFAULT_PPI
        };
        self.form(form.into())
            .map(|f| f.form().current_ppi)
            .filter(|p| *p > 0)
            .unwrap_or(screen)
    }

    /// `ChangeScale(M, D)`: scales `id` and every control in it by `m / d`
    /// (bounds edge by edge, so touching controls still touch; border
    /// spacing, constraints, child sizing and the anchor bases, so anchored
    /// controls keep their proportions).  A top-level form keeps its
    /// position; its client size scales.  Font sizes are in points and do
    /// not change.
    #[inline(never)]
    pub fn change_scale(&mut self, id: impl Into<ComponentId>, m: i32, d: i32) {
        let id = id.into();
        if m == d || m <= 0 || d <= 0 {
            return;
        }
        let top = self.control(id).is_some_and(|c| c.ctl().parent().is_none());
        for cid in std::iter::once(id).chain(self.descendants(id)) {
            let Some(c) = self.control_mut(cid) else {
                continue;
            };
            let b = c.ctl_mut();
            let s = |v: i32| mul_div(v, m, d);
            let k = &mut b.constraints;
            (k.min_width, k.min_height, k.max_width, k.max_height) = (
                s(k.min_width),
                s(k.min_height),
                s(k.max_width),
                s(k.max_height),
            );
            let bs = &mut b.border_spacing;
            (bs.left, bs.top, bs.right, bs.bottom, bs.around) = (
                s(bs.left),
                s(bs.top),
                s(bs.right),
                s(bs.bottom),
                s(bs.around),
            );
            let cs = &mut b.child_sizing;
            (
                cs.left_right_spacing,
                cs.top_bottom_spacing,
                cs.horizontal_spacing,
                cs.vertical_spacing,
            ) = (
                s(cs.left_right_spacing),
                s(cs.top_bottom_spacing),
                s(cs.horizontal_spacing),
                s(cs.vertical_spacing),
            );
            let size = |z: Size| Size::new(s(z.cx), s(z.cy));
            let base = b.anchor_base.map(|a| AnchorBase {
                bounds: scale_rect_edges(a.bounds, m, d),
                client: size(a.client),
                current: size(a.current),
            });
            let r = b.bounds();
            let n = if top && cid == id {
                Rect::bounds(r.left, r.top, s(r.width()), s(r.height()))
            } else {
                scale_rect_edges(r, m, d)
            };
            b.set_bounds_rect(n);
            b.anchor_base = base;
            b.mark_dirty(Dirty::BOUNDS | Dirty::LAYOUT | Dirty::PAINT);
        }
    }

    /// `ScaleForPPI(NewPPI)`: scales `form`'s design, made at 96 PPI, to
    /// `new_ppi` ([`App::change_scale`]).  Not needed for monitors (the
    /// widgetset maps logical pixels per DPI); for a design that is to be
    /// bigger or smaller.
    pub fn scale_for_ppi(&mut self, form: impl Into<ComponentId>, new_ppi: i32) {
        self.change_scale(form, new_ppi, DEFAULT_PPI);
    }

    /// `OnBeforeMonitorDpiChanged`: `f` runs when `form` has moved to a
    /// monitor with another DPI (or the session scale changed), before its
    /// controls are synced at the new DPI.
    pub fn on_before_monitor_dpi_changed(
        &mut self,
        form: impl Into<ComponentId>,
        f: impl FnMut(&mut App, ComponentId, DpiChangedArgs) + 'static,
    ) {
        add_handler(self, form.into(), false, Box::new(f));
    }

    /// `OnAfterMonitorDpiChanged`: `f` runs after `form`'s controls were
    /// synced at its new DPI.
    pub fn on_after_monitor_dpi_changed(
        &mut self,
        form: impl Into<ComponentId>,
        f: impl FnMut(&mut App, ComponentId, DpiChangedArgs) + 'static,
    ) {
        add_handler(self, form.into(), true, Box::new(f));
    }

    /// The monitor DPI of `form` became `new_ppi` (`WM_DPICHANGED`; the
    /// widgetset has already given the window its new size): the
    /// before-handlers, then every control is synced again at the new DPI
    /// (bounds, fonts, menus, icons, a repaint), then the after-handlers.
    /// Logical bounds stay as they are.
    #[inline(never)]
    pub fn monitor_dpi_changed(&mut self, form: impl Into<ComponentId>, new_ppi: i32) {
        let form = form.into();
        let old = self.form_ppi(form);
        if new_ppi <= 0 || self.form(form).is_none() {
            return;
        }
        let set = |app: &mut App| {
            if let Some(f) = app.form_mut(form) {
                f.form_mut().current_ppi = new_ppi;
            }
        };
        if old == new_ppi {
            // The first report (the window was made): nothing changes.
            set(self);
            return;
        }
        let args = DpiChangedArgs {
            old_ppi: old,
            new_ppi,
        };
        fire(self, form, false, args);
        set(self);
        for id in std::iter::once(form).chain(self.descendants(form)) {
            if let Some(c) = self.control_mut(id) {
                c.ctl_mut().mark_dirty(
                    Dirty::BOUNDS | Dirty::FONT | Dirty::CONTENT | Dirty::LAYOUT | Dirty::PAINT,
                );
            }
        }
        self.sync();
        fire(self, form, true, args);
        #[cfg(feature = "layout-core")]
        self.refresh_form_configuration(form);
    }
}

/// The scaling of a design made at another PPI (`PixelsPerInch` in an
/// `.rfm`) when it loads.  Behind a function pointer so that only programs
/// that may load such designs carry [`App::change_scale`]: registering every
/// class ([`App::new`]) installs it; an [`App::lean`] program loading one
/// calls [`scale_loaded_designs`] (Final Forge saves forms at 96, so its
/// own never need it).
static SCALE_DESIGN: std::sync::OnceLock<fn(&mut App, ComponentId, i32, i32)> =
    std::sync::OnceLock::new();

/// Lets `.rfm` loads scale a design made at another PPI to 96 (see
/// [`crate::dpi`]); [`App::new`] does this.
pub fn scale_loaded_designs() {
    SCALE_DESIGN.get_or_init(|| |app, id, m, d| app.change_scale(id, m, d));
}

/// Scales a loaded design by `m / d`; false when the program has not
/// installed design scaling ([`scale_loaded_designs`]).
pub(crate) fn scale_design(app: &mut App, id: ComponentId, m: i32, d: i32) -> bool {
    SCALE_DESIGN.get().map(|f| f(app, id, m, d)).is_some()
}

/// The arguments of the monitor DPI handlers (Delphi's `OldDPI`, `NewDPI`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DpiChangedArgs {
    pub old_ppi: i32,
    pub new_ppi: i32,
}

pub(crate) type DpiHandler = Box<dyn FnMut(&mut App, ComponentId, DpiChangedArgs)>;

/// The firing of handlers, installed with the first one: a program that
/// adds none carries none of their code.
static FIRE: std::sync::OnceLock<fn(&mut App, ComponentId, bool, DpiChangedArgs)> =
    std::sync::OnceLock::new();

/// The handlers live in `app.fw` (kept off `FormBase`, so programs that never
/// handle DPI changes carry no field or published row).
fn add_handler(app: &mut App, form: ComponentId, after: bool, h: DpiHandler) {
    FIRE.get_or_init(|| fire_handlers);
    app.fw.dpi_handlers.push((form, after, h));
}

fn fire(app: &mut App, form: ComponentId, after: bool, args: DpiChangedArgs) {
    if let Some(f) = FIRE.get() {
        f(app, form, after, args);
    }
}

fn fire_handlers(app: &mut App, form: ComponentId, after: bool, args: DpiChangedArgs) {
    let mut hs = std::mem::take(&mut app.fw.dpi_handlers);
    // Handlers of destroyed forms go (with what their closures hold).
    hs.retain(|(f, ..)| app.exists(*f));
    // A panicking handler must not lose the others (CCLCORE-12).
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        for (f, a, h) in hs.iter_mut() {
            if *f == form && *a == after {
                h(app, form, args);
            }
        }
    }));
    hs.append(&mut app.fw.dpi_handlers);
    app.fw.dpi_handlers = hs;
    if let Err(p) = r {
        std::panic::resume_unwind(p);
    }
}
