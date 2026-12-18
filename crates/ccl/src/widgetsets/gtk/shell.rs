//! Package F's GTK side: cursor names for the extra shapes.  The rest of
//! the framework services (monitors, fonts, clipboard formats, file drop)
//! fall back to the application's defaults on GTK for now.

use crate::types::Cursor;

/// The CSS cursor name of a shape the main mapping leaves out.
pub(super) fn cursor_name(c: Cursor) -> Option<&'static str> {
    match c {
        Cursor::NoDrop => Some("no-drop"),
        Cursor::MultiDrag => Some("copy"),
        Cursor::AppStart => Some("progress"),
        Cursor::Help => Some("help"),
        Cursor::UpArrow => Some("default"),
        Cursor::SqlWait => Some("wait"),
        _ => None,
    }
}
