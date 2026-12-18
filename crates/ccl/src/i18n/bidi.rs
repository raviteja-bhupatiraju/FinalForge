//! `BiDiMode` (right-to-left languages): Delphi's `BiDiMode` /
//! `ParentBiDiMode` and `FlipChildren`, WinForms' `RightToLeft` +
//! `RightToLeftLayout`.
//!
//! Every control has `BiDiMode` (default `bdLeftToRight`) and
//! `ParentBiDiMode` (default True: the parent's applies; at the top, the
//! application's, [`set_application_bidi_mode`], which a right-to-left UI
//! culture such as `ar` or `he` sets).  [`apply_bidi`] makes a form match:
//!
//! * `bdRightToLeft`: the layout is mirrored (a container's children are
//!   flipped, [`flip_children`]: `alLeft` <-> `alRight`, `akLeft` <->
//!   `akRight`, positions measured from the other side, `AnchorSide`s
//!   swapped), `Alignment` flips (`taLeftJustify` <-> `taRightJustify`),
//!   and the native controls read and lay out right to left (Win32
//!   `WS_EX_RTLREADING`/`WS_EX_LEFTSCROLLBAR`, and `WS_EX_LAYOUTRTL` on
//!   controls without children; GTK `gtk_widget_set_direction`).
//! * `bdRightToLeftNoAlign`: right-to-left reading and scroll bars only.
//! * `bdRightToLeftReadingOnly`: right-to-left reading only.
//!
//! What was done is remembered per control, so applying again (after a
//! change of `BiDiMode` or of the UI culture) undoes or redoes exactly
//! that.  Forms loaded from `.rfm` get it at load; after setting
//! `BiDiMode` in code, call [`apply_bidi`] on the form.

use crate::app::App;
use crate::component::ComponentId;
use crate::controls::AnchorBase;
use crate::ctlext::{BiDiMode, ControlExt};
use crate::reflect::Value;
use crate::types::*;

/// The control's children are mirrored.
const MIRRORED: u8 = 1;
/// The control's `Alignment` is flipped.
const ALIGN_FLIPPED: u8 = 2;
/// The control's native window was told its mode.
const NATIVE: u8 = 4;

/// The application's `BiDiMode` (what `ParentBiDiMode` controls at the
/// top get).
pub fn application_bidi_mode() -> BiDiMode {
    super::with_state(|s| s.app_bidi)
}

/// Sets the application's `BiDiMode` and applies it to every form.
pub fn set_application_bidi_mode(app: &mut App, mode: BiDiMode) {
    super::with_state(|s| s.app_bidi = mode);
    for f in super::root_forms(app) {
        apply_bidi(app, f);
    }
}

/// The `BiDiMode` that applies to control `id`: its own, or with
/// `ParentBiDiMode` its parent's, up to the application's.
pub fn bidi_mode_of(app: &App, id: ComponentId) -> BiDiMode {
    let mut cur = Some(id);
    for _ in 0..crate::app::MAX_PARENT_DEPTH {
        let Some(c) = cur.and_then(|i| app.control(i)) else {
            break;
        };
        if !c.ctl().parent_bidi_mode() {
            return c.ctl().bidi_mode();
        }
        cur = c.ctl().parent();
    }
    application_bidi_mode()
}

/// Whether control `id` reads right to left (any right-to-left mode).
pub fn is_right_to_left(app: &App, id: ComponentId) -> bool {
    bidi_mode_of(app, id) != BiDiMode::LeftToRight
}

fn state_of(app: &App, id: ComponentId) -> u8 {
    app.control(id)
        .and_then(|c| c.ctl().ext_props())
        .map_or(0, |e| e.bidi_state)
}

fn set_state(app: &mut App, id: ComponentId, state: u8) {
    if let Some(c) = app.control_mut(id) {
        c.ctl_mut().ext_props_mut().bidi_state = state;
    }
}

/// Makes the form (or any container) `root` and everything inside match
/// their `BiDiMode`s (see the module).
pub fn apply_bidi(app: &mut App, root: ComponentId) {
    let mut ids = vec![root];
    ids.extend(app.descendants(root));
    for id in ids {
        apply_one(app, id);
    }
}

fn apply_one(app: &mut App, id: ComponentId) {
    let Some(c) = app.control(id) else { return };
    if c.ctl()
        .base
        .state
        .contains(crate::component::ComponentStateFlag::Designing)
    {
        return;
    }
    let has_children = !c.ctl().children().is_empty();
    let mode = bidi_mode_of(app, id);
    let state = state_of(app, id);
    let want_mirror = mode == BiDiMode::RightToLeft && has_children;
    let want_align = mode == BiDiMode::RightToLeft;
    let want_native = mode != BiDiMode::LeftToRight;
    if state == 0 && !want_mirror && !want_align && !want_native {
        return;
    }
    let mut new = state;
    if want_mirror != (state & MIRRORED != 0) {
        flip_children(app, id);
        new ^= MIRRORED;
    }
    if want_align != (state & ALIGN_FLIPPED != 0) && flip_alignment(app, id) {
        new ^= ALIGN_FLIPPED;
    }
    if want_native || state & NATIVE != 0 {
        app.with_ws(|app, ws| ws.set_bidi_mode(app, id, mode));
        new = if want_native {
            new | NATIVE
        } else {
            new & !NATIVE
        };
    }
    if new != state {
        set_state(app, id, new);
    }
    if let Some(c) = app.control_mut(id) {
        c.ctl_mut().invalidate();
    }
}

/// What the native window of `id` should do: right-to-left reading,
/// scroll bar on the left, mirrored layout (a native control without
/// children under `bdRightToLeft`).  The widgetsets ask when they make a
/// window.
pub fn native_flags(app: &App, id: ComponentId) -> (bool, bool, bool) {
    let mode = bidi_mode_of(app, id);
    let leaf = app
        .control(id)
        .is_some_and(|c| c.ctl().children().is_empty());
    (
        mode != BiDiMode::LeftToRight,
        matches!(mode, BiDiMode::RightToLeft | BiDiMode::RightToLeftNoAlign),
        mode == BiDiMode::RightToLeft && leaf,
    )
}

fn flip_side(s: crate::controls::AnchorSide) -> crate::controls::AnchorSide {
    let side = match s.side {
        AnchorSideReference::Top => AnchorSideReference::Bottom,
        AnchorSideReference::Bottom => AnchorSideReference::Top,
        o => o,
    };
    crate::controls::AnchorSide {
        control: s.control,
        side,
    }
}

/// `FlipChildren(False)`: mirrors the children of `container` within its
/// client area: `alLeft` <-> `alRight`, `akLeft` <-> `akRight`, each
/// child's left edge measured from the right, the left and right
/// `AnchorSide`s swapped.  Doing it twice gives the original layout back.
pub fn flip_children(app: &mut App, container: ComponentId) {
    let Some(pc) = app.control(container) else {
        return;
    };
    let client = pc.client_rect();
    let children = pc.ctl().children().to_vec();
    for k in children {
        let Some(c) = app.control_mut(k) else {
            continue;
        };
        let ctl = c.ctl_mut();
        let b = ctl.bounds();
        let base = ctl.anchor_base;
        match ctl.align() {
            Align::Left => ctl.set_align(Align::Right),
            Align::Right => ctl.set_align(Align::Left),
            _ => {}
        }
        let a = ctl.anchors();
        if a.contains(AnchorKind::Left) != a.contains(AnchorKind::Right) {
            let mut n = a;
            if a.contains(AnchorKind::Left) {
                n.exclude(AnchorKind::Left);
                n.include(AnchorKind::Right);
            } else {
                n.exclude(AnchorKind::Right);
                n.include(AnchorKind::Left);
            }
            ctl.set_anchors(n);
        }
        let (l, r) = (ctl.anchor_side_left(), ctl.anchor_side_right());
        if l.control.is_some() || r.control.is_some() {
            ctl.set_anchor_side_left(flip_side(r));
            ctl.set_anchor_side_right(flip_side(l));
        }
        let left = client.left + client.right - b.right;
        ctl.set_bounds(left, b.top, b.width(), b.height());
        ctl.anchor_base = base.map(|b| AnchorBase {
            bounds: Rect::bounds(
                b.client.cx - b.bounds.right,
                b.bounds.top,
                b.bounds.width(),
                b.bounds.height(),
            ),
            ..b
        });
    }
    app.request_align(container);
}

/// Flips `Alignment` (`taLeftJustify` <-> `taRightJustify`) of a control
/// that has one; whether it had.
fn flip_alignment(app: &mut App, id: ComponentId) -> bool {
    let Some(c) = app.get_dyn_mut(id) else {
        return false;
    };
    let Some(Value::Ident(a)) = c.get_prop("Alignment") else {
        return false;
    };
    let to = if a.eq_ignore_ascii_case("taLeftJustify") {
        "taRightJustify"
    } else if a.eq_ignore_ascii_case("taRightJustify") {
        "taLeftJustify"
    } else {
        // Centred stays centred, but counts as flipped.
        return true;
    };
    c.set_prop("Alignment", Value::Ident(to.into())).is_ok()
}

/// Whether any control of the form uses `BiDiMode` (or the application
/// reads right to left): loading skips the walk otherwise.
pub(super) fn form_uses_bidi(app: &App, root: ComponentId) -> bool {
    if application_bidi_mode() != BiDiMode::LeftToRight {
        return true;
    }
    let uses = |id: ComponentId| {
        app.control(id)
            .and_then(|c| c.ctl().ext_props())
            .is_some_and(|e: &ControlExt| !e.parent_bidi_mode || e.bidi_state != 0)
    };
    uses(root) || app.descendants(root).into_iter().any(uses)
}
