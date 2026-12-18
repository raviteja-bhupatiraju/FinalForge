//! Progress on a form's task bar button (WPF `TaskbarItemInfo.ProgressState`
//! / `ProgressValue`, Win32 `ITaskbarList3`).
//!
//! [`App::set_taskbar_progress`] asks the widgetset
//! ([`Widgetset::set_taskbar_progress`](crate::widgetset::Widgetset::set_taskbar_progress));
//! Win32 shows it with feature `taskbar`, every other case ignores it.  A
//! [`crate::asyncui::Progress`] reporter can drive it from a worker thread.

use crate::app::App;
use crate::component::ComponentId;

/// `TaskbarItemProgressState` / `TBPFLAG`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TaskbarState {
    /// No progress shown (`TBPF_NOPROGRESS`).
    #[default]
    None,
    /// A marquee: busy, amount unknown.
    Indeterminate,
    /// Green bar at `completed / total`.
    Normal,
    /// Red bar.
    Error,
    /// Yellow bar.
    Paused,
}

/// What a task bar button shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TaskbarProgress {
    pub state: TaskbarState,
    pub completed: u64,
    pub total: u64,
}

impl TaskbarProgress {
    /// Nothing (the normal button).
    pub const NONE: TaskbarProgress = TaskbarProgress {
        state: TaskbarState::None,
        completed: 0,
        total: 0,
    };
    /// A marquee.
    pub const INDETERMINATE: TaskbarProgress = TaskbarProgress {
        state: TaskbarState::Indeterminate,
        completed: 0,
        total: 0,
    };
    /// `completed` of `total` done.
    pub fn normal(completed: u64, total: u64) -> Self {
        TaskbarProgress {
            state: TaskbarState::Normal,
            completed: completed.min(total),
            total,
        }
    }
    /// A fraction (0.0 to 1.0) done.
    pub fn fraction(f: f64) -> Self {
        TaskbarProgress::normal((f.clamp(0.0, 1.0) * 1000.0).round() as u64, 1000)
    }
    /// The same amount in another state (`Error`, `Paused`).
    pub fn with_state(mut self, state: TaskbarState) -> Self {
        self.state = state;
        self
    }
}

impl App {
    /// Shows `progress` on the task bar button of `form` (or of the main
    /// form, for a form without one of its own).
    pub fn set_taskbar_progress(
        &mut self,
        form: impl Into<ComponentId>,
        progress: TaskbarProgress,
    ) {
        let form = form.into();
        self.with_ws(|app, ws| ws.set_taskbar_progress(app, form, progress));
    }
}

/// The desktop file the Linux launcher knows the program by (the Unity
/// launcher API that the GTK widgetset's task bar progress uses):
/// `CCL_DESKTOP_ID` when set, else the one given to [`set_desktop_id`],
/// else the executable's name plus `.desktop`.
#[cfg(feature = "taskbar")]
pub fn desktop_id() -> String {
    if let Ok(v) = std::env::var("CCL_DESKTOP_ID")
        && !v.is_empty()
    {
        return v;
    }
    if let Some(v) = DESKTOP_ID.lock().ok().and_then(|g| g.clone()) {
        return v;
    }
    let exe = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "ccl-app".into());
    format!("{exe}.desktop")
}

/// Sets the desktop file name for [`desktop_id`] (`myapp.desktop`; the
/// `.desktop` is added when missing).
#[cfg(feature = "taskbar")]
pub fn set_desktop_id(id: &str) {
    let id = if id.ends_with(".desktop") {
        id.to_string()
    } else {
        format!("{id}.desktop")
    };
    if let Ok(mut g) = DESKTOP_ID.lock() {
        *g = Some(id);
    }
}

#[cfg(feature = "taskbar")]
static DESKTOP_ID: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
