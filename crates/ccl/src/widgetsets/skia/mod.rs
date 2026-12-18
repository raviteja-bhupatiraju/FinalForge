//! The Skia widgetset: CCL paints every control, Skia rasterizes it, and a thin
//! host layer (winit on the desktop, NativeActivity on Android) brings windows
//! and input.  The pixels are the same on every platform.
//!
//! * **No native controls.** Buttons, edits, lists... are painted by their own
//!   `paint` methods onto a [`SkiaCanvas`], like the text widgetset does with
//!   character cells.
//! * **Logical pixels.** The program sees 96 PPI pixels on the desktop and
//!   density-independent pixels (dp) on Android; the canvas scales them to the
//!   device.
//! * **Windows.** Where the host can (desktop) every top-level form is a window;
//!   where it cannot (a phone) the forms are layers in the one surface: the
//!   first fills the screen (inside the system bars), later ones (dialogs) are
//!   centered over it.  Rotation or a new window size reaches the form as a
//!   resize, so containers, anchors and `Align` lay it out again.
//! * **Touch.** A tap is a click; a drag on a scrollable control scrolls it; a
//!   long press is a right click.
//!
//! See `docs/src/ccl/guides/skia.markdown`.

use std::any::Any;
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use skia_safe as sk;

use crate::app::App;
use crate::component::ComponentId;
use crate::controls::{Dirty, NativeHandle, NativeKind};
use crate::graphics::{Canvas, TextMetrics};
use crate::messages::{Message, MouseWheelArgs};
use crate::stdctrls::{ComboBox, ComboBoxStyle};
use crate::types::*;
use crate::widgetset::{FileDialogParams, InputEvent, ScreenInfo, Widgetset};
use ui::Motion;

mod canvas;
mod dialogs;
mod folderpicker;
mod gestures;
pub mod headless;
mod host;
pub mod platform;
mod selection;
mod textinput;
pub mod touch;
mod ui;

#[cfg(target_os = "android")]
pub mod android;
#[cfg(target_os = "android")]
mod android_ime;
#[cfg(target_os = "android")]
mod android_jni;
#[cfg(target_os = "android")]
mod android_sys;
#[cfg(not(target_os = "android"))]
pub mod desktop;

pub use canvas::{SkFont, SkiaCanvas, SkiaMetrics, sk_color, sk_image};
pub use dialogs::set_snackbar_clearance;
pub use headless::{HeadlessHandle, HeadlessHost};
pub use host::{
    Host, HostEvent, HostScreen, ImeAction, Insets, TextField, TextKind, WinId, WindowSpec,
};
pub use platform::{SafeArea, safe_area};
pub use ui::{MenuTree, MessageBox, Overlay, PopupMenu};

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_platform;
#[cfg(test)]
mod tests_touch;
// The Material look's tests install the Material style.
#[cfg(all(test, feature = "material"))]
mod tests_look;

#[cfg(target_os = "android")]
pub use android_activity::AndroidApp;

/// Windows' missing C++ runtime symbols: Skia's static libraries are built with a newer MSVC
/// standard library than some installed toolsets have.  build.rs sets `ccl_shim_<name>` only for a helper the
/// toolset's `msvcprt.lib` lacks: a second definition fails the link with LNK1169 (multiply defined symbols).
#[cfg(all(windows, target_env = "msvc"))]
mod msvc_shims {
    /// `std::find_first_of` for one-byte elements: the index in `[first1, last1)` of the first element
    /// that is in `[first2, last2)`, or the length when none is.
    #[cfg(ccl_shim___std_find_first_of_trivial_pos_1)]
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn __std_find_first_of_trivial_pos_1(
        first1: *const u8,
        last1: *const u8,
        first2: *const u8,
        last2: *const u8,
    ) -> usize {
        unsafe {
            let n1 = last1.offset_from(first1) as usize;
            let n2 = last2.offset_from(first2) as usize;
            let set = std::slice::from_raw_parts(first2, n2);
            let hay = std::slice::from_raw_parts(first1, n1);
            hay.iter().position(|b| set.contains(b)).unwrap_or(n1)
        }
    }

    /// `std::search` for one-byte elements: where `[first2, first2 + count2)` first occurs in
    /// `[first1, last1)`, or `last1`.
    #[cfg(ccl_shim___std_search_1)]
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn __std_search_1(
        first1: *const u8,
        last1: *const u8,
        first2: *const u8,
        count2: usize,
    ) -> *const u8 {
        unsafe {
            let n1 = last1.offset_from(first1) as usize;
            if count2 == 0 {
                return first1;
            }
            if count2 > n1 {
                return last1;
            }
            let hay = std::slice::from_raw_parts(first1, n1);
            let needle = std::slice::from_raw_parts(first2, count2);
            match hay.windows(count2).position(|w| w == needle) {
                Some(i) => first1.add(i),
                None => last1,
            }
        }
    }
}

/// Settings of the widgetset.
#[derive(Clone, Debug)]
pub struct SkiaConfig {
    /// The size of "size 0" fonts in logical pixels (12 on the desktop, 16 dp on Android).
    pub default_font_px: f32,
    /// Overrides the host's device scale (`CCL_SKIA_SCALE`).
    pub scale: Option<f32>,
    /// Menu rows and message box buttons get touch-sized targets.
    pub touch_ui: bool,
    /// Multiplies the font sizes (the user's text scale).
    pub text_scale: f64,
}

impl Default for SkiaConfig {
    fn default() -> Self {
        SkiaConfig {
            default_font_px: 12.0,
            scale: None,
            touch_ui: false,
            text_scale: 1.0,
        }
    }
}

/// A menu bar caption: its text, the menu item and whether it is enabled.
type BarCaption = (String, ComponentId, bool);
/// A form's menu bar as last drawn: the form, its captions and where each one is.
type BarInfo = (ComponentId, Vec<BarCaption>, Vec<Rect>);

/// One host window and the forms drawn in it, bottom to top.
struct Win {
    host: WinId,
    forms: Vec<ComponentId>,
    surface: Option<sk::Surface>,
    /// Device pixels.
    size: (i32, i32),
    /// The size just asked of the host (device pixels) and when: the host's resize events that still carry the older size
    /// (a window made before its form's properties were set reports its first size late) are not the user's.
    asked: Option<((i32, i32), std::time::Instant)>,
    scale: f32,
    insets: Insets,
    /// The soft keyboard's height, device pixels.
    ime: i32,
    /// The system bars are drawn over the window and the base form fills it (a phone).
    edge: bool,
    dirty: bool,
    /// What changed since the last frame: a repaint of `dirty` with a region is clipped to it.
    damage: platform::Damage,
    /// Only the effects (ripples, stretch...) changed.
    fx_dirty: bool,
    /// The content without effects, while effects are drawn over it.
    base: Option<sk::Image>,
    fx_drawn: bool,
    /// The window is maximized (the system decides its size).
    maximized: bool,
    /// Where the form was when it last was not maximized, logical.
    normal: Rect,
    /// The captions of the menu bar being shown and which one is open (the form with a menu).
    bar: Vec<BarInfo>,
    /// The menu bar rows of the last frame: the form, the row, and where its client area starts.
    bar_rows: Vec<(ComponentId, Rect, Point)>,
}

/// A top-level form.
struct FormSlot {
    win: usize,
    visible: bool,
    /// Where the form is on the desktop, and how it is sized, logical.
    pos: Point,
    menu_h: i32,
    /// The size the form was last told (single-surface hosts).
    forced: Option<Size>,
}

/// A finger or the mouse.
#[derive(Default)]
struct Pointer {
    /// The layer that took the press, and the buttons held.
    pressed: Option<(ComponentId, MouseButton)>,
    last_click: Option<(Instant, Point)>,
    touch: Option<gestures::Touch>,
    last_pos: Point,
}

/// The Skia widgetset.
pub struct SkiaWidgetset {
    host: Box<dyn Host>,
    metrics: SkiaMetrics,
    cfg: SkiaConfig,
    next_handle: u64,
    pending: Vec<InputEvent>,
    wins: Vec<Win>,
    forms: HashMap<ComponentId, FormSlot>,
    names: Vec<(String, ComponentId)>,
    shift: ShiftState,
    pointer: Pointer,
    hint: Option<(String, ComponentId, crate::hintplace::HintAnchor)>,
    text_input: bool,
    app_title: String,
    clipboard: String,
    active_win: usize,
    open_menu: Option<(usize, usize)>,
    script: VecDeque<String>,
    scripted: bool,
    echo: bool,
    background: bool,
    quit_sent: bool,
    screen_cache: Option<HostScreen>,
    fx: gestures::Fx,
    ti: textinput::State,
    sel: Option<selection::SelUi>,
    /// Frame timing (`debug.ccl.frames`), the bar icon colors last sent to the host, the backdrop, snackbars.
    stats: FrameStats,
    bar_icons: Option<(bool, bool)>,
    backdrop: Option<u32>,
    snacks: VecDeque<dialogs::Snack>,
    full_repaint: bool,
}

/// Frame timings, printed every few seconds when `Host::debug_frames` is on.
#[derive(Default)]
struct FrameStats {
    since: Option<Instant>,
    frames: u32,
    paint: Duration,
    present: Duration,
    worst: Duration,
    pixels: u64,
}

impl SkiaWidgetset {
    /// A widgetset over `host`.
    pub fn with_host(host: Box<dyn Host>) -> Self {
        let screen = host.screen();
        let touch = !host.multi_window();
        crate::styles::tokens::set_touch(touch);
        crate::visuals::set_default_focus_cues(touch.then_some(false));
        let mut cfg = SkiaConfig::default();
        if touch {
            cfg.default_font_px = 16.0;
            cfg.touch_ui = true;
        }
        if let Some(s) = std::env::var("CCL_SKIA_SCALE")
            .ok()
            .and_then(|v| v.parse::<f32>().ok())
        {
            cfg.scale = Some(s);
        }
        SkiaWidgetset {
            metrics: SkiaMetrics::new(cfg.default_font_px),
            host,
            cfg,
            next_handle: 1,
            pending: Vec::new(),
            wins: Vec::new(),
            forms: HashMap::new(),
            names: Vec::new(),
            shift: ShiftState::empty(),
            pointer: Pointer::default(),
            hint: None,
            text_input: false,
            app_title: String::new(),
            clipboard: String::new(),
            active_win: 0,
            open_menu: None,
            script: VecDeque::new(),
            scripted: false,
            echo: false,
            background: false,
            quit_sent: false,
            screen_cache: Some(screen),
            stats: FrameStats::default(),
            bar_icons: None,
            backdrop: None,
            snacks: VecDeque::new(),
            full_repaint: std::env::var_os("CCL_SKIA_FULL_REPAINT").is_some(),
            fx: gestures::Fx::default(),
            ti: textinput::State::default(),
            sel: None,
        }
    }

    /// Shows a snackbar: a short message at the bottom with an optional action ("Undo"), gone after a few
    /// seconds.  `on_action` runs when the action is tapped.
    pub fn snackbar(
        &mut self,
        text: &str,
        action: Option<&str>,
        on_action: Option<Box<dyn FnOnce()>>,
    ) {
        self.snacks
            .push_back(dialogs::Snack::new(text, action, on_action));
        for w in 0..self.wins.len() {
            self.mark_dirty(w);
        }
    }

    /// A modal bottom sheet listing `items` (with a `title`); the index chosen, `None` when dismissed.
    pub fn bottom_sheet(&mut self, title: &str, items: &[&str]) -> Option<usize> {
        if self.wins.is_empty() || self.scripted {
            return None;
        }
        let mut sheet = dialogs::BottomSheet::new(title, items, platform::safe_area());
        let w = self.active_win.min(self.wins.len() - 1);
        self.run_overlay(w, &mut sheet);
        sheet.chosen()
    }

    /// The Material date picker: `(year, month, day)` chosen, `None` when canceled.  `min`/`max` bound the choice.
    pub fn date_picker(
        &mut self,
        initial: (i32, u32, u32),
        min: Option<(i32, u32, u32)>,
        max: Option<(i32, u32, u32)>,
    ) -> Option<(i32, u32, u32)> {
        if self.wins.is_empty() || self.scripted {
            return None;
        }
        let mut dp = dialogs::DatePicker::new(initial, min, max, platform::today());
        let w = self.active_win.min(self.wins.len() - 1);
        self.run_overlay(w, &mut dp);
        dp.chosen()
    }

    /// The Material time picker: `(hour 0-23, minute)` chosen, `None` when canceled.
    pub fn time_picker(&mut self, hour: u32, minute: u32, is24: bool) -> Option<(u32, u32)> {
        if self.wins.is_empty() || self.scripted {
            return None;
        }
        let mut tp = dialogs::TimePicker::new(hour, minute, is24);
        let w = self.active_win.min(self.wins.len() - 1);
        self.run_overlay(w, &mut tp);
        tp.chosen()
    }

    /// Opens a link in the system's viewer (a browser); whether the platform could.
    pub fn open_url(&mut self, url: &str) -> bool {
        self.host.open_url(url)
    }

    /// Offers `text` to the system's share sheet.
    pub fn share_text(&mut self, text: &str) -> bool {
        self.host.share_text(text)
    }

    /// Drops snackbars that timed out and asks for the frames of one that moves.
    fn snack_frame(&mut self) {
        let before = self.snacks.front().map(|s| s.rect());
        let moving = self.snacks.front().is_some_and(|s| s.animating());
        let had = !self.snacks.is_empty();
        let still = dialogs::snack_tick(&mut self.snacks);
        if moving || (had && !still) {
            let rect = self
                .snacks
                .front()
                .map(|s| s.rect())
                .or(before)
                .unwrap_or_default();
            if let Some(win) = self.wins.first_mut() {
                win.damage.add(rect.inflate(24, 24));
                win.dirty = true;
            }
        }
    }

    /// The desktop widgetset (a winit window per form).
    #[cfg(not(target_os = "android"))]
    pub fn new() -> Result<Self, String> {
        let ws = Self::with_host(Box::new(desktop::DesktopHost::new()?));
        if !ws.metrics.has_fonts() {
            return Err(
                "Skia: no fonts are installed (install a font package such as fonts-dejavu-core)"
                    .into(),
            );
        }
        Ok(ws)
    }

    /// The Android widgetset, for the `AndroidApp` the activity glue gave to `android_main`.
    #[cfg(target_os = "android")]
    pub fn new(app: AndroidApp) -> Result<Self, String> {
        Ok(Self::with_host(Box::new(android::AndroidHost::new(app))))
    }

    /// A widgetset with no screen: forms are painted to memory (`HeadlessHandle` reads the frames
    /// and feeds the input).  `width` x `height` device pixels at `scale`.
    pub fn headless(
        width: i32,
        height: i32,
        scale: f32,
        multi_window: bool,
    ) -> (Self, HeadlessHandle) {
        let (host, handle) = HeadlessHost::new(width, height, scale, multi_window);
        crate::folder_picker::use_memory_store();
        (Self::with_host(Box::new(host)), handle)
    }

    /// A headless widgetset driven by a script (like the text widgetset's): `tap X Y`, `click NAME`,
    /// `type TEXT`, `key KEY`, `shot FILE.png`, `wait MS`, `resize W H`, `quit`.
    pub fn scripted<I: IntoIterator<Item = S>, S: Into<String>>(
        width: i32,
        height: i32,
        scale: f32,
        commands: I,
    ) -> Self {
        let (mut ws, _) = Self::headless(width, height, scale, false);
        ws.script = commands.into_iter().map(Into::into).collect();
        ws.scripted = true;
        ws
    }

    pub fn config(&self) -> &SkiaConfig {
        &self.cfg
    }

    /// Changes the settings; font sizes follow.
    pub fn set_config(&mut self, cfg: SkiaConfig) {
        self.metrics.set_default_px(cfg.default_font_px);
        self.metrics.set_text_scale(cfg.text_scale as f32);
        self.cfg = cfg;
    }

    /// The host (a test reaches its own).
    pub fn host_mut(&mut self) -> &mut dyn Host {
        self.host.as_mut()
    }

    /// The last frame of the window of `form` as PNG bytes.
    pub fn png_of(&mut self, form: ComponentId) -> Option<Vec<u8>> {
        let w = self.forms.get(&form)?.win;
        let img = self.wins[w].surface.as_mut()?.image_snapshot();
        let data = img.encode(None, sk::EncodedImageFormat::PNG, 100)?;
        Some(data.as_bytes().to_vec())
    }

    fn scale_of(&self, host_scale: f32) -> f32 {
        self.cfg.scale.unwrap_or(host_scale).max(0.5)
    }

    fn win_index(&self, host: WinId) -> Option<usize> {
        self.wins.iter().position(|w| w.host == host)
    }

    fn logical_size(win: &Win) -> Size {
        Size::new(
            (win.size.0 as f32 / win.scale).floor() as i32,
            (win.size.1 as f32 / win.scale).floor() as i32,
        )
    }

    /// The area of the window that forms may use: inside the system bars, or (edge to edge) the whole height
    /// above the keyboard, with the bars' heights in [`safe_area`].
    fn avail(win: &Win) -> Rect {
        platform::form_area(
            Self::logical_size(win),
            win.insets,
            win.ime,
            win.scale,
            win.edge,
        )
    }

    fn is_top_form(app: &App, id: ComponentId) -> bool {
        app.control(id)
            .is_some_and(|c| c.as_form().is_some() && c.ctl().parent().is_none())
    }

    fn top_form_of(app: &App, id: ComponentId) -> Option<ComponentId> {
        let mut cur = id;
        for _ in 0..64 {
            let c = app.control(cur)?;
            match c.ctl().parent() {
                Some(p) => cur = p,
                None => return c.as_form().map(|_| cur),
            }
        }
        None
    }

    /// The window a new form goes in (making it where the host has one window per form).
    fn window_for_new_form(&mut self, app: &App, id: ComponentId) -> Option<usize> {
        if !self.host.multi_window() {
            if self.wins.is_empty() {
                self.make_window(app, id)?;
            }
            return Some(0);
        }
        self.make_window(app, id)
    }

    fn make_window(&mut self, app: &App, id: ComponentId) -> Option<usize> {
        let screen = self.host.screen();
        let scale = self.scale_of(screen.scale);
        let (title, b, resizable, decorated, on_top, placed) = match app.control(id) {
            Some(c) => {
                let form = c.as_form();
                let bs = form.map(|f| f.form().border_style());
                (
                    c.ctl().text().to_string(),
                    c.ctl().bounds(),
                    bs.is_none_or(|s| {
                        matches!(s, FormBorderStyle::Sizeable | FormBorderStyle::SizeToolWin)
                    }),
                    bs != Some(FormBorderStyle::None),
                    form.is_some_and(|f| f.form().form_style() == FormStyle::StayOnTop),
                    form.is_some_and(|f| {
                        !matches!(
                            f.form().position(),
                            Position::Default | Position::DefaultPosOnly
                        )
                    }),
                )
            }
            None => (
                String::new(),
                Rect::bounds(0, 0, 320, 240),
                true,
                true,
                false,
                false,
            ),
        };
        let menu_h = if app.form(id).and_then(|f| f.form().shown_menu()).is_some() {
            ui::MENU_BAR_HEIGHT
        } else {
            0
        };
        let multi = self.host.multi_window();
        let (w, h) = if multi {
            (b.width().max(1), (b.height() + menu_h).max(1))
        } else {
            (
                (screen.width as f32 / scale) as i32,
                (screen.height as f32 / scale) as i32,
            )
        };
        let spec = WindowSpec {
            title,
            width: (w as f32 * scale).round() as i32,
            height: (h as f32 * scale).round() as i32,
            position: (multi && placed).then(|| {
                (
                    (b.left as f32 * scale).round() as i32,
                    (b.top as f32 * scale).round() as i32,
                )
            }),
            resizable,
            decorated,
            always_on_top: on_top,
            visible: false,
        };
        let host = self.host.create_window(&spec)?;
        let (pw, ph) = self.host.window_size(host);
        let hs = self.host.window_scale(host);
        self.wins.push(Win {
            host,
            forms: Vec::new(),
            surface: None,
            size: (pw, ph),
            asked: None,
            scale: self.scale_of(hs),
            insets: self.host.insets(host),
            ime: self.host.ime_height(host),
            edge: self.host.edge_to_edge(),
            dirty: true,
            damage: platform::Damage::Everything,
            fx_dirty: false,
            base: None,
            fx_drawn: false,
            maximized: false,
            normal: b,
            bar: Vec::new(),
            bar_rows: Vec::new(),
        });
        self.publish_safe_area();
        Some(self.wins.len() - 1)
    }

    /// Where `form`'s client area is in its window, logical pixels.
    fn client_rect(&self, app: &App, form: ComponentId) -> Option<Rect> {
        let slot = self.forms.get(&form)?;
        let win = &self.wins[slot.win];
        let c = app.control(form)?;
        let b = c.ctl().bounds();
        if self.host.multi_window() {
            return Some(Rect::bounds(0, slot.menu_h, b.width(), b.height()));
        }
        let avail = Self::avail(win);
        if win.forms.first() == Some(&form) {
            Some(Rect::new(
                avail.left,
                avail.top + slot.menu_h,
                avail.right,
                avail.bottom,
            ))
        } else {
            let (w, h) = (
                b.width().min(avail.width()),
                b.height().min(avail.height() - slot.menu_h),
            );
            let x = avail.left + (avail.width() - w) / 2;
            let y = avail.top + ((avail.height() - h - slot.menu_h) / 2).max(0) + slot.menu_h;
            Some(Rect::bounds(x, y, w, h))
        }
    }

    /// Tells the base form of a single-surface host to fill the area it has.
    fn fit_base_form(&mut self, app: &App, w: usize) {
        if self.host.multi_window() {
            return;
        }
        let Some(&base) = self.wins[w].forms.first() else {
            return;
        };
        let Some(r) = self.client_rect(app, base) else {
            return;
        };
        let want = r.size();
        let Some(slot) = self.forms.get_mut(&base) else {
            return;
        };
        let cur = app
            .control(base)
            .map(|c| Size::new(c.ctl().width(), c.ctl().height()));
        if cur != Some(want) && slot.forced != Some(want) {
            slot.forced = Some(want);
            self.pending
                .retain(|e| !matches!(e, InputEvent::WindowMoved { form, .. } if *form == base));
            self.pending.push(InputEvent::WindowMoved {
                form: base,
                bounds: Rect::bounds(0, 0, want.cx, want.cy),
            });
        } else if cur == Some(want) {
            slot.forced = None;
        }
    }

    /// Where control `id` of form `top` draws in the window (logical pixels), with the margin its shadows,
    /// focus rings and ripples may reach into.
    fn damage_rect(&self, app: &App, top: ComponentId, id: ComponentId) -> Option<Rect> {
        let c = app.control(id)?;
        if !c.ctl().visible() {
            return None;
        }
        let origin = self.client_rect(app, top)?.top_left();
        let p = app.client_to_form(id, Point::new(0, 0));
        let r = Rect::bounds(
            origin.x + p.x,
            origin.y + p.y,
            c.ctl().width(),
            c.ctl().height(),
        );
        Some(r.inflate(platform::DAMAGE_MARGIN, platform::DAMAGE_MARGIN))
    }

    /// The whole window needs painting.
    fn mark_dirty(&mut self, w: usize) {
        if let Some(win) = self.wins.get_mut(w) {
            win.dirty = true;
            win.damage.everything();
        }
    }

    // ----- painting -----

    fn ensure_surface(&mut self, w: usize) {
        let ct = self.host.color_type();
        let win = &mut self.wins[w];
        let (pw, ph) = (win.size.0.max(1), win.size.1.max(1));
        let ok = win
            .surface
            .as_ref()
            .is_some_and(|s| (s.width(), s.height()) == (pw, ph));
        if !ok {
            let info = sk::ImageInfo::new((pw, ph), ct, sk::AlphaType::Premul, None);
            win.surface = sk::surfaces::raster(&info, None, None);
            win.damage.everything();
        }
    }

    fn present(&mut self, w: usize) {
        self.present_region(w, None);
    }

    /// Shows the window's surface; only `region` (device pixels) when the host can copy less.
    fn present_region(&mut self, w: usize, region: Option<(i32, i32, i32, i32)>) {
        if self.background {
            return;
        }
        let t = Instant::now();
        let host_id = self.wins[w].host;
        let Some(surface) = self.wins[w].surface.as_mut() else {
            return;
        };
        let mut copied = 0u64;
        if let Some(pm) = surface.peek_pixels()
            && let Some(bytes) = pm.bytes()
        {
            let (width, height, rb) = (pm.width(), pm.height(), pm.row_bytes());
            match region {
                Some(r) if r.2 > r.0 && r.3 > r.1 => {
                    copied = (r.2 - r.0) as u64 * (r.3 - r.1) as u64;
                    self.host
                        .present_region(host_id, bytes, width, height, rb, r);
                }
                Some(_) => {}
                None => {
                    copied = width as u64 * height as u64;
                    self.host.present(host_id, bytes, width, height, rb);
                }
            }
        }
        self.stats.present += t.elapsed();
        self.stats.pixels += copied;
    }

    /// Counts a frame whose painting took `paint`; prints the timings every two seconds when asked to.
    fn frame_done(&mut self, paint: Duration) {
        let now = Instant::now();
        let st = &mut self.stats;
        st.frames += 1;
        st.paint += paint;
        st.worst = st.worst.max(paint);
        let since = *st.since.get_or_insert(now);
        if now.duration_since(since) >= Duration::from_secs(2) {
            if self.host.debug_frames() {
                let n = st.frames.max(1);
                let line = format!(
                    "frames {} in {:.1}s: paint avg {:.1} ms worst {:.1} ms, present avg {:.1} ms, copied avg {} kpx",
                    st.frames,
                    now.duration_since(since).as_secs_f32(),
                    st.paint.as_secs_f32() * 1000.0 / n as f32,
                    st.worst.as_secs_f32() * 1000.0,
                    st.present.as_secs_f32() * 1000.0 / n as f32,
                    st.pixels / n as u64 / 1000
                );
                eprintln!("ccl: {line}");
            }
            *st = FrameStats {
                since: Some(now),
                ..FrameStats::default()
            };
        }
    }

    fn render_window(&mut self, app: &App, w: usize) {
        let started = Instant::now();
        self.ensure_surface(w);
        let scale = self.wins[w].scale;
        // Only what changed is painted and shown (a clip of the surface) when we know what that is.
        // (Effects drawn over the last frame - ripples, the stretch - are on the surface too: all of it is painted again.)
        let region = if self.full_repaint || self.wins[w].fx_drawn {
            None
        } else {
            self.wins[w].damage.device_rect(scale, self.wins[w].size)
        };
        self.wins[w].damage = platform::Damage::Nothing;
        if region == Some((0, 0, 0, 0)) {
            self.wins[w].dirty = false;
            return;
        }
        let edge = self.wins[w].edge;
        let extent = Self::logical_size(&self.wins[w]);
        let layers: Vec<(ComponentId, Rect)> = self.wins[w]
            .forms
            .iter()
            .filter_map(|f| self.client_rect(app, *f).map(|r| (*f, r)))
            .collect();
        let hint = self.hint.clone();
        let multi = self.host.multi_window();
        let open = self.open_menu.filter(|(ow, _)| *ow == w).map(|(_, i)| i);
        let mut bar_info: Vec<BarInfo> = Vec::new();
        let mut bar_rows = Vec::new();
        let Some(surface) = self.wins[w].surface.as_mut() else {
            return;
        };
        {
            let canvas = surface.canvas();
            let outer = canvas.save();
            if let Some((l, t, r, b)) = region {
                canvas.clip_rect(
                    sk::Rect::new(l as f32, t as f32, r as f32, b as f32),
                    sk::ClipOp::Intersect,
                    false,
                );
            }
            // Behind the base form (beside it in landscape, under a closing dialog): the form's own color on a
            // phone, the desktop work space color elsewhere.
            canvas.clear(sk_color(if edge {
                Color::FORM
            } else {
                Color::System(SystemColor::AppWorkSpace)
            }));
            let mut c = SkiaCanvas::new(canvas, &self.metrics, extent, scale);
            for (n, (form, rect)) in layers.iter().enumerate() {
                if !multi && n > 0 {
                    ui::shade(&mut c, Rect::new(0, 0, extent.cx, extent.cy), 90);
                    for i in 1..=8 {
                        let r = rect.inflate(i, i);
                        c.frame_rect(r, Color::Rgb(0x30, 0x30, 0x30));
                    }
                }
                crate::bitmap::paint_to(app, *form, &mut c, rect.top_left());
                // The menu bar above the client area.
                if let Some(menu) = app.form(*form).and_then(|f| f.form().shown_menu()) {
                    let entries = app.menu_entries(menu);
                    let caps: Vec<BarCaption> = entries
                        .iter()
                        .filter(|e| e.depth == 0)
                        .map(|e| (ui::plain(&e.caption), e.id, e.enabled))
                        .collect();
                    let area = Rect::new(
                        rect.left,
                        rect.top - ui::MENU_BAR_HEIGHT,
                        rect.right,
                        rect.top,
                    );
                    let rects = ui::paint_menu_bar(
                        &mut c,
                        area,
                        &caps
                            .iter()
                            .map(|(s, _, e)| (s.clone(), *e))
                            .collect::<Vec<_>>(),
                        open,
                    );
                    bar_info.push((*form, caps, rects));
                    bar_rows.push((
                        *form,
                        crate::widgetset::menu_bar_row(*rect, ui::MENU_BAR_HEIGHT),
                        rect.top_left(),
                    ));
                }
            }
            if let Some((text, form, anchor)) = hint
                && let Some((_, rect)) = layers.iter().find(|(f, _)| *f == form)
            {
                ui::paint_hint(&mut c, extent, &anchor.offset(rect.left, rect.top), &text);
            }
            dialogs::paint_snacks(
                &mut self.snacks,
                &mut c,
                extent,
                platform::safe_area(),
                Instant::now(),
            );
            drop(c);
            surface.canvas().restore_to_count(outer);
        }
        self.wins[w].bar = bar_info;
        self.wins[w].bar_rows = bar_rows;
        self.wins[w].dirty = false;
        self.wins[w].fx_dirty = false;
        self.update_bar_icons(w);
        let painted = started.elapsed();
        if !self.draw_fx(app, w, true) {
            self.present_region(w, region);
        }
        self.frame_done(painted);
    }

    // ----- input -----

    fn to_logical(&self, w: usize, x: f32, y: f32) -> Point {
        let s = self.wins[w].scale;
        Point::new((x / s).floor() as i32, (y / s).floor() as i32)
    }

    /// The layer under `p` (topmost first) and `p` in its client space.
    fn layer_at(&self, app: &App, w: usize, p: Point) -> Option<(ComponentId, Point)> {
        for form in self.wins[w].forms.iter().rev() {
            let Some(r) = self.client_rect(app, *form) else {
                continue;
            };
            if r.contains(p) {
                return Some((*form, Point::new(p.x - r.left, p.y - r.top)));
            }
        }
        None
    }

    fn client_pos(&self, app: &App, w: usize, form: ComponentId, p: Point) -> Point {
        let r = self.client_rect(app, form).unwrap_or_default();
        let _ = w;
        Point::new(p.x - r.left, p.y - r.top)
    }

    const SCROLLABLE: &'static [&'static str] = &[
        "ScrollBox",
        "ListBox",
        "CheckListBox",
        "Memo",
        "StringGrid",
        "DrawGrid",
        "TreeView",
        "ListView",
        "DBGrid",
        "CodeEdit",
        "RichEdit",
        "MarkdownView",
        "RichView",
        "LogView",
        "ValueListEditor",
        "FlowPanel",
        "ScrollingWinControl",
        "PageScroller",
    ];

    /// The control under `p` (client space of `form`) that scrolls, with its local point.
    fn scroll_target(app: &App, form: ComponentId, p: Point) -> Option<ComponentId> {
        let (mut id, _) = app.control_at_pos(form, p)?;
        for _ in 0..32 {
            let c = app.control(id)?;
            if Self::SCROLLABLE.contains(&c.class_name()) {
                return Some(id);
            }
            id = c.ctl().parent()?;
        }
        None
    }

    fn wheel(&mut self, app: &App, form: ComponentId, p: Point, delta: i32) {
        if let Some((target, local)) = app.control_at_pos(form, p) {
            self.pending.push(InputEvent::Message(
                target,
                Message::MouseWheel(MouseWheelArgs {
                    shift: self.shift,
                    delta,
                    pos: local,
                    handled: false,
                }),
            ));
        }
    }

    fn mouse_event(
        &mut self,
        app: &App,
        w: usize,
        form: ComponentId,
        button: MouseButton,
        down: bool,
        client: Point,
    ) {
        let shift = self.shift;
        if down {
            let now = Instant::now();
            let (win, slop) = if self.cfg.touch_ui {
                (
                    Duration::from_millis(touch::DOUBLE_TAP_TIMEOUT_MS),
                    touch::DOUBLE_TAP_SLOP as i32,
                )
            } else {
                (Duration::from_millis(450), 4)
            };
            let double = button == MouseButton::Left
                && self.pointer.last_click.is_some_and(|(t, p)| {
                    now.duration_since(t) < win
                        && (p.x - client.x).abs() <= slop
                        && (p.y - client.y).abs() <= slop
                });
            self.pointer.last_click = if double { None } else { Some((now, client)) };
            self.pending.push(InputEvent::MouseDown {
                form,
                button,
                shift,
                pos: client,
            });
            if double {
                self.pending
                    .push(InputEvent::DblClick { form, pos: client });
                if self.cfg.touch_ui {
                    self.show_selection(app, w, form, client);
                }
            }
            self.pointer.pressed = Some((form, button));
        } else {
            self.pending.push(InputEvent::MouseUp {
                form,
                button,
                shift,
                pos: client,
            });
            self.pointer.pressed = None;
        }
        let _ = (app, w);
    }

    fn on_menu_bar(&mut self, app: &App, w: usize, p: Point) -> bool {
        // The entries' rectangles of the last frame.
        let hit = self.wins[w].bar.iter().find_map(|(form, caps, rects)| {
            rects
                .iter()
                .position(|r| r.contains(p))
                .map(|i| (*form, caps.clone(), i, rects[i]))
        });
        let Some((form, caps, i, rect)) = hit else {
            return false;
        };
        let _ = form;
        let (_, id, enabled) = &caps[i];
        if !*enabled {
            return true;
        }
        self.open_menu = Some((w, i));
        self.mark_dirty(w);
        self.render_window(app, w);
        let entries = app.menu_entries(Self::menu_of(app, form).unwrap_or(*id));
        let tree = MenuTree::from_entries(&entries);
        let roots = tree
            .roots
            .get(i)
            .map(|r| tree.items[*r].children.clone())
            .unwrap_or_default();
        let mut popup = PopupMenu::new(
            tree,
            roots,
            Point::new(rect.left, rect.bottom),
            self.cfg.touch_ui,
        );
        self.run_overlay(w, &mut popup);
        self.open_menu = None;
        self.mark_dirty(w);
        if let Some(id) = popup.chosen() {
            self.pending.push(InputEvent::MenuClick(id));
        }
        true
    }

    fn menu_of(app: &App, form: ComponentId) -> Option<ComponentId> {
        app.form(form).and_then(|f| f.form().shown_menu())
    }

    fn translate(&mut self, app: &App, ev: HostEvent) {
        match ev {
            HostEvent::EventTime { ms } => self.fx.event_time = Some(ms),
            HostEvent::ImeState { text, sel, .. } => self.ime_state(text, sel),
            HostEvent::ImeAction(a) => self.ime_action(a),
            HostEvent::ImeKey { .. } => {}
            HostEvent::Quit => {
                if !self.quit_sent {
                    self.quit_sent = true;
                    self.pending.push(InputEvent::Quit);
                }
            }
            HostEvent::Visibility { visible } => {
                self.background = !visible;
                self.pending.push(InputEvent::AppActivate(visible));
                if visible {
                    // Back on screen: the window may be a new one (its surface was lost), and what the system
                    // settings say may have changed meanwhile.
                    self.sync_system(true);
                    for w in 0..self.wins.len() {
                        self.mark_dirty(w);
                        self.present_soon(w);
                    }
                }
            }
            HostEvent::Setting(name) => {
                self.sync_system(false);
                self.pending.push(InputEvent::SettingChange(name));
                for w in 0..self.wins.len() {
                    self.mark_dirty(w);
                }
            }
            HostEvent::Back => {
                let w = self.active_win.min(self.wins.len().saturating_sub(1));
                let forms = self
                    .wins
                    .get(w)
                    .map(|win| win.forms.clone())
                    .unwrap_or_default();
                match platform::back_action(
                    false,
                    forms.len().saturating_sub(1),
                    app.on_command.is_assigned(),
                ) {
                    platform::BackAction::CloseTopForm => {
                        if let Some(f) = forms.last() {
                            self.pending.push(InputEvent::CloseRequest(*f));
                        }
                    }
                    platform::BackAction::AppHandler => {
                        self.pending.push(InputEvent::Command("back".into()))
                    }
                    _ => match forms.first() {
                        Some(f) => self.pending.push(InputEvent::CloseRequest(*f)),
                        None => self.pending.push(InputEvent::Quit),
                    },
                }
            }
            HostEvent::CloseRequested { win } => {
                if let Some(w) = self.win_index(win) {
                    if let Some(f) = self.wins[w].forms.last() {
                        self.pending.push(InputEvent::CloseRequest(*f));
                    } else {
                        self.pending.push(InputEvent::Quit);
                    }
                }
            }
            HostEvent::Resized { win, width, height } => {
                let Some(w) = self.win_index(win) else { return };
                if let Some((want, at)) = self.wins[w].asked {
                    if (width - want.0).abs() <= 1 && (height - want.1).abs() <= 1 {
                        self.wins[w].asked = None;
                    } else if at.elapsed() < std::time::Duration::from_millis(500) {
                        // Still the size from before the request: the host has not caught up yet.
                        return;
                    } else {
                        self.wins[w].asked = None;
                    }
                }
                self.wins[w].size = (width, height);
                self.wins[w].scale = self.scale_of(self.host.window_scale(win));
                self.wins[w].insets = self.host.insets(win);
                self.wins[w].ime = self.host.ime_height(win);
                self.wins[w].edge = self.host.edge_to_edge();
                self.publish_safe_area();
                self.mark_dirty(w);
                if self.host.multi_window() {
                    let scale = self.wins[w].scale;
                    let max = self.host.is_maximized(win);
                    for f in self.wins[w].forms.clone() {
                        if let Some(slot) = self.forms.get(&f) {
                            let (lw, lh) = (
                                (width as f32 / scale).round() as i32,
                                (height as f32 / scale).round() as i32 - slot.menu_h,
                            );
                            let b = Rect::bounds(slot.pos.x, slot.pos.y, lw.max(1), lh.max(1));
                            if max != self.wins[w].maximized {
                                let restored = self.wins[w].normal;
                                self.pending.push(InputEvent::WindowStateChanged {
                                    form: f,
                                    state: if max {
                                        WindowState::Maximized
                                    } else {
                                        WindowState::Normal
                                    },
                                    restored,
                                });
                            }
                            if !max {
                                self.wins[w].normal = b;
                            }
                            let same = app.control(f).is_some_and(|c| c.ctl().bounds() == b);
                            if !same {
                                self.pending.retain(|e| !matches!(e, InputEvent::WindowMoved { form, .. } if *form == f));
                                self.pending
                                    .push(InputEvent::WindowMoved { form: f, bounds: b });
                            }
                        }
                    }
                    self.wins[w].maximized = max;
                } else {
                    for f in self.wins[w].forms.clone() {
                        if let Some(slot) = self.forms.get_mut(&f) {
                            slot.forced = None;
                        }
                    }
                    self.fit_base_form(app, w);
                }
            }
            HostEvent::Insets { win, insets } => {
                let Some(w) = self.win_index(win) else { return };
                self.wins[w].insets = insets;
                self.wins[w].ime = self.host.ime_height(win);
                self.wins[w].edge = self.host.edge_to_edge();
                self.publish_safe_area();
                self.mark_dirty(w);
                self.fit_base_form(app, w);
            }
            HostEvent::ScaleChanged { win, scale } => {
                let Some(w) = self.win_index(win) else { return };
                self.wins[w].scale = self.scale_of(scale);
                self.mark_dirty(w);
                self.fit_base_form(app, w);
            }
            HostEvent::Moved { win, x, y } => {
                let Some(w) = self.win_index(win) else { return };
                let s = self.wins[w].scale;
                for f in self.wins[w].forms.clone() {
                    if let Some(slot) = self.forms.get_mut(&f) {
                        slot.pos = Point::new(
                            (x as f32 / s).round() as i32,
                            (y as f32 / s).round() as i32,
                        );
                    }
                }
            }
            HostEvent::Redraw { win } => {
                if let Some(w) = self.win_index(win) {
                    self.present(w);
                }
            }
            HostEvent::Focus { win, focused } => {
                if let Some(w) = self.win_index(win)
                    && focused
                {
                    self.active_win = w;
                    if let Some(f) = self.wins[w].forms.last() {
                        self.pending.push(InputEvent::Activated(*f));
                    }
                }
                self.pending.push(InputEvent::AppActivate(focused));
            }
            HostEvent::PointerMove { win, x, y, touch } => {
                let Some(w) = self.win_index(win) else { return };
                let p = self.to_logical(w, x, y);
                self.pointer.last_pos = p;
                if touch {
                    self.touch_move(app, w, p, (x, y));
                } else if let Some((form, _)) = self.pointer.pressed {
                    let cp = self.client_pos(app, w, form, p);
                    self.pending.push(InputEvent::MouseMove {
                        form,
                        shift: self.shift,
                        pos: cp,
                    });
                } else if let Some((form, cp)) = self.layer_at(app, w, p) {
                    self.pending.push(InputEvent::MouseMove {
                        form,
                        shift: self.shift,
                        pos: cp,
                    });
                }
            }
            HostEvent::PointerLeave { win } => {
                if let Some(w) = self.win_index(win)
                    && let Some(f) = self.wins[w].forms.last()
                {
                    self.pending.push(InputEvent::MouseMove {
                        form: *f,
                        shift: self.shift,
                        pos: Point::new(-100000, -100000),
                    });
                }
            }
            HostEvent::PointerDown {
                win,
                x,
                y,
                button,
                touch,
            } => {
                let Some(w) = self.win_index(win) else { return };
                self.active_win = w;
                let p = self.to_logical(w, x, y);
                self.pointer.last_pos = p;
                if self.snacks.front_mut().is_some_and(|s| s.tap(p)) {
                    self.mark_dirty(w);
                    return;
                }
                if button == MouseButton::Right && self.menu_bar_context(w, p) {
                    return;
                }
                if self.on_menu_bar_hit(app, w, p) {
                    return;
                }
                if touch {
                    self.touch_down(app, w, p, (x, y));
                    return;
                }
                if let Some((form, cp)) = self.layer_at(app, w, p) {
                    self.pending.push(InputEvent::MouseMove {
                        form,
                        shift: self.shift,
                        pos: cp,
                    });
                    self.mouse_event(app, w, form, button, true, cp);
                }
            }
            HostEvent::PointerUp {
                win,
                x,
                y,
                button,
                touch,
            } => {
                let Some(w) = self.win_index(win) else { return };
                let p = self.to_logical(w, x, y);
                if touch {
                    self.touch_up(app, w, p, (x, y));
                    return;
                }
                if let Some((form, _)) = self.pointer.pressed {
                    let cp = self.client_pos(app, w, form, p);
                    self.mouse_event(app, w, form, button, false, cp);
                }
            }
            HostEvent::Wheel {
                win,
                x,
                y,
                dx: _,
                dy,
            } => {
                let Some(w) = self.win_index(win) else { return };
                let p = self.to_logical(w, x, y);
                if let Some((form, cp)) = self.layer_at(app, w, p) {
                    self.wheel(app, form, cp, (dy * 120.0).round() as i32);
                }
            }
            HostEvent::Key {
                key,
                down,
                shift,
                text,
            } => {
                self.shift = shift;
                if !down {
                    self.pending.push(InputEvent::KeyUp { key, shift });
                    return;
                }
                let ctrl = shift.contains(ShiftKey::Ctrl);
                let alt = shift.contains(ShiftKey::Alt);
                // AltGr arrives as Ctrl+Alt: what it types is text, not a shortcut (XPLAT-20).
                let altgr = ctrl && alt;
                let typed: Vec<char> = match text {
                    Some(t) if altgr || (!ctrl && !alt) => {
                        t.chars().filter(|c| !c.is_control()).collect()
                    }
                    _ => Vec::new(),
                };
                let mut down_shift = shift;
                if altgr && !typed.is_empty() {
                    down_shift.exclude(ShiftKey::Ctrl);
                    down_shift.exclude(ShiftKey::Alt);
                }
                let named = key != VirtualKey(0);
                if named {
                    self.pending.push(InputEvent::KeyDown {
                        key,
                        shift: down_shift,
                    });
                }
                for ch in typed {
                    self.pending.push(InputEvent::KeyPress(ch));
                }
            }
            HostEvent::Text(t) => {
                for ch in t.chars().filter(|c| !c.is_control()) {
                    self.pending.push(InputEvent::KeyPress(ch));
                }
            }
        }
    }

    /// Tells the app (and the Material bars) where the system bars are.
    fn publish_safe_area(&mut self) {
        let Some(win) = self.wins.first() else { return };
        let s = if win.edge {
            SafeArea::from_pixels(win.insets, win.ime, win.scale)
        } else {
            SafeArea::default()
        };
        if platform::set_safe_area(s) {
            self.pending
                .push(InputEvent::SettingChange("Insets".into()));
        }
    }

    /// Reads the system's text size (and tells the fonts); `force`: even when it did not change.
    fn sync_system(&mut self, force: bool) {
        let scale = self.host.text_scale().unwrap_or(1.0) as f32;
        if force || (self.metrics.text_scale() - scale.clamp(0.5, 3.0)).abs() > 0.001 {
            self.metrics.set_text_scale(scale);
        }
        for w in 0..self.wins.len() {
            let h = self.wins[w].host;
            self.wins[w].edge = self.host.edge_to_edge();
            self.wins[w].insets = self.host.insets(h);
            self.wins[w].ime = self.host.ime_height(h);
        }
        self.publish_safe_area();
    }

    /// The window's pixels are shown again as they are (a new surface of the system after the app came back).
    fn present_soon(&mut self, w: usize) {
        self.wins[w].damage.everything();
    }

    /// Chooses the colors of the status and navigation bar icons by what is painted behind them.
    fn update_bar_icons(&mut self, w: usize) {
        if !self.wins[w].edge || w != 0 {
            return;
        }
        let Some(surface) = self.wins[w].surface.as_mut() else {
            return;
        };
        let Some(pm) = surface.peek_pixels() else {
            return;
        };
        let Some(bytes) = pm.bytes() else { return };
        let (width, height, rb) = (pm.width(), pm.height(), pm.row_bytes());
        let ct = self.host.color_type();
        let sample = |y: i32| -> (u8, u8, u8) {
            let x = (width / 2).max(0) as usize;
            let i = y.clamp(0, height - 1) as usize * rb + x * 4;
            match bytes.get(i..i + 4) {
                Some(p) if ct == sk::ColorType::RGBA8888 => (p[0], p[1], p[2]),
                Some(p) => (p[2], p[1], p[0]),
                None => (255, 255, 255),
            }
        };
        let (t, b) = (sample(2), sample(height - 3));
        let icons = (
            platform::wants_dark_icons(t.0, t.1, t.2),
            platform::wants_dark_icons(b.0, b.1, b.2),
        );
        if self.bar_icons != Some(icons) {
            self.bar_icons = Some(icons);
            self.host.set_system_bar_icons(icons.0, icons.1);
        }
        // The window shows this color until the first frame, and at a resize.
        let bg = sample(height / 2);
        let argb = 0xFF00_0000 | (bg.0 as u32) << 16 | (bg.1 as u32) << 8 | bg.2 as u32;
        if self.backdrop != Some(argb) {
            self.backdrop = Some(argb);
            self.host.set_backdrop(argb);
        }
    }

    /// A right click on a form's menu bar row (a title or the empty part): the form's
    /// `OnMenuBarContext`.  `false` when `p` is not on a bar.
    fn menu_bar_context(&mut self, w: usize, p: Point) -> bool {
        let hit = self.wins[w]
            .bar_rows
            .iter()
            .find(|(_, row, _)| row.contains(p))
            .map(|(form, _, client)| (*form, Point::new(p.x - client.x, p.y - client.y)));
        hit.is_some_and(|(form, pos)| {
            self.pending.push(InputEvent::MenuBarContext { form, pos });
            true
        })
    }

    fn on_menu_bar_hit(&mut self, app: &App, w: usize, p: Point) -> bool {
        if self.wins[w]
            .bar
            .iter()
            .any(|(_, _, rects)| rects.iter().any(|r| r.contains(p)))
        {
            return self.on_menu_bar(app, w, p);
        }
        false
    }

    // ----- overlays -----

    /// Shows `overlay` over window `w` and runs a small event loop until it is finished.
    /// `false` when the application is ending.
    fn run_overlay(&mut self, w: usize, overlay: &mut dyn Overlay) -> bool {
        if self.wins.get(w).is_none() {
            return true;
        }
        self.ensure_surface(w);
        self.settle_fx(w);
        let base = self.wins[w].surface.as_mut().map(|s| s.image_snapshot());
        let mut idle_rounds = 0;
        loop {
            self.paint_overlay(w, base.as_ref(), overlay);
            if overlay.finished() {
                break;
            }
            if self.host.unattended() {
                idle_rounds += 1;
                if idle_rounds > 2 {
                    break;
                }
            }
            let mut evs = Vec::new();
            self.host.pump(
                Some(Duration::from_millis(if overlay.animating() {
                    8
                } else {
                    40
                })),
                &mut evs,
            );
            for ev in evs {
                match ev {
                    HostEvent::Quit => {
                        self.pending.push(InputEvent::Quit);
                        return false;
                    }
                    HostEvent::CloseRequested { .. } => {
                        self.pending.push(InputEvent::Quit);
                        return false;
                    }
                    HostEvent::PointerDown { win, x, y, .. } if self.win_index(win) == Some(w) => {
                        overlay.pointer_down(self.to_logical(w, x, y))
                    }
                    HostEvent::PointerUp { win, x, y, .. } if self.win_index(win) == Some(w) => {
                        overlay.pointer_up(self.to_logical(w, x, y))
                    }
                    HostEvent::PointerMove { win, x, y, .. } if self.win_index(win) == Some(w) => {
                        overlay.pointer_move(self.to_logical(w, x, y))
                    }
                    HostEvent::Key {
                        key,
                        down: true,
                        shift,
                        text,
                    } => {
                        let ctrl = shift.contains(ShiftKey::Ctrl);
                        if ctrl && key == VirtualKey::from_char('V') {
                            if let Some(t) = self.clipboard_text() {
                                overlay.text(&t);
                            }
                        } else {
                            overlay.key_with(key, shift);
                        }
                        if let Some(t) = text.filter(|_| !ctrl && !shift.contains(ShiftKey::Alt)) {
                            overlay
                                .text(&t.chars().filter(|c| !c.is_control()).collect::<String>());
                        }
                    }
                    HostEvent::Text(t) => overlay.text(&t),
                    HostEvent::Back => overlay.key(VirtualKey::ESCAPE),
                    HostEvent::Insets { win, insets } => {
                        if let Some(i) = self.win_index(win) {
                            self.wins[i].insets = insets;
                            self.wins[i].ime = self.host.ime_height(win);
                            self.publish_safe_area();
                        }
                    }
                    HostEvent::Resized { win, width, height } => {
                        if let Some(i) = self.win_index(win) {
                            self.wins[i].size = (width, height);
                            self.ensure_surface(i);
                        }
                    }
                    HostEvent::Redraw { win } => {
                        if let Some(i) = self.win_index(win) {
                            self.present(i);
                        }
                    }
                    _ => {}
                }
            }
        }
        // It leaves with a short fade.
        if !self.host.unattended()
            && let Some(ms) = overlay.motion().map(Motion::exit_ms)
        {
            if let Some(m) = overlay.motion_mut() {
                m.begin_exit();
            }
            let end = Instant::now() + Duration::from_millis(ms);
            while Instant::now() < end {
                self.paint_overlay(w, base.as_ref(), overlay);
                let mut evs = Vec::new();
                self.host.pump(Some(Duration::from_millis(8)), &mut evs);
            }
        }
        self.mark_dirty(w);
        true
    }

    fn paint_overlay(&mut self, w: usize, base: Option<&sk::Image>, overlay: &mut dyn Overlay) {
        self.ensure_surface(w);
        let scale = self.wins[w].scale;
        let extent = Self::logical_size(&self.wins[w]);
        let Some(surface) = self.wins[w].surface.as_mut() else {
            return;
        };
        {
            let canvas = surface.canvas();
            if let Some(b) = base {
                canvas.draw_image(b, (0, 0), None);
            }
            // The scrim stays put; the card grows and fades in or out about its anchor.
            {
                let mut c = SkiaCanvas::new(canvas, &self.metrics, extent, scale);
                overlay.paint_scrim(&mut c, extent);
            }
            let outer = canvas.save();
            if let Some(t) = overlay.transform() {
                let (ax, ay) = (t.anchor.x as f32 * scale, t.anchor.y as f32 * scale);
                canvas.translate((ax, ay));
                canvas.scale((t.scale, t.scale));
                canvas.translate((-ax, -ay));
                // (the layer is added below, once the card is known: a first paint has no anchor yet)
                let _ = t.alpha;
            }
            let layer = overlay
                .transform()
                .map(|t| canvas.save_layer_alpha(None, t.alpha.into()));
            {
                let mut c = SkiaCanvas::new(canvas, &self.metrics, extent, scale);
                overlay.paint(&mut c, extent);
            }
            if layer.is_some() {
                canvas.restore();
            }
            canvas.restore_to_count(outer);
        }
        self.present(w);
    }

    // ----- scripting -----

    fn run_script_line(&mut self, app: &App, line: &str) {
        let line = crate::widgetsets::text::input_line(line);
        let (cmd, arg) = line
            .split_once(' ')
            .map_or((line, ""), |(c, a)| (c, a.trim()));
        match cmd.to_ascii_lowercase().as_str() {
            "" | "#" => {}
            "quit" | "exit" => self.pending.push(InputEvent::Quit),
            "wait" => std::thread::sleep(Duration::from_millis(arg.parse().unwrap_or(100))),
            "tap" => {
                let n: Vec<i32> = arg
                    .split_whitespace()
                    .filter_map(|v| v.parse().ok())
                    .collect();
                if let [x, y] = n[..]
                    && !self.wins.is_empty()
                {
                    let s = self.wins[0].scale;
                    let h = self.wins[0].host;
                    for ev in [
                        HostEvent::PointerMove {
                            win: h,
                            x: x as f32 * s,
                            y: y as f32 * s,
                            touch: false,
                        },
                        HostEvent::PointerDown {
                            win: h,
                            x: x as f32 * s,
                            y: y as f32 * s,
                            button: MouseButton::Left,
                            touch: false,
                        },
                        HostEvent::PointerUp {
                            win: h,
                            x: x as f32 * s,
                            y: y as f32 * s,
                            button: MouseButton::Left,
                            touch: false,
                        },
                    ] {
                        self.translate(app, ev);
                    }
                }
            }
            "click" => match self
                .names
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(arg))
                .map(|(_, id)| *id)
            {
                Some(id) => self.pending.push(InputEvent::Message(id, Message::Click)),
                None => eprintln!("no control named '{arg}'"),
            },
            "focus" => {
                if let Some(id) = self
                    .names
                    .iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case(arg))
                    .map(|(_, id)| *id)
                {
                    self.pending
                        .push(InputEvent::Message(id, Message::SetFocus));
                }
            }
            "type" => {
                for ch in arg.chars() {
                    self.pending.push(InputEvent::KeyPress(ch));
                }
            }
            "key" => {
                let mut shift = ShiftState::empty();
                let mut key = None;
                for part in arg.split('+') {
                    match part.trim().to_ascii_lowercase().as_str() {
                        "shift" => shift.include(ShiftKey::Shift),
                        "ctrl" => shift.include(ShiftKey::Ctrl),
                        "alt" => shift.include(ShiftKey::Alt),
                        other => key = ShortCut::parse(other).and_then(|s| s.key),
                    }
                }
                if let Some(k) = key {
                    self.pending.push(InputEvent::KeyDown { key: k, shift });
                    self.pending.push(InputEvent::KeyUp { key: k, shift });
                }
            }
            "menu" => {
                for f in self.forms.keys() {
                    if let Some(m) = Self::menu_of(app, *f)
                        && let Some(e) = app
                            .menu_entries(m)
                            .into_iter()
                            .find(|e| e.path.eq_ignore_ascii_case(arg))
                    {
                        self.pending.push(InputEvent::MenuClick(e.id));
                    }
                }
            }
            "resize" => {
                let n: Vec<i32> = arg
                    .split_whitespace()
                    .filter_map(|v| v.parse().ok())
                    .collect();
                if let [w, h] = n[..]
                    && !self.wins.is_empty()
                {
                    let hid = self.wins[0].host;
                    self.host.set_frame(hid, None, Some((w, h)));
                    self.translate(
                        app,
                        HostEvent::Resized {
                            win: hid,
                            width: w,
                            height: h,
                        },
                    );
                }
            }
            "shot" => {
                if let Some(w) = self.wins.first_mut()
                    && let Some(s) = w.surface.as_mut()
                    && let Some(d) =
                        s.image_snapshot()
                            .encode(None, sk::EncodedImageFormat::PNG, 100)
                {
                    if let Err(e) = std::fs::write(arg, d.as_bytes()) {
                        eprintln!("shot {arg}: {e}");
                    } else if self.echo {
                        println!("wrote {arg}");
                    }
                }
            }
            _ => self.pending.push(InputEvent::Command(line.to_string())),
        }
    }

    fn pump_host(&mut self, app: &App, timeout: Option<Duration>) {
        let mut evs = Vec::new();
        self.host.pump(timeout, &mut evs);
        for ev in evs {
            self.translate(app, ev);
        }
    }

    /// Whether the control at `p` (client space of `form`) moves with a finger that drags it sideways: a slider's thumb, a
    /// switch, a track bar, a scroll bar.
    fn wants_drag(app: &App, form: ComponentId, p: Point) -> bool {
        const DRAGGABLE: &[&str] = &[
            "MdSlider",
            "MdSwitch",
            "TrackBar",
            "ToggleSwitch",
            "ScrollBar",
        ];
        let Some((mut id, _)) = app.control_at_pos(form, p) else {
            return false;
        };
        for _ in 0..3 {
            let Some(c) = app.control(id) else {
                return false;
            };
            if DRAGGABLE.contains(&c.class_name()) {
                return true;
            }
            let Some(parent) = c.ctl().parent() else {
                return false;
            };
            id = parent;
        }
        false
    }

    fn wants_text(app: &App, id: ComponentId) -> bool {
        let Some(c) = app.control(id) else {
            return false;
        };
        let class = c.class_name();
        matches!(c.native_kind(), NativeKind::Edit | NativeKind::Memo)
            || class.contains("Edit")
            || class.contains("Memo")
            || class.contains("Search")
            || (class == "ComboBox"
                && app
                    .get::<ComboBox>(id)
                    .is_some_and(|cb| cb.style != ComboBoxStyle::DropDownList))
    }
}

impl Widgetset for SkiaWidgetset {
    fn name(&self) -> &'static str {
        "skia"
    }

    /// On a touch host there is no persistent focus ring until a key (Tab, the arrows) is used: a control focused
    /// by the program or by a finger shows none (Material: no focus ring on touch).
    fn keyboard_cues(&self, _form: ComponentId) -> Option<bool> {
        self.cfg.touch_ui.then_some(false)
    }

    fn init(&mut self) -> ScreenInfo {
        let s = self.host.screen();
        self.screen_cache = Some(s);
        self.sync_system(true);
        let scale = self.scale_of(s.scale);
        ScreenInfo {
            width: (s.width as f32 / scale) as i32,
            height: (s.height as f32 / scale) as i32,
            pixels_per_inch: 96,
        }
    }

    fn unattended(&self) -> bool {
        self.host.unattended() || self.scripted
    }

    fn work_areas(&self) -> Vec<Rect> {
        let s = self.screen_cache.unwrap_or_else(|| self.host.screen());
        let scale = self.scale_of(s.scale);
        if self.host.multi_window() {
            return Vec::new();
        }
        let ins = self.wins.first().map(|w| w.insets).unwrap_or_default();
        let f = |v: i32| (v as f32 / scale).ceil() as i32;
        let (w, h) = (
            (s.width as f32 / scale) as i32,
            (s.height as f32 / scale) as i32,
        );
        if self.host.edge_to_edge() {
            let a = platform::form_area(
                Size::new(w, h),
                ins,
                self.wins.first().map_or(0, |w| w.ime),
                scale,
                true,
            );
            return vec![a];
        }
        vec![Rect::new(
            f(ins.left),
            f(ins.top),
            w - f(ins.right),
            h - f(ins.bottom),
        )]
    }

    fn poll_events(&mut self, app: &App, out: &mut Vec<InputEvent>) {
        self.ime_check(app);
        self.ime_follow(app);
        self.pump_host(app, Some(Duration::ZERO));
        self.tick(app);
        self.reveal_tick(app);
        out.append(&mut self.pending);
    }

    fn wait_event(&mut self, app: &App, timeout: Option<Duration>) {
        if self.scripted {
            if let Some(cmd) = self.script.pop_front() {
                self.run_script_line(app, &cmd);
                return;
            }
            self.pending.push(InputEvent::Quit);
            return;
        }
        if !self.pending.is_empty() {
            return;
        }
        // In the background (Android) there is nothing to draw: sleep longer.
        let t = if self.background {
            timeout.map_or(Duration::from_millis(500), |t| {
                t.max(Duration::from_millis(100))
            })
        } else {
            timeout.unwrap_or(Duration::from_millis(500))
        };
        // Frames while something moves: a steady 60 fps, idle otherwise.
        let snack_moving = self.snacks.front().is_some_and(|s| s.animating());
        let t = if (self.animating() || snack_moving) && !self.background {
            t.min(Duration::from_millis(touch::FRAME_MS))
        } else if !self.snacks.is_empty() && !self.background {
            t.min(Duration::from_millis(100))
        } else {
            t
        };
        self.pump_host(app, Some(t));
        self.tick(app);
    }

    fn terminate(&mut self) {
        self.host.terminate();
    }

    fn waker(&self) -> Option<std::sync::Arc<dyn Fn() + Send + Sync>> {
        self.host.waker()
    }

    fn set_app_title(&mut self, title: &str) {
        self.app_title = title.to_string();
    }

    fn create_handle(&mut self, app: &App, id: ComponentId) -> NativeHandle {
        let h = NativeHandle(self.next_handle);
        self.next_handle += 1;
        if let Some(c) = app.get_dyn(id)
            && !c.name().is_empty()
        {
            self.names.push((c.name().to_string(), id));
        }
        if Self::is_top_form(app, id)
            && let Some(w) = self.window_for_new_form(app, id)
        {
            let b = app
                .control(id)
                .map(|c| c.ctl().bounds())
                .unwrap_or_default();
            let menu_h = if Self::menu_of(app, id).is_some() {
                ui::MENU_BAR_HEIGHT
            } else {
                0
            };
            self.forms.insert(
                id,
                FormSlot {
                    win: w,
                    visible: false,
                    pos: b.top_left(),
                    menu_h,
                    forced: None,
                },
            );
        }
        h
    }

    fn destroy_handle(&mut self, _app: &App, id: ComponentId, _handle: NativeHandle) {
        self.names.retain(|(_, i)| *i != id);
        if let Some(slot) = self.forms.remove(&id) {
            let multi = self.host.multi_window();
            if let Some(w) = self.wins.get_mut(slot.win) {
                w.forms.retain(|f| *f != id);
                w.dirty = true;
            }
            if multi && slot.win < self.wins.len() {
                let host_id = self.wins[slot.win].host;
                self.host.destroy_window(host_id);
                // Keep indices stable: leave an empty window record behind.
                self.wins[slot.win].surface = None;
                self.wins[slot.win].size = (0, 0);
            }
        }
        if self.hint.as_ref().is_some_and(|(_, f, _)| *f == id) {
            self.hint = None;
        }
    }

    fn sync_control(&mut self, app: &App, id: ComponentId, dirty: Dirty) {
        if let Some(c) = app.get_dyn(id)
            && !c.name().is_empty()
            && !self.names.iter().any(|(_, i)| *i == id)
        {
            self.names.push((c.name().to_string(), id));
        }
        let Some(top) = Self::top_form_of(app, id) else {
            return;
        };
        let Some(slot) = self.forms.get(&top) else {
            return;
        };
        let w = slot.win;
        if id != top {
            if dirty.contains(
                Dirty::PAINT
                    | Dirty::BOUNDS
                    | Dirty::VISIBLE
                    | Dirty::CONTENT
                    | Dirty::TEXT
                    | Dirty::FONT
                    | Dirty::COLOR,
            ) {
                // A control that only needs painting damages its own place; anything that moves or shows or
                // hides controls (or lays out others) damages the whole window.
                let small = !dirty.contains(
                    Dirty::BOUNDS
                        | Dirty::VISIBLE
                        | Dirty::CONTENT
                        | Dirty::ZORDER
                        | Dirty::LAYOUT
                        | Dirty::MEASURE
                        | Dirty::RECREATE,
                );
                match (small, self.damage_rect(app, top, id)) {
                    (true, Some(r)) => self.wins[w].damage.add(r),
                    _ => self.wins[w].damage.everything(),
                }
                self.wins[w].dirty = true;
            }
            return;
        }
        let multi = self.host.multi_window();
        let (host_id, scale) = (self.wins[w].host, self.wins[w].scale);
        if dirty.contains(Dirty::CONTENT) {
            let menu_h = if Self::menu_of(app, id).is_some() {
                ui::MENU_BAR_HEIGHT
            } else {
                0
            };
            let changed = self.forms.get(&id).is_some_and(|s| s.menu_h != menu_h);
            if let Some(s) = self.forms.get_mut(&id) {
                s.menu_h = menu_h;
            }
            if changed && multi {
                let b = app
                    .control(id)
                    .map(|c| c.ctl().bounds())
                    .unwrap_or_default();
                self.host.set_frame(
                    host_id,
                    None,
                    Some((
                        (b.width() as f32 * scale).round() as i32,
                        ((b.height() + menu_h) as f32 * scale).round() as i32,
                    )),
                );
            }
        }
        if dirty.contains(Dirty::TEXT) {
            let t = app
                .control(id)
                .map(|c| c.ctl().text().to_string())
                .unwrap_or_default();
            self.host.set_title(host_id, &t);
        }
        if dirty.contains(Dirty::BOUNDS) && multi && !self.host.is_maximized(host_id) {
            // Only what differs from the window is sent to it: handing a window its own size and place back
            // (it was just resized by the user) fights the system, and a maximized window then restores.
            let b = app
                .control(id)
                .map(|c| c.ctl().bounds())
                .unwrap_or_default();
            let menu_h = self.forms.get(&id).map_or(0, |s| s.menu_h);
            let want = (
                (b.width() as f32 * scale).round() as i32,
                ((b.height() + menu_h) as f32 * scale).round() as i32,
            );
            let moved = self.forms.get(&id).is_some_and(|s| s.pos != b.top_left());
            if let Some(s) = self.forms.get_mut(&id) {
                s.pos = b.top_left();
            }
            let cur = self.wins[w].size;
            let resized = (cur.0 - want.0).abs() > 1 || (cur.1 - want.1).abs() > 1;
            let pos = moved.then(|| {
                (
                    (b.left as f32 * scale).round() as i32,
                    (b.top as f32 * scale).round() as i32,
                )
            });
            if pos.is_some() || resized {
                self.host.set_frame(host_id, pos, resized.then_some(want));
            }
            if resized {
                self.wins[w].size = want;
                self.wins[w].asked = Some((want, std::time::Instant::now()));
            }
            self.wins[w].normal = b;
        }
        if dirty.contains(Dirty::VISIBLE) {
            let visible = app.control(id).is_some_and(|c| c.ctl().visible());
            if let Some(s) = self.forms.get_mut(&id) {
                s.visible = visible;
            }
            self.wins[w].forms.retain(|f| *f != id);
            if visible {
                self.wins[w].forms.push(id);
            }
            if multi {
                self.host.set_visible(host_id, visible);
                if visible {
                    let st = app
                        .form(id)
                        .map_or(WindowState::Normal, |f| f.form().window_state());
                    self.host.set_maximized(
                        host_id,
                        matches!(st, WindowState::Maximized | WindowState::FullScreen),
                    );
                }
            } else {
                // The first form fills the screen; a form shown after it floats over it.
                if let Some(s) = self.forms.get_mut(&id) {
                    s.forced = None;
                }
                self.fit_base_form(app, w);
                if self.wins[w].forms.len() == 1 {
                    self.host.set_visible(host_id, true);
                }
            }
            self.mark_dirty(w);
        }
        if dirty.contains(Dirty::ZORDER) || dirty.contains(Dirty::PAINT) {
            self.mark_dirty(w);
        }
    }

    fn paint(&mut self, app: &App) {
        for f in app.paint_pending_forms() {
            if let Some(slot) = self.forms.get(&f) {
                let w = slot.win;
                // A repaint nobody told us the place of (`request_paint`, a style change): all of it.
                if !self.wins[w].dirty {
                    self.wins[w].damage.everything();
                }
                self.wins[w].dirty = true;
            }
        }
        self.snack_frame();
        if self.background {
            // Nothing is shown; the first frame after the return is a whole one.
            for win in &mut self.wins {
                if win.dirty {
                    win.damage.everything();
                }
            }
            return;
        }
        for w in 0..self.wins.len() {
            if self.wins[w].dirty && !self.wins[w].forms.is_empty() && self.wins[w].size.0 > 0 {
                self.render_window(app, w);
            } else if self.wins[w].fx_dirty
                && !self.wins[w].forms.is_empty()
                && self.wins[w].size.0 > 0
            {
                self.wins[w].fx_dirty = false;
                self.draw_fx(app, w, false);
            }
        }
        self.check_watch();
    }

    fn metrics(&self) -> &dyn TextMetrics {
        &self.metrics
    }

    fn set_focus(&mut self, app: &App, id: ComponentId) {
        self.focus_text(app, id);
    }

    fn begin_modal(&mut self, _app: &App, form: ComponentId) {
        if let Some(slot) = self.forms.get(&form) {
            let w = slot.win;
            self.mark_dirty(w);
        }
    }

    fn end_modal(&mut self, _app: &App, form: ComponentId) {
        if let Some(slot) = self.forms.get(&form) {
            let w = slot.win;
            self.mark_dirty(w);
        }
    }

    fn bring_to_front(&mut self, _app: &App, form: ComponentId) {
        if let Some(slot) = self.forms.get(&form) {
            let (w, visible) = (slot.win, slot.visible);
            if visible && self.host.multi_window() {
                let h = self.wins[w].host;
                self.host.raise(h);
            }
        }
    }

    fn prompt_user(
        &mut self,
        caption: &str,
        message: &str,
        dlg_type: MsgDlgType,
        buttons: MsgDlgButtons,
        default: Option<MsgDlgBtn>,
    ) -> ModalResult {
        let list: Vec<MsgDlgBtn> = buttons.iter().collect();
        let fallback = default
            .or_else(|| list.first().copied())
            .map_or(ModalResult::Cancel, |b| b.modal_result());
        if self.wins.is_empty() || list.is_empty() || self.scripted {
            return fallback;
        }
        // Closed without an answer (the window's close button): Cancel/No, never the default (XPLAT-02).
        let dismissed_answer = [
            MsgDlgBtn::Cancel,
            MsgDlgBtn::No,
            MsgDlgBtn::Close,
            MsgDlgBtn::Ok,
            MsgDlgBtn::Abort,
            MsgDlgBtn::Ignore,
        ]
        .into_iter()
        .find(|b| list.contains(b))
        .map_or(ModalResult::Cancel, |b| b.modal_result());
        let mut mb = MessageBox::new(caption, message, dlg_type, list, default);
        let w = self.active_win.min(self.wins.len() - 1);
        let alive = self.run_overlay(w, &mut mb);
        // Unattended runs (tests) that idle out keep the default answer.
        let dismissed = if alive && self.host.unattended() {
            fallback
        } else {
            dismissed_answer
        };
        mb.result().unwrap_or(dismissed)
    }

    fn show_popup_menu(
        &mut self,
        app: &App,
        menu: ComponentId,
        form: ComponentId,
        pos: Point,
    ) -> Option<ComponentId> {
        let w = self.forms.get(&form)?.win;
        let r = self.client_rect(app, form)?;
        let tree = MenuTree::from_entries(&app.menu_entries(menu));
        let roots = tree.roots.clone();
        let mut popup = PopupMenu::new(
            tree,
            roots,
            Point::new(r.left + pos.x, r.top + pos.y),
            self.cfg.touch_ui,
        );
        self.run_overlay(w, &mut popup);
        popup.chosen()
    }

    fn show_popup_menu_at(
        &mut self,
        app: &App,
        menu: ComponentId,
        pos: Point,
    ) -> Option<ComponentId> {
        let w = self.active_win.min(self.wins.len().checked_sub(1)?);
        let tree = MenuTree::from_entries(&app.menu_entries(menu));
        let roots = tree.roots.clone();
        let mut popup = PopupMenu::new(tree, roots, pos, self.cfg.touch_ui);
        self.run_overlay(w, &mut popup);
        popup.chosen()
    }

    fn show_hint(&mut self, app: &App, text: Option<&str>, form: ComponentId, pos: Point) {
        let new = text.map(|t| (t.to_string(), form, app.hint_anchor(pos)));
        if new != self.hint {
            self.hint = new;
            if let Some(slot) = self.forms.get(&form) {
                let w = slot.win;
                self.mark_dirty(w);
            }
        }
    }

    fn file_dialog(&mut self, _app: &App, params: &FileDialogParams) -> Option<Vec<String>> {
        // The system's document picker: the chosen documents come back as files of the app's cache.
        let mode = if params.save { 1 } else { 0 };
        let mime = platform::mime_from_filter(&params.filter, params.filter_index);
        self.host
            .pick_documents(mode, &mime, &params.file_name, params.multi_select)
    }

    /// Android: the system's folder picker.  The desktop: the Material folder chooser with favorites, recents and
    /// a path entry; a scripted run has no one to ask.
    fn select_folder(
        &mut self,
        _app: &App,
        params: &crate::folder_picker::FolderDialogParams,
    ) -> Option<Vec<String>> {
        if self.wins.is_empty() || self.scripted {
            return None;
        }
        if cfg!(target_os = "android") {
            return self.host.pick_documents(2, "", "", false);
        }
        let mut picker = folderpicker::FolderPicker::new(params);
        let w = self.active_win.min(self.wins.len() - 1);
        self.run_overlay(w, &mut picker);
        picker.chosen()
    }

    fn color_dialog(&mut self, _app: &App, initial: Color) -> Option<Color> {
        if self.wins.is_empty() || self.scripted {
            return None;
        }
        let mut picker = dialogs::ColorPicker::new(initial);
        let w = self.active_win.min(self.wins.len() - 1);
        self.run_overlay(w, &mut picker);
        picker.chosen()
    }

    fn text_scale_factor(&self) -> Option<f64> {
        self.host.text_scale()
    }

    fn clipboard_text(&mut self) -> Option<String> {
        // The system's; the program's own copy when the platform has none (or refuses to say).
        self.host
            .clipboard_text()
            .or_else(|| Some(self.clipboard.clone()))
    }

    fn set_clipboard_text(&mut self, text: &str) -> bool {
        self.clipboard = text.to_string();
        self.host.set_clipboard_text(text);
        true
    }

    fn close_popup_menu(&mut self) {}

    fn set_screen_cursor(&mut self, _app: &App, cursor: Option<Cursor>) {
        if let Some(w) = self.wins.get(self.active_win) {
            let h = w.host;
            self.host.set_cursor(h, cursor.unwrap_or(Cursor::Default));
        }
    }

    fn cursor_pos(&self) -> Option<Point> {
        let (x, y) = self.host.cursor_pos()?;
        let s = self.wins.first().map_or(1.0, |w| w.scale);
        Some(Point::new((x as f32 / s) as i32, (y as f32 / s) as i32))
    }

    fn font_names(&self) -> Vec<String> {
        self.metrics.family_names()
    }

    fn client_origin(&self, app: &App, id: ComponentId) -> Option<Point> {
        let r = self.client_rect(app, id)?;
        let slot = self.forms.get(&id)?;
        if self.host.multi_window() {
            Some(Point::new(slot.pos.x + r.left, slot.pos.y + r.top))
        } else {
            Some(r.top_left())
        }
    }

    fn system_metric(&self, metric: crate::utils::SystemMetric) -> Option<i32> {
        use crate::utils::SystemMetric as M;
        if !self.cfg.touch_ui {
            return None;
        }
        Some(match metric {
            M::ScrollBarWidth | M::ScrollBarHeight => 20,
            M::DragThreshold => 10,
            M::MenuHeight => 40,
            M::DoubleClickTime => 400,
            M::DoubleClickWidth => 24,
            _ => return None,
        })
    }

    fn dark_mode(&self) -> Option<bool> {
        self.host.dark_mode()
    }

    fn native_controls(&self) -> bool {
        false
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// Shows a snackbar on the Skia widgetset of `app`; whether there is one.
pub fn snackbar(
    app: &mut App,
    text: &str,
    action: Option<&str>,
    on_action: Option<Box<dyn FnOnce()>>,
) -> bool {
    match app.widgetset_as::<SkiaWidgetset>() {
        Some(ws) => {
            ws.snackbar(text, action, on_action);
            true
        }
        None => false,
    }
}

/// A modal bottom sheet of choices (see [`SkiaWidgetset::bottom_sheet`]).
pub fn bottom_sheet(app: &mut App, title: &str, items: &[&str]) -> Option<usize> {
    app.widgetset_as::<SkiaWidgetset>()?
        .bottom_sheet(title, items)
}

/// The Material date picker (see [`SkiaWidgetset::date_picker`]).
pub fn date_picker(
    app: &mut App,
    initial: (i32, u32, u32),
    min: Option<(i32, u32, u32)>,
    max: Option<(i32, u32, u32)>,
) -> Option<(i32, u32, u32)> {
    app.widgetset_as::<SkiaWidgetset>()?
        .date_picker(initial, min, max)
}

/// The Material time picker (see [`SkiaWidgetset::time_picker`]).
pub fn time_picker(app: &mut App, hour: u32, minute: u32, is24: bool) -> Option<(u32, u32)> {
    app.widgetset_as::<SkiaWidgetset>()?
        .time_picker(hour, minute, is24)
}
