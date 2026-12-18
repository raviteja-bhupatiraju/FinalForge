//! Theme, screens, system metrics and small helpers of the Qt widgetset: the
//! desktop's dark mode and accent color, a style's palette on Qt's, the
//! screens, and the checks that need no widgets.

use std::ffi::c_int;

use super::ffi::*;
use super::keys::{self, role};
use crate::types::*;

/// Why Qt could not reach a display (it aborts instead of failing), if it cannot.
pub(super) fn display_problem() -> Option<String> {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if std::env::var_os("QT_QPA_PLATFORM").is_some() {
            return None;
        }
        let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
        match std::env::var("DISPLAY") {
            Ok(d) if !d.is_empty() => {
                // A local X server has a socket: ":7" or ":7.0".
                if let Some(rest) = d.strip_prefix(':') {
                    let num: String = rest.chars().take_while(char::is_ascii_digit).collect();
                    if !std::path::Path::new(&format!("/tmp/.X11-unix/X{num}")).exists() && !wayland
                    {
                        return Some(format!("Qt: the X server {d} is not running"));
                    }
                }
                None
            }
            _ if wayland => None,
            _ => Some("Qt: there is no display (DISPLAY and WAYLAND_DISPLAY are not set)".into()),
        }
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    None
}

/// The desktop prefers a dark color scheme; `None` when Qt cannot tell.
pub(super) fn dark_mode() -> Option<bool> {
    match unsafe { (api().ccl_dark_mode)() } {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// The platform's selection color.
pub(super) fn accent_color() -> Option<Color> {
    let c = unsafe { (api().ccl_accent_color)() };
    (c >= 0).then(|| {
        let (r, g, b) = keys::unpack_rgb(c as u32);
        Color::Rgb(r, g, b)
    })
}

pub(super) struct Screen {
    pub bounds: Rect,
    pub work: Rect,
    pub primary: bool,
}

/// The screens, primary first.
pub(super) fn screens() -> Vec<Screen> {
    let a = api();
    let mut out = Vec::new();
    for i in 0..unsafe { (a.ccl_screen_count)() } {
        let mut o = [0 as c_int; 12];
        if unsafe { (a.ccl_screen_info)(i, o.as_mut_ptr()) } == 0 {
            continue;
        }
        let s = Screen {
            bounds: Rect::bounds(o[0], o[1], o[2], o[3]),
            work: Rect::bounds(o[4], o[5], o[6], o[7]),
            primary: o[8] != 0,
        };
        if s.primary {
            out.insert(0, s);
        } else {
            out.push(s);
        }
    }
    out
}

pub(super) fn system_metric(m: crate::utils::SystemMetric) -> Option<i32> {
    use crate::utils::SystemMetric as M;
    let which = match m {
        M::ScrollBarWidth | M::ScrollBarHeight => 0,
        M::DoubleClickTime => 1,
        M::DoubleClickWidth => 2,
        M::DragThreshold => 3,
        M::WheelScrollLines => 4,
        M::CaretBlinkTime => 5,
        M::MenuHeight => 6,
        M::IconWidth => 7,
        M::SmallIconWidth => 8,
        M::BorderWidth => 9,
        _ => return None,
    };
    let v = unsafe { (api().ccl_metric)(which) };
    (v > 0).then_some(v)
}

/// The label of a message box button (`&` marks the mnemonic).
pub(super) fn button_label(b: MsgDlgBtn) -> &'static str {
    match b {
        MsgDlgBtn::Yes => "&Yes",
        MsgDlgBtn::No => "&No",
        MsgDlgBtn::Ok => "&OK",
        MsgDlgBtn::Cancel => "&Cancel",
        MsgDlgBtn::Abort => "&Abort",
        MsgDlgBtn::Retry => "&Retry",
        MsgDlgBtn::Ignore => "&Ignore",
        MsgDlgBtn::All => "&All",
        MsgDlgBtn::NoToAll => "N&o to All",
        MsgDlgBtn::YesToAll => "Yes to &All",
        MsgDlgBtn::Close => "&Close",
    }
}

/// The button a closed message box (Escape, the window's close button) answers with: Cancel, else No, else Close,
/// else the last.
pub(super) fn escape_index(set: &[MsgDlgBtn]) -> usize {
    for want in [
        MsgDlgBtn::Cancel,
        MsgDlgBtn::No,
        MsgDlgBtn::Close,
        MsgDlgBtn::Ok,
    ] {
        if let Some(i) = set.iter().position(|b| *b == want) {
            return i;
        }
    }
    set.len().saturating_sub(1)
}

/// The Qt palette roles a style's system colors go to (a role with the
/// `DISABLED` bit is for disabled widgets only).
pub const DISABLED: i32 = 0x1000;

pub(super) fn palette_pairs(get: impl Fn(SystemColor) -> Color) -> Vec<(i32, u32)> {
    use SystemColor as S;
    let c = |s: S| {
        let (r, g, b) = get(s).to_rgb_default();
        keys::pack_rgb(r, g, b)
    };
    let mut v = vec![
        (role::WINDOW, c(S::BtnFace)),
        (role::WINDOW_TEXT, c(S::BtnText)),
        (role::BASE, c(S::Window)),
        (role::TEXT, c(S::WindowText)),
        (role::BUTTON, c(S::BtnFace)),
        (role::BUTTON_TEXT, c(S::BtnText)),
        (role::HIGHLIGHT, c(S::Highlight)),
        (role::HIGHLIGHTED_TEXT, c(S::HighlightText)),
        (role::TOOLTIP_BASE, c(S::InfoBk)),
        (role::TOOLTIP_TEXT, c(S::InfoText)),
        (role::MID, c(S::BtnShadow)),
        (role::DARK, c(S::BtnShadow)),
        (role::LIGHT, c(S::BtnHighlight)),
        (role::SHADOW, c(S::DkShadow3D)),
        (20, c(S::GrayText)), // PlaceholderText
    ];
    for r in [role::WINDOW_TEXT, role::TEXT, role::BUTTON_TEXT] {
        v.push((r | DISABLED, c(S::GrayText)));
    }
    v
}

/// Applies a style: the dark or light color scheme and the palette's
/// colors on Qt's widgets, and a repaint of every form.
pub(crate) fn apply(
    app: &crate::app::App,
    dark: bool,
    base: Option<&'static crate::styles::Palette>,
) {
    let a = api();
    unsafe {
        match base {
            Some(p) => {
                (a.ccl_set_color_scheme)(if dark { 2 } else { 1 });
                let pairs = palette_pairs(|s| p.get(s).unwrap_or(Color::System(s)));
                let (roles, rgb): (Vec<c_int>, Vec<u32>) = pairs.into_iter().unzip();
                (a.ccl_set_palette)(roles.as_ptr(), rgb.as_ptr(), roles.len() as c_int);
            }
            None => {
                (a.ccl_set_color_scheme)(0);
                (a.ccl_set_palette)(std::ptr::null(), std::ptr::null(), 0);
            }
        }
    }
    for f in app.screen.forms.iter() {
        if let Some(n) = super::native(*f) {
            unsafe { (a.ccl_widget_update)(if n.fixed.is_null() { n.outer } else { n.fixed }) };
        }
    }
}

#[cfg(feature = "accessibility")]
thread_local! {
    static PENDING: std::cell::RefCell<Vec<crate::component::ComponentId>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Control `id` was made or changed: describe it to assistive technology on the next flush.
#[cfg(feature = "accessibility")]
pub(super) fn mark_accessible(id: crate::component::ComponentId) {
    PENDING.with(|p| {
        let mut p = p.borrow_mut();
        if !p.contains(&id) {
            p.push(id);
        }
    });
}

/// Gives Qt's accessibility bridge (UIA, AT-SPI, NSAccessibility) the names and descriptions of the marked
/// controls, and the item model of painted ListViews.
#[cfg(feature = "accessibility")]
pub(super) fn flush_accessibility(app: &crate::app::App) {
    thread_local! {
        static ACTIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    let active = unsafe { (api().ccl_accessibility_active)() != 0 };
    if !ACTIVE.with(|old| old.replace(active)) && active {
        super::STATE.with(|s| {
            for id in s.borrow().natives.keys() {
                mark_accessible(*id);
            }
        });
    }
    let pending = PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()));
    for id in pending {
        let Some(n) = super::native(id) else { continue };
        let Some(info) = crate::access::accessible_info(app, id) else {
            continue;
        };
        let (name, desc) = (cstr(&info.name), cstr(&info.description));
        unsafe { (api().ccl_widget_set_accessible)(n.outer, name.as_ptr(), desc.as_ptr()) };
        if active && let Some(items) = crate::access::tree::list_view_items(app, id) {
            let labels: Vec<_> = items
                .iter()
                .map(|i| (cstr(&i.name), cstr(&i.description)))
                .collect();
            let rows: Vec<_> = items
                .iter()
                .zip(&labels)
                .map(|(i, (name, description))| AccessibleListRow {
                    key: i.key as c_int,
                    selected: i.states.selected.into(),
                    x: i.bounds.left,
                    y: i.bounds.top,
                    width: i.bounds.width(),
                    height: i.bounds.height(),
                    name: name.as_ptr(),
                    description: description.as_ptr(),
                })
                .collect();
            unsafe {
                (api().ccl_accessible_list_rows)(n.outer, rows.as_ptr(), rows.len() as c_int)
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_message_box_answers_cancel_first() {
        assert_eq!(
            escape_index(&[MsgDlgBtn::Yes, MsgDlgBtn::No, MsgDlgBtn::Cancel]),
            2
        );
        assert_eq!(escape_index(&[MsgDlgBtn::Yes, MsgDlgBtn::No]), 1);
        assert_eq!(escape_index(&[MsgDlgBtn::Ok]), 0);
        assert_eq!(escape_index(&[MsgDlgBtn::Abort, MsgDlgBtn::Retry]), 1);
    }

    #[test]
    fn a_palette_maps_system_colours_to_roles() {
        let pairs = palette_pairs(|s| match s {
            SystemColor::Window => Color::Rgb(1, 2, 3),
            SystemColor::BtnFace => Color::Rgb(9, 9, 9),
            _ => Color::Rgb(0, 0, 0),
        });
        assert!(pairs.contains(&(role::BASE, 0x010203)));
        assert!(pairs.contains(&(role::WINDOW, 0x090909)));
        assert!(pairs.iter().any(|(r, _)| r & DISABLED != 0));
    }
}
