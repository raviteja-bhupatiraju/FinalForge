//! The pure logic of the phone integration (no Skia, no JNI): safe-area math, damage rectangles,
//! dialog geometry, the date picker's calendar, and the parsing of Storage Access Framework URIs.
//! Kept apart so it is tested on every platform (`tests_platform.rs`).

use std::cell::Cell;

use super::host::Insets;
use crate::types::{Rect, Size};

// ---------------------------------------------------------------------------
// Safe area
// ---------------------------------------------------------------------------

/// What the system bars, the display cutout and the soft keyboard cover, in logical pixels (dp on Android).
/// An app with an edge-to-edge window pads its content with it ([`safe_area`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SafeArea {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl SafeArea {
    /// The insets of device pixels at `scale`, rounded outward so that nothing hides behind a bar.  While the
    /// keyboard is up the navigation bar is behind it: the bottom is then 0 (the form ends at the keyboard).
    pub fn from_pixels(i: Insets, ime: i32, scale: f32) -> SafeArea {
        let dp = |v: i32| {
            if v <= 0 {
                0
            } else {
                (v as f32 / scale.max(0.5)).ceil() as i32
            }
        };
        SafeArea {
            left: dp(i.left),
            top: dp(i.top),
            right: dp(i.right),
            bottom: if ime > 0 { 0 } else { dp(i.bottom) },
        }
    }
}

thread_local! {
    static SAFE: Cell<SafeArea> = const { Cell::new(SafeArea { left: 0, top: 0, right: 0, bottom: 0 }) };
}

/// The safe area of the window now: the height of the status bar at the top, of the navigation bar (or gesture
/// area) at the bottom, the cutout's width at the sides.  All zero where the system bars do not cover the window
/// (desktop, or a host that keeps the form inside the bars).  The base form is already inside the left and right
/// values; the top and bottom are what the app bar and the navigation bar pad themselves with.
pub fn safe_area() -> SafeArea {
    SAFE.with(Cell::get)
}

pub(crate) fn set_safe_area(s: SafeArea) -> bool {
    SAFE.with(|c| c.replace(s) != s)
}

/// The area of the window (logical) a base form takes: full height edge to edge (the bars are painted by the
/// form's own bars), shortened by the keyboard; inside the bars otherwise.
pub fn form_area(extent: Size, i: Insets, ime: i32, scale: f32, edge_to_edge: bool) -> Rect {
    let up = |v: i32| (v.max(0) as f32 / scale.max(0.5)).ceil() as i32;
    if edge_to_edge {
        let bottom = if ime > 0 {
            extent.cy - up(ime)
        } else {
            extent.cy
        };
        let left = up(i.left);
        Rect::new(
            left,
            0,
            (extent.cx - up(i.right)).max(left + 1),
            bottom.max(1),
        )
    } else {
        Rect::new(
            up(i.left),
            up(i.top),
            (extent.cx - up(i.right)).max(up(i.left) + 1),
            (extent.cy - up(i.bottom)).max(up(i.top) + 1),
        )
    }
}

/// Whether icons on a bar over `(r, g, b)` should be dark (the background is light): the WCAG relative
/// luminance is above the point where black text has the better contrast.
pub fn wants_dark_icons(r: u8, g: u8, b: u8) -> bool {
    let lin = |v: u8| {
        let c = v as f32 / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b) > 0.179
}

// ---------------------------------------------------------------------------
// Damage
// ---------------------------------------------------------------------------

/// What of a window changed since its last frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Damage {
    #[default]
    Nothing,
    Region(Rect),
    Everything,
}

impl Damage {
    /// Adds a changed rectangle (logical pixels).
    pub fn add(&mut self, r: Rect) {
        if r.is_empty() {
            return;
        }
        *self = match *self {
            Damage::Nothing => Damage::Region(r),
            Damage::Region(o) => Damage::Region(union(o, r)),
            Damage::Everything => Damage::Everything,
        };
    }
    pub fn everything(&mut self) {
        *self = Damage::Everything;
    }
    pub fn is_nothing(&self) -> bool {
        *self == Damage::Nothing
    }
    /// The device pixel rectangle `(left, top, right, bottom)` to repaint on a surface of `size` device pixels at
    /// `scale`, or `None` for all of it.  Rounded outward, grown by one pixel for antialiased edges, clipped to the
    /// surface; a region that covers most of the surface is the whole of it (copying is cheaper than clipping then).
    pub fn device_rect(&self, scale: f32, size: (i32, i32)) -> Option<(i32, i32, i32, i32)> {
        let Damage::Region(r) = *self else {
            return None;
        };
        let l = ((r.left as f32 * scale).floor() as i32 - 1).max(0);
        let t = ((r.top as f32 * scale).floor() as i32 - 1).max(0);
        let rr = ((r.right as f32 * scale).ceil() as i32 + 1).min(size.0);
        let b = ((r.bottom as f32 * scale).ceil() as i32 + 1).min(size.1);
        if rr <= l || b <= t {
            return Some((0, 0, 0, 0));
        }
        let area = (rr - l) as i64 * (b - t) as i64;
        if area * 10 >= size.0 as i64 * size.1 as i64 * 8 {
            return None;
        }
        Some((l, t, rr, b))
    }
}

fn union(a: Rect, b: Rect) -> Rect {
    Rect::new(
        a.left.min(b.left),
        a.top.min(b.top),
        a.right.max(b.right),
        a.bottom.max(b.bottom),
    )
}

/// How far a control's drawing may reach past its bounds (focus rings, shadows, ripples), logical pixels.
pub const DAMAGE_MARGIN: i32 = 24;

// ---------------------------------------------------------------------------
// Pixel snapping
// ---------------------------------------------------------------------------

/// The logical coordinate nearest to `v` that is a whole device pixel at `scale`.
pub fn snap(v: f32, scale: f32) -> f32 {
    (v * scale).round() / scale
}

/// The device width of a hairline (1 dp): whole pixels, at least one.
pub fn hairline_px(scale: f32) -> f32 {
    scale.round().max(1.0)
}

// ---------------------------------------------------------------------------
// Dialog geometry (Material 3)
// ---------------------------------------------------------------------------

pub const DIALOG_RADIUS: i32 = 28;
pub const DIALOG_MIN_WIDTH: i32 = 280;
pub const DIALOG_MAX_WIDTH: i32 = 560;
pub const DIALOG_PADDING: i32 = 24;
pub const DIALOG_BUTTON_H: i32 = 40;

/// The card of an alert dialog: `content_h` tall (padding included), as wide as the window allows in 16 dp margins.
pub fn dialog_card(extent: Size, content_h: i32) -> Rect {
    let w = (extent.cx - 48).clamp(DIALOG_MIN_WIDTH.min(extent.cx - 16), DIALOG_MAX_WIDTH);
    let h = content_h.min(extent.cy - 48).max(40);
    Rect::bounds((extent.cx - w) / 2, ((extent.cy - h) / 2).max(24), w, h)
}

/// Text buttons of `widths` right-aligned in a card spanning `card_left..card_right`, 8 dp apart, 24 dp from the
/// right edge, wrapping to a second row (stacked, right-aligned) when they do not fit.  Returns the rectangles
/// (relative to `top`) and the number of rows.
pub fn button_row(card_left: i32, card_right: i32, top: i32, widths: &[i32]) -> (Vec<Rect>, i32) {
    let avail = card_right - card_left - 2 * DIALOG_PADDING + 16;
    let total: i32 = widths.iter().sum::<i32>() + 8 * (widths.len() as i32 - 1).max(0);
    let mut rects = vec![Rect::default(); widths.len()];
    if total <= avail {
        let mut x = card_right - DIALOG_PADDING + 8;
        for i in (0..widths.len()).rev() {
            x -= widths[i];
            rects[i] = Rect::bounds(x, top, widths[i], DIALOG_BUTTON_H);
            x -= 8;
        }
        (rects, 1)
    } else {
        let mut y = top;
        for i in (0..widths.len()).rev() {
            rects[i] = Rect::bounds(
                card_right - DIALOG_PADDING + 8 - widths[i],
                y,
                widths[i],
                DIALOG_BUTTON_H,
            );
            y += DIALOG_BUTTON_H + 4;
        }
        (rects, widths.len() as i32)
    }
}

/// The ease-out value of an enter/exit animation: `t` in 0..1 of the way.
pub fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t)
}

/// The enter animation of a dialog: (scrim opacity 0..1, card scale 0.8..1, card opacity) after `ms` of `duration`.
pub fn dialog_enter(ms: u64, duration: u64) -> (f32, f32, f32) {
    let e = ease_out(ms as f32 / duration.max(1) as f32);
    (e, 0.8 + 0.2 * e, (e * 1.6).min(1.0))
}

/// Where a snackbar goes: 16 dp from the sides (at most 344 wide on a phone, 568 on a tablet), 16 dp above
/// the bottom of the usable area.  `bar_h` is the navigation bar the snackbar must clear.
pub fn snackbar_rect(extent: Size, safe: SafeArea, height: i32, bar_h: i32) -> Rect {
    let w = (extent.cx - 32 - safe.left - safe.right).clamp(100, 568);
    let x = (extent.cx - w) / 2;
    let bottom = extent.cy - safe.bottom.max(0) - bar_h - 16;
    Rect::bounds(x, bottom - height, w, height)
}

/// How long a snackbar stays: 4 s, 10 s with an action (the user needs time to read and reach it).
pub fn snackbar_duration_ms(has_action: bool) -> u64 {
    if has_action { 10_000 } else { 4_000 }
}

// ---------------------------------------------------------------------------
// Calendar (date picker)
// ---------------------------------------------------------------------------

pub fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

pub fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if is_leap(y) {
                29
            } else {
                28
            }
        }
    }
}

/// 0 = Sunday ... 6 = Saturday.
pub fn weekday(y: i32, m: u32, d: u32) -> u32 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    ((y + y / 4 - y / 100 + y / 400 + T[(m - 1) as usize] + d as i32).rem_euclid(7)) as u32
}

/// The weeks of a month: rows of seven cells starting on `first_dow` (0 Sunday, 1 Monday), `None` outside the month.
pub fn month_grid(y: i32, m: u32, first_dow: u32) -> Vec<[Option<u32>; 7]> {
    let lead = (weekday(y, m, 1) + 7 - first_dow) % 7;
    let n = days_in_month(y, m);
    let mut rows = Vec::new();
    let mut day = 1i32 - lead as i32;
    while day <= n as i32 {
        let mut row = [None; 7];
        for cell in row.iter_mut() {
            if day >= 1 && day <= n as i32 {
                *cell = Some(day as u32);
            }
            day += 1;
        }
        rows.push(row);
    }
    rows
}

/// The month `delta` months from `(y, m)`.
pub fn add_months(y: i32, m: u32, delta: i32) -> (i32, u32) {
    let idx = y * 12 + (m as i32 - 1) + delta;
    (idx.div_euclid(12), (idx.rem_euclid(12) + 1) as u32)
}

/// A date inside `min..=max` (each `(y, m, d)`), the day clamped to the month.
pub fn clamp_date(
    date: (i32, u32, u32),
    min: Option<(i32, u32, u32)>,
    max: Option<(i32, u32, u32)>,
) -> (i32, u32, u32) {
    let (y, m, d) = date;
    let mut out = (y, m, d.clamp(1, days_in_month(y, m)));
    if let Some(lo) = min
        && out < lo
    {
        out = lo;
    }
    if let Some(hi) = max
        && out > hi
    {
        out = hi;
    }
    out
}

/// The date `days` after 1970-01-01 as (year, month, day) (proleptic Gregorian).
pub fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((if m <= 2 { y + 1 } else { y }) as i32, m, d)
}

/// Today (UTC).
pub fn today() -> (i32, u32, u32) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    civil_from_days(secs.div_euclid(86_400))
}

pub const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// The time picker's dial: the angle (degrees clockwise from 12 o'clock) of a touch at `(dx, dy)` from the dial's
/// center, and the value 0..`steps` it selects.
pub fn dial_value(dx: f32, dy: f32, steps: u32) -> u32 {
    let mut deg = dx.atan2(-dy).to_degrees();
    if deg < 0.0 {
        deg += 360.0;
    }
    ((deg / (360.0 / steps as f32)).round() as u32) % steps
}

// ---------------------------------------------------------------------------
// Storage Access Framework
// ---------------------------------------------------------------------------

/// A `content://` URI taken apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentUri {
    pub authority: String,
    /// The path segments, percent-decoded.
    pub segments: Vec<String>,
}

pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(h), Some(l)) = (
                (b[i + 1] as char).to_digit(16),
                (b[i + 2] as char).to_digit(16),
            )
        {
            out.push((h * 16 + l) as u8);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Parses `content://authority/seg/seg` (query and fragment dropped).
pub fn parse_content_uri(uri: &str) -> Option<ContentUri> {
    let rest = uri.strip_prefix("content://")?;
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    if authority.is_empty() {
        return None;
    }
    Some(ContentUri {
        authority: authority.to_string(),
        segments: path
            .split('/')
            .filter(|s| !s.is_empty())
            .map(percent_decode)
            .collect(),
    })
}

/// A file name for a picked document: the display name the provider gave, else the last path segment of the URI
/// (a document id `primary:Download/a.txt` gives `a.txt`), made safe as a single path component.
pub fn document_file_name(display_name: Option<&str>, uri: &str) -> String {
    let raw = display_name
        .filter(|n| !n.trim().is_empty())
        .map(str::to_string)
        .or_else(|| {
            let u = parse_content_uri(uri)?;
            let last = u.segments.last()?.clone();
            Some(last.rsplit(['/', ':']).next().unwrap_or(&last).to_string())
        });
    let name: String = raw
        .unwrap_or_else(|| "document".into())
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let name = name.trim().trim_start_matches('.').to_string();
    if name.is_empty() {
        "document".into()
    } else {
        name
    }
}

/// The MIME type to ask the system picker for, from a Windows style filter (`Text (*.txt)|*.txt|All|*.*`) and
/// its selected index; `*/*` when it names several kinds or something unknown.
pub fn mime_from_filter(filter: &str, index: i32) -> String {
    let parts: Vec<&str> = filter.split('|').collect();
    let patterns: Vec<&str> = parts.iter().skip(1).step_by(2).copied().collect();
    let pat = patterns
        .get((index.max(1) - 1) as usize)
        .or_else(|| patterns.first())
        .copied()
        .unwrap_or("*.*");
    let exts: Vec<String> = pat
        .split(';')
        .filter_map(|p| p.trim().strip_prefix("*."))
        .map(str::to_ascii_lowercase)
        .collect();
    let mimes: Vec<&str> = exts.iter().map(|e| ext_mime(e)).collect();
    match mimes.first() {
        Some(m) if *m != "*/*" && mimes.iter().all(|x| x == m) => (*m).to_string(),
        _ => "*/*".to_string(),
    }
}

fn ext_mime(ext: &str) -> &'static str {
    match ext {
        "txt" | "log" | "md" | "ini" | "cfg" => "text/plain",
        "csv" => "text/csv",
        "json" => "application/json",
        "xml" => "text/xml",
        "html" | "htm" => "text/html",
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "webp" => "image/webp",
        "zip" => "application/zip",
        "mp3" => "audio/mpeg",
        "mp4" => "video/mp4",
        "*" => "*/*",
        _ => "*/*",
    }
}

/// The path to give to a save dialog's caller: a file in the cache folder named `name` (made unique by `serial`).
pub fn temp_document_path(cache_dir: &str, serial: u32, name: &str) -> String {
    format!(
        "{}/picked/{}/{}",
        cache_dir.trim_end_matches('/'),
        serial,
        document_file_name(Some(name), "")
    )
}

// ---------------------------------------------------------------------------
// Back button
// ---------------------------------------------------------------------------

/// What the Back button does, in the order the platform expects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackAction {
    CloseOverlay,
    CloseTopForm,
    AppHandler,
    Finish,
}

/// Decides what Back does: close a dialog or popup first, then a form above the base form, then the app's own
/// handler (a navigation stack), else the app ends.
pub fn back_action(overlay_open: bool, forms_above_base: usize, app_handler: bool) -> BackAction {
    if overlay_open {
        BackAction::CloseOverlay
    } else if forms_above_base > 0 {
        BackAction::CloseTopForm
    } else if app_handler {
        BackAction::AppHandler
    } else {
        BackAction::Finish
    }
}
