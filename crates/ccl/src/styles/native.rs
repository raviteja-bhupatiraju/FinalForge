//! The widgetset side of a style: native dark mode (title bars, common
//! controls, menus on Win32; `gtk-application-prefer-dark-theme` and the
//! native widgets' colors on GTK) and the system's colors.

use super::Palette;
use crate::app::App;
use crate::types::SystemColor;

/// Applies the light or dark native look (`base`: the palette in effect).
pub(super) fn apply(app: &mut App, dark: bool, base: Option<&'static Palette>) {
    let _ = (dark, base);
    let Some(ws) = app.ws_ref() else { return };
    let _any = ws.as_any();
    #[cfg(windows)]
    let win32 = _any.is::<crate::widgetsets::win32::Win32Widgetset>();
    #[cfg(feature = "gtk")]
    let gtk = _any.is::<crate::widgetsets::gtk::GtkWidgetset>();
    #[cfg(feature = "qt")]
    if _any.is::<crate::widgetsets::qt::QtWidgetset>() {
        crate::widgetsets::qt::theme::apply(app, dark, base);
    }
    #[cfg(windows)]
    if win32 {
        crate::widgetsets::win32::theme::apply(app, dark);
    }
    #[cfg(feature = "gtk")]
    if gtk {
        crate::widgetsets::gtk::theme::apply(app, dark, base);
    }
}

/// The system's colors (`GetSysColor` on Windows; the high contrast
/// colors in high contrast mode), `None` where there is no such palette.
pub(super) fn system_colors(_app: &App) -> Option<[u32; SystemColor::COUNT]> {
    #[cfg(windows)]
    return Some(crate::widgetsets::win32::theme::system_colors());
    #[cfg(not(windows))]
    None
}
