//! `SplashScreen`: a small window that is on the screen before the
//! program has an [`App`](crate::app::App), and says what the start is
//! doing while the real window is made.
//!
//! It is not a CCL form (those need the application, which is what the
//! start is making).  On Windows it is a plain borderless, topmost,
//! no-activate Win32 window on a thread of its own, opened by the first
//! lines of `main`, so it keeps moving (the bar eases to its goal, a
//! highlight sweeps along it) while the main thread is busy.  Off Windows
//! it does nothing ([`SplashScreen::is_active`] is false) and the calls
//! only keep the state.
//!
//! ```no_run
//! use ccl::splash::{SplashOptions, SplashScreen};
//!
//! let splash = SplashScreen::show(SplashOptions { title: "My Program".into(), subtitle: "Does things".into(), ..SplashOptions::default() });
//! splash.step(0.3, "Loading settings");
//! // ... build the app ...
//! splash.finish(); // fades once the program's own window is up
//! ```
//!
//! [`step`](SplashScreen::step) only ever moves forward.  The splash goes
//! away by itself: [`finish`](SplashScreen::finish) fades it once a visible
//! window of the program (CCL's `CCLForm` class) exists, [`close`](SplashScreen::close)
//! takes it away now (a crash while starting, so that its dialog is not
//! under it), and after [`SplashOptions::timeout`] it leaves anyway.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[cfg(windows)]
mod win;

/// The colors of the splash, as `0xRRGGBB`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplashColors {
    pub background: u32,
    pub border: u32,
    /// The empty part of the progress bar.
    pub track: u32,
    pub accent: u32,
    /// The highlight that sweeps along the filled part.
    pub shine: u32,
    pub title: u32,
    pub subtitle: u32,
    pub status: u32,
    pub faint: u32,
}

impl Default for SplashColors {
    fn default() -> Self {
        SplashColors {
            background: 0x17191E,
            border: 0x30343C,
            track: 0x2A2D34,
            accent: 0xE4572E,
            shine: 0xFF9A73,
            title: 0xF4F5F7,
            subtitle: 0x9AA0AA,
            status: 0xC9CDD4,
            faint: 0x6C727D,
        }
    }
}

/// What the splash shows.
#[derive(Clone, Debug, PartialEq)]
pub struct SplashOptions {
    /// The big name beside the icon.
    pub title: String,
    /// The line under it.
    pub subtitle: String,
    /// The window's own title (task switcher, screen readers).
    pub window_title: String,
    /// Bottom left (a version) and bottom right (an author).
    pub footer_left: String,
    pub footer_right: String,
    /// The id of an icon resource in the executable (`1`: the program's
    /// icon, see a `.rc` file); none when `None`.
    pub icon_resource: Option<u16>,
    /// The size at 96 DPI.
    pub width: i32,
    pub height: i32,
    pub colors: SplashColors,
    /// The window class whose first visible window of this process ends
    /// the splash after [`SplashScreen::finish`].
    pub wait_for_class: String,
    /// It leaves by itself after this long.
    pub timeout: Duration,
    /// The typeface (the title in its semibold face where there is one).
    pub font_face: String,
}

impl Default for SplashOptions {
    fn default() -> Self {
        SplashOptions {
            title: String::new(),
            subtitle: String::new(),
            window_title: String::new(),
            footer_left: String::new(),
            footer_right: String::new(),
            icon_resource: Some(1),
            width: 560,
            height: 276,
            colors: SplashColors::default(),
            wait_for_class: "CCLForm".into(),
            timeout: Duration::from_secs(25),
            font_face: "Segoe UI".into(),
        }
    }
}

/// What the splash's thread and the program share.
pub(crate) struct Shared {
    /// A window is on the screen (or about to be).
    pub(crate) active: AtomicBool,
    /// How far the start is (`f32` bits, 0 to 1): the bar's goal.
    pub(crate) goal: AtomicU32,
    pub(crate) text: Mutex<String>,
    /// The start is over: the splash fades once the program's window is up.
    pub(crate) finished: AtomicBool,
    /// The splash goes now.
    pub(crate) close: AtomicBool,
}

impl Shared {
    fn new() -> Shared {
        Shared {
            active: AtomicBool::new(false),
            goal: AtomicU32::new(0),
            text: Mutex::new(String::new()),
            finished: AtomicBool::new(false),
            close: AtomicBool::new(false),
        }
    }
}

/// A splash screen (see the [module](self)).  Cloning gives another
/// handle to the same window.
#[derive(Clone)]
pub struct SplashScreen {
    shared: Arc<Shared>,
}

impl std::fmt::Debug for SplashScreen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SplashScreen")
            .field("active", &self.is_active())
            .field("fraction", &self.fraction())
            .finish()
    }
}

impl SplashScreen {
    /// Opens the splash and returns at once; call it first in `main`.
    pub fn show(options: SplashOptions) -> SplashScreen {
        let shared = Arc::new(Shared::new());
        #[cfg(windows)]
        {
            shared.active.store(true, Ordering::Relaxed);
            let s = shared.clone();
            let started = std::thread::Builder::new()
                .name("splash".into())
                .spawn(move || win::run(s, options));
            if started.is_err() {
                shared.active.store(false, Ordering::Relaxed);
            }
        }
        #[cfg(not(windows))]
        let _ = options;
        SplashScreen { shared }
    }

    /// Whether a window is on the screen (false off Windows, after it has
    /// gone, or when it could not be made).
    pub fn is_active(&self) -> bool {
        self.shared.active.load(Ordering::Relaxed)
    }

    /// Where the start is: the bar's goal (0 to 1) and the words under it.
    /// The goal only ever moves forward.
    pub fn step(&self, fraction: f32, text: &str) {
        let f = if fraction.is_finite() {
            fraction.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if f >= self.fraction() {
            self.shared.goal.store(f.to_bits(), Ordering::Relaxed);
        }
        if let Ok(mut t) = self.shared.text.lock()
            && *t != text
        {
            *t = text.to_string();
        }
    }

    /// The bar's goal now.
    pub fn fraction(&self) -> f32 {
        f32::from_bits(self.shared.goal.load(Ordering::Relaxed))
    }

    /// The words under the bar now.
    pub fn text(&self) -> String {
        self.shared
            .text
            .lock()
            .map(|t| t.clone())
            .unwrap_or_default()
    }

    /// The start is over: the bar fills, and the splash fades once the
    /// program's window is up.
    pub fn finish(&self) {
        if self.is_active() {
            self.step(1.0, &self.text());
            self.shared.finished.store(true, Ordering::Relaxed);
        }
    }

    /// Takes the splash away now.
    pub fn close(&self) {
        self.shared.close.store(true, Ordering::Relaxed);
    }
}

/// `"37%"` for a bar at `shown`.
#[cfg(any(windows, test))]
pub(crate) fn percent(shown: f32) -> String {
    format!("{}%", (shown.clamp(0.0, 1.0) * 100.0).round() as i32)
}

/// The bar one tick (16 ms) later: it eases towards `goal` (a part of the
/// way, at least a hair, never past it), so a jump of the goal is a glide.
#[cfg(any(windows, test))]
pub(crate) fn ease(shown: f32, goal: f32) -> f32 {
    if shown >= goal {
        return goal;
    }
    let next = shown + ((goal - shown) * 0.14).max(0.0015);
    next.min(goal)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quiet() -> SplashScreen {
        // The state without a window.
        SplashScreen {
            shared: Arc::new(Shared::new()),
        }
    }

    #[test]
    fn steps_only_move_forward_and_the_words_are_the_latest() {
        let s = quiet();
        s.step(0.4, "a");
        s.step(0.2, "b");
        assert_eq!(s.fraction(), 0.4);
        assert_eq!(s.text(), "b");
        s.step(7.0, "d");
        assert_eq!((s.fraction(), s.text()), (1.0, "d".to_string()));
    }

    #[test]
    fn finish_needs_a_window_and_close_is_a_flag() {
        let s = quiet();
        s.finish();
        assert_eq!(s.fraction(), 0.0);
        assert!(!s.shared.finished.load(Ordering::Relaxed));
        s.shared.active.store(true, Ordering::Relaxed);
        s.step(0.5, "x");
        s.finish();
        assert_eq!((s.fraction(), s.text().as_str()), (1.0, "x"));
        assert!(s.shared.finished.load(Ordering::Relaxed));
        s.close();
        assert!(s.shared.close.load(Ordering::Relaxed));
    }

    #[test]
    fn the_bar_eases_and_never_overshoots() {
        let mut shown = 0.0;
        let mut steps = 0;
        while shown < 0.5 {
            let next = ease(shown, 0.5);
            assert!(next > shown && next <= 0.5);
            shown = next;
            steps += 1;
            assert!(steps < 200, "it arrives");
        }
        assert_eq!(ease(0.7, 0.5), 0.5, "a goal behind is reached at once");
        assert_eq!(percent(0.376), "38%");
        assert_eq!(percent(2.0), "100%");
    }

    #[cfg(windows)]
    #[test]
    fn a_splash_can_be_shown_and_closed() {
        // A real window (a host without a desktop ends it at once).
        let s = SplashScreen::show(SplashOptions {
            title: "Test".into(),
            icon_resource: None,
            ..SplashOptions::default()
        });
        s.step(0.5, "Working");
        s.close();
        for _ in 0..150 {
            if !s.is_active() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!s.is_active(), "it fades and goes");
    }
}
