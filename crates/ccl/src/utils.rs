//! Small platform services: opening a URL or a document with the system's
//! program (`OpenURL`, `OpenDocument`), system metrics, and the desktop's
//! theme settings: dark mode, high contrast, accent color, reduced motion,
//! caret blink and double-click times, wheel scroll lines and the text
//! scale factor (N4).  `OnSettingChange` tells when they change (`section`
//! `Theme`, `HighContrast`, `Accent`, ...); the active style
//! (`ccl::styles`) follows the dark mode and high contrast settings.

use std::sync::atomic::{AtomicU8, Ordering};

use crate::app::App;
use crate::types::Color;

crate::ccl_enum! {
    /// A system metric (`GetSystemMetrics`, `Mouse.DragThreshold`...).
    pub enum SystemMetric {
        ScrollBarWidth => "smScrollBarWidth",
        ScrollBarHeight => "smScrollBarHeight",
        CaptionHeight => "smCaptionHeight",
        MenuHeight => "smMenuHeight",
        BorderWidth => "smBorderWidth",
        IconWidth => "smIconWidth",
        SmallIconWidth => "smSmallIconWidth",
        CursorWidth => "smCursorWidth",
        DoubleClickTime => "smDoubleClickTime",
        DoubleClickWidth => "smDoubleClickWidth",
        DragThreshold => "smDragThreshold",
        WheelScrollLines => "smWheelScrollLines",
        CaretBlinkTime => "smCaretBlinkTime",
    }
}

impl SystemMetric {
    /// The value used where the widgetset does not know it (Windows' at
    /// 96 DPI).
    pub fn default_value(self) -> i32 {
        match self {
            SystemMetric::ScrollBarWidth | SystemMetric::ScrollBarHeight => 17,
            SystemMetric::CaptionHeight => 23,
            SystemMetric::MenuHeight => 20,
            SystemMetric::BorderWidth => 1,
            SystemMetric::IconWidth | SystemMetric::CursorWidth => 32,
            SystemMetric::SmallIconWidth => 16,
            SystemMetric::DoubleClickTime => 500,
            SystemMetric::DoubleClickWidth => 4,
            SystemMetric::DragThreshold => crate::dragdrop::DRAG_THRESHOLD,
            SystemMetric::WheelScrollLines => 3,
            SystemMetric::CaretBlinkTime => 530,
        }
    }
}

/// Which links [`open_url`] opens: web and mail only (the system's
/// handlers would also start a program given its path).
fn is_web_link(url: &str) -> bool {
    let scheme = url.split_once(':').map(|(s, _)| s.to_ascii_lowercase());
    matches!(scheme.as_deref(), Some("http" | "https" | "mailto" | "ftp"))
}

/// `OpenURL`: opens a web or mail link in the system's browser or mail
/// program.  `false` when it is not such a link or nothing could open it.
pub fn open_url(url: &str) -> bool {
    is_web_link(url) && shell_open(url)
}

/// `OpenDocument`: opens file `path` with the program the system
/// associates with it.  `false` when the file does not exist or nothing
/// could open it.
pub fn open_document(path: &str) -> bool {
    let path = path.strip_prefix(r"\\?\").unwrap_or(path);
    std::path::Path::new(path).exists() && shell_open(path)
}

#[cfg(windows)]
fn shell_open(target: &str) -> bool {
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            hwnd: *mut std::ffi::c_void,
            op: *const u16,
            file: *const u16,
            params: *const u16,
            dir: *const u16,
            show: i32,
        ) -> isize;
    }
    let wide = |s: &str| {
        s.encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<u16>>()
    };
    let (op, file) = (wide("open"), wide(target));
    // SW_SHOWNORMAL; a result above 32 is success.
    let code = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    };
    code > 32 || {
        eprintln!("ShellExecuteW(open, {target}) failed with {code}; trying cmd start");
        start_with_cmd(target)
    }
}

/// `cmd /c start "" <target>`: the fallback when ShellExecute finds no handler.
#[cfg(windows)]
fn start_with_cmd(target: &str) -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("cmd")
        .args(["/c", "start", ""])
        .arg(target)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(target_os = "macos")]
fn shell_open(target: &str) -> bool {
    spawn_reaped(std::process::Command::new("open").arg(target))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn shell_open(target: &str) -> bool {
    spawn_reaped(std::process::Command::new("xdg-open").arg(target))
}

/// Starts a short-lived opener and waits for it on a thread, so it doesn't
/// stay a zombie until the application exits.
#[cfg(unix)]
fn spawn_reaped(cmd: &mut std::process::Command) -> bool {
    use std::process::Stdio;
    match cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            true
        }
        Err(_) => false,
    }
}

#[cfg(not(any(windows, unix)))]
fn shell_open(_target: &str) -> bool {
    false
}

impl App {
    /// A system metric (the widgetset's, else [`SystemMetric::default_value`]).
    pub fn system_metric(&self, m: SystemMetric) -> i32 {
        if let Some(v) = crate::styles::sys_metric(m) {
            return v;
        }
        self.ws_ref()
            .and_then(|ws| ws.system_metric(m))
            .unwrap_or_else(|| m.default_value())
    }

    /// Whether the desktop uses a dark color theme (`false` when
    /// unknown).  `OnSettingChange` fires when it changes.
    pub fn dark_mode(&self) -> bool {
        self.ws_ref().and_then(|ws| ws.dark_mode()).unwrap_or(false)
    }

    /// Whether the desktop's high contrast mode is on (`OnSettingChange`
    /// with `HighContrast` when it changes).  The style manager then uses
    /// the high contrast colors (`ccl::styles::high_contrast_style`).
    pub fn high_contrast(&self) -> bool {
        self.ws_ref()
            .and_then(|ws| ws.high_contrast())
            .unwrap_or_else(os_high_contrast)
    }

    /// The desktop's accent color (Windows' accent color; `None` where
    /// there is none).  `OnSettingChange` with `Accent` when it changes.
    pub fn accent_color(&self) -> Option<Color> {
        self.ws_ref()
            .and_then(|ws| ws.accent_color())
            .or_else(os_accent_color)
    }

    /// The caret blink interval in milliseconds (`GetCaretBlinkTime`).
    pub fn caret_blink_time(&self) -> i32 {
        self.system_metric(SystemMetric::CaretBlinkTime)
    }

    /// The double-click interval in milliseconds.
    pub fn double_click_time(&self) -> i32 {
        self.system_metric(SystemMetric::DoubleClickTime)
    }

    /// The lines one wheel notch scrolls.
    pub fn wheel_scroll_lines(&self) -> i32 {
        self.system_metric(SystemMetric::WheelScrollLines)
    }

    /// The user's text scale ("Make text bigger" on Windows, the GTK text
    /// scaling factor): 1.0 is normal, up to 2.25.
    pub fn text_scale_factor(&self) -> f64 {
        self.ws_ref()
            .and_then(|ws| ws.text_scale_factor())
            .or_else(os_text_scale_factor)
            .unwrap_or(1.0)
    }
}

#[cfg(windows)]
fn os_high_contrast() -> bool {
    crate::widgetsets::win32::theme::high_contrast()
}
#[cfg(not(windows))]
fn os_high_contrast() -> bool {
    false
}

#[cfg(windows)]
fn os_accent_color() -> Option<Color> {
    crate::widgetsets::win32::theme::accent_color()
}
#[cfg(not(windows))]
fn os_accent_color() -> Option<Color> {
    None
}

#[cfg(windows)]
fn os_text_scale_factor() -> Option<f64> {
    crate::widgetsets::win32::theme::text_scale_factor()
}
#[cfg(not(windows))]
fn os_text_scale_factor() -> Option<f64> {
    None
}

/// Simulated desktop settings for a widgetset without a desktop (the text
/// widgetset, tests): each `Some` replaces the system's answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SystemSettings {
    pub dark_mode: Option<bool>,
    pub high_contrast: Option<bool>,
    pub accent_color: Option<Color>,
    pub text_scale_factor: Option<f64>,
    pub caret_blink_time: Option<i32>,
    pub double_click_time: Option<i32>,
    pub wheel_scroll_lines: Option<i32>,
}

impl SystemSettings {
    /// The simulated value of a metric.
    pub fn metric(&self, m: SystemMetric) -> Option<i32> {
        match m {
            SystemMetric::CaretBlinkTime => self.caret_blink_time,
            SystemMetric::DoubleClickTime => self.double_click_time,
            SystemMetric::WheelScrollLines => self.wheel_scroll_lines,
            _ => None,
        }
    }
}

/// 0: ask the system, 1: reduced, 2: full motion.
static REDUCED_MOTION: AtomicU8 = AtomicU8::new(0);

/// Overrides the system's reduced-motion setting (`None`: ask the system
/// again).
pub fn set_reduced_motion(v: Option<bool>) {
    REDUCED_MOTION.store(
        match v {
            None => 0,
            Some(true) => 1,
            Some(false) => 2,
        },
        Ordering::Relaxed,
    );
}

/// Whether animations should be skipped (N4; `Animator`, the toggle
/// switch and other animated controls obey it): [`set_reduced_motion`],
/// else on Windows the "Show animations in Windows" setting
/// (`SPI_GETCLIENTAREAANIMATION`); elsewhere `false`.
pub fn reduced_motion() -> bool {
    match REDUCED_MOTION.load(Ordering::Relaxed) {
        1 => true,
        2 => false,
        _ => system_reduced_motion(),
    }
}

#[cfg(windows)]
fn system_reduced_motion() -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(
            action: u32,
            param: u32,
            pv: *mut core::ffi::c_void,
            win_ini: u32,
        ) -> i32;
    }
    const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;
    let mut on: i32 = 1;
    // SAFETY: the call writes one BOOL into `on`.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut on as *mut i32).cast(),
            0,
        )
    };
    ok != 0 && on == 0
}

#[cfg(not(windows))]
fn system_reduced_motion() -> bool {
    false
}

/// A stable sort by key for the short lists of the core (menu items,
/// monitors, font names): insertion sort, a few hundred bytes of code
/// instead of the standard library's merge sort for each element type.
pub(crate) fn small_sort_by_key<T, K: Ord>(v: &mut [T], mut key: impl FnMut(&T) -> K) {
    for i in 1..v.len() {
        let mut j = i;
        while j > 0 && key(&v[j - 1]) > key(&v[j]) {
            v.swap(j - 1, j);
            j -= 1;
        }
    }
}

/// `p` without the `\\?\` prefix `canonicalize` gives on Windows (`\\?\UNC\server\share` back to
/// `\\server\share`).
// Used by the toast and media widgets, which not every feature set builds (the C library has neither).
#[allow(dead_code)]
pub(crate) fn plain_path(p: &std::path::Path) -> String {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\UNC\") {
        Some(rest) => format!(r"\\{rest}"),
        None => s.strip_prefix(r"\\?\").unwrap_or(&s).to_string(),
    }
}
