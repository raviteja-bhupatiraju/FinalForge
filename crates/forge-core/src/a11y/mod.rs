//! Accessibility of the IDE itself (not of the forms it designs: that is
//! Form > Check Form Accessibility, `designer::ide::features::a11y`).
//!
//! What CCL gives the IDE (feature `accessibility`): every control has an
//! [`ccl::access::AccessibleInfo`] (role, name, description, states), the
//! Win32 widgetset serves CCL-painted controls through UI Automation
//! (AccessKit) and keeps the native providers of the native ones, the GTK
//! one sets ATK names and roles.  What the IDE adds here:
//!
//! * [`audit`]: walks the component tree, lists the controls a user can
//!   focus that have no accessible name, and [`audit::name_controls`] gives
//!   every one a name from what the control has (hint, caption, the tab or
//!   group it sits in, its component name), so no call site has to.
//! * [`contrast`] and [`themes`]: WCAG contrast ratios, checked on every
//!   bundled theme by a unit test, and the IDE's two high contrast themes.
//! * [`scale`]: the UI size setting (fonts of every control, following the
//!   OS text size by default).
//! * [`announce`]: status messages for screen readers.
//! * [`Motion`]: reduced motion.
//!
//! The IDE feature that wires these to settings, Tools > Options and the
//! command palette is `designer::ide::features::access`.

pub mod audit;
pub mod contrast;
pub mod scale;
pub mod themes;

use std::cell::{Cell, RefCell};

use ccl::access::AccessibilityEvent;
use ccl::app::App;
use ccl::comctrls::StatusBar;
use ccl::component::Handle;

/// The motion setting (`a11y.motion`): follow the OS, or force either.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    System,
    Reduced,
    Full,
}

impl Motion {
    pub fn parse(s: &str) -> Motion {
        match s.trim().to_ascii_lowercase().as_str() {
            "reduce" | "reduced" => Motion::Reduced,
            "full" => Motion::Full,
            _ => Motion::System,
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Motion::System => "system",
            Motion::Reduced => "reduce",
            Motion::Full => "full",
        }
    }
    /// Tells CCL (animations, transitions, skeletons, the toggle switch
    /// all ask it).
    pub fn apply(self) {
        ccl::utils::set_reduced_motion(match self {
            Motion::System => None,
            Motion::Reduced => Some(true),
            Motion::Full => Some(false),
        });
    }
}

thread_local! {
    static ANNOUNCING: Cell<bool> = const { Cell::new(true) };
    static LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// How many announcements [`recent_announcements`] keeps.
const LOG_LIMIT: usize = 50;

/// Whether status messages are announced (Tools > Options > Accessibility
/// and Language; on by default).
pub fn set_announcing(on: bool) {
    ANNOUNCING.with(|a| a.set(on));
}

pub fn announcing() -> bool {
    ANNOUNCING.with(Cell::get)
}

/// Tells assistive technology about a status message.
///
/// The widgetset hook ([`App::notify_accessibility`] with
/// [`AccessibilityEvent::Announce`]) is called, and the status bar's
/// accessible description becomes the message with a name-change event, so
/// a screen reader's "read status bar" command (Narrator Caps+End, NVDA
/// Insert+End) reads the latest one even where the widgetset does not turn
/// `Announce` into a live region (today neither Win32 nor GTK does: see the
/// notes in `docs`).  The last [`LOG_LIMIT`] are kept for tests.
pub fn announce(app: &mut App, status: Option<Handle<StatusBar>>, text: &str) {
    if text.trim().is_empty() || !announcing() {
        return;
    }
    let fresh = LOG.with(|l| {
        let mut l = l.borrow_mut();
        if l.last().is_some_and(|last| last == text) {
            return false;
        }
        l.push(text.to_string());
        if l.len() > LOG_LIMIT {
            l.remove(0);
        }
        true
    });
    if !fresh {
        return;
    }
    if let Some(s) = status.filter(|s| app.exists(s.id())) {
        if let Some(c) = app.control_mut(s.id()) {
            c.ctl_mut().set_accessible_description(text);
        }
        app.notify_accessibility(s.id(), AccessibilityEvent::NameChange);
        app.notify_accessibility(s.id(), AccessibilityEvent::Announce(text.to_string()));
    }
}

/// The messages announced lately, oldest first.
pub fn recent_announcements() -> Vec<String> {
    LOG.with(|l| l.borrow().clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_keys_parse_back_and_apply_sets_the_global_reduced_motion_flag() {
        for m in [Motion::System, Motion::Reduced, Motion::Full] {
            assert_eq!(Motion::parse(m.key()), m);
        }
        Motion::Reduced.apply();
        assert!(ccl::utils::reduced_motion());
        Motion::Full.apply();
        assert!(!ccl::utils::reduced_motion());
        Motion::System.apply();
    }
}
