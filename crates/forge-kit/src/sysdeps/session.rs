//! The desktop session at start: settings the toolkit reads from the
//! environment, decided from the desktop ([`super::Desktop`]) before
//! anything opens a window.

use super::distro::{Desktop, DesktopKind};

/// `GTK_USE_PORTAL=1` makes GTK's file dialogs go through
/// xdg-desktop-portal, which on KDE is the Plasma dialog.  Set on KDE when
/// the KDE portal backend is installed and the user has not chosen.
pub fn portal_variable(
    desktop: &Desktop,
    already_set: bool,
    kde_portal_installed: bool,
) -> Option<(&'static str, &'static str)> {
    (desktop.kind == DesktopKind::Kde && !already_set && kde_portal_installed)
        .then_some(("GTK_USE_PORTAL", "1"))
}

/// Whether KDE's portal backend is installed (its service file or portal definition).
pub fn kde_portal_installed() -> bool {
    [
        "/usr/share/xdg-desktop-portal/portals/kde.portal",
        "/usr/share/dbus-1/services/org.freedesktop.impl.portal.desktop.kde.service",
        "/usr/lib/systemd/user/plasma-xdg-desktop-portal-kde.service",
    ]
    .iter()
    .any(|p| std::path::Path::new(p).exists())
}

/// Called first in `main`, before any thread starts.
pub fn prepare() {
    if !cfg!(target_os = "linux") {
        return;
    }
    let d = Desktop::detect();
    if let Some((k, v)) = portal_variable(
        &d,
        std::env::var_os("GTK_USE_PORTAL").is_some(),
        kde_portal_installed(),
    ) {
        // SAFETY: the program has only its main thread yet.
        unsafe { std::env::set_var(k, v) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_portal_is_asked_for_on_kde_only() {
        let kde = Desktop::from_env("KDE", "wayland", true, false);
        let gnome = Desktop::from_env("GNOME", "wayland", true, false);
        assert_eq!(
            portal_variable(&kde, false, true),
            Some(("GTK_USE_PORTAL", "1"))
        );
        assert_eq!(
            portal_variable(&kde, true, true),
            None,
            "the user's choice stays"
        );
        assert_eq!(
            portal_variable(&kde, false, false),
            None,
            "no KDE portal installed"
        );
        assert_eq!(portal_variable(&gnome, false, true), None);
    }
}
