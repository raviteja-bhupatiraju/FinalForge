//! Styles and dark mode (Delphi's VCL styles, `TStyleManager`).
//!
//! A [`Style`] is a palette for every `clXxx` system color, some system
//! metrics, named colors of its own (`Accent`, an application's
//! `Git.Added`...) and optional per-class palettes (a `TabBar` with another
//! face color).  It is read from a `.ccls` file (TOML or JSON) or from
//! embedded bytes, or built in code.  [`StyleManager`] holds the registered
//! styles and the active one:
//!
//! ```no_run
//! # use ccl::prelude::*;
//! # use ccl::styles::{Style, StyleManager};
//! # fn f(app: &mut App) {
//! StyleManager::register_style(Style::load("styles/my-dark.ccls").unwrap());   // or ccl::styles::bundled::register_all()
//! app.set_style("My Dark");                    // every form repaints, title bars go dark
//! app.set_style(ccl::styles::SYSTEM);          // follow the desktop's light/dark setting
//! # }
//! ```
//!
//! # How it works (and what it costs)
//!
//! Every system color a control paints with is resolved at paint time
//! (`colorref` on Win32, `rgb` on GTK, [`Color::to_rgb_default`]
//! elsewhere).  Each of them first asks [`sys_rgb`]: one thread-local
//! pointer load and a compare when no style is set, so a program that never
//! sets one pays a few bytes.  The manager, the parser, the native dark
//! mode code, the dark glyph adaptation ([`adapt_image`]) and the bundled
//! styles are linked only when a program calls them.
//!
//! Per-control styling ([`StyleElements`] and `StyleName`, extension
//! properties of every control, see [`crate::ctlext`]) and per-class
//! palettes switch the palette for the control being painted through a
//! hook in [`App::paint_info`], installed only when they are used.
//!
//! The native side: on Win32 a dark style makes title bars dark
//! (`DWMWA_USE_IMMERSIVE_DARK_MODE`), themes the common controls
//! (`DarkMode_Explorer`, `DarkMode_CFD`: scroll bars, list boxes, edits,
//! combo boxes) and, where the system supports it (Windows 10 1903 and
//! later), menus; on GTK it sets `gtk-application-prefer-dark-theme` and
//! colors the native widgets from the palette.
//!
//! The bundled styles (`Windows11 Light`/`Dark`, `Adwaita Light`/`Dark`)
//! are behind feature `styles-bundled` ([`bundled`]).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::app::App;
use crate::component::ComponentId;
use crate::graphics::Image;
use crate::types::{Color, SystemColor};
use crate::utils::SystemMetric;

pub mod design;
mod manager;
mod native;
mod parse;
mod style;
pub mod tokens;

#[cfg(feature = "styles-bundled")]
pub mod bundled;

pub use manager::{
    HIGH_CONTRAST, NATIVE, SYSTEM, StyleChangedArgs, StyleManager, builtin_dark,
    high_contrast_style,
};
pub use style::{
    DESIGN_KEYS, Style, StyleElement, StyleElements, all_elements, element_of, hex, parse_color,
};

/// The number of metrics a palette can override.
const METRICS: usize = 13;

/// The resolved colors (and metrics) paint code reads: per system color
/// `0` (not styled: the platform's color) or `0x01RRGGBB`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Palette {
    pub(crate) rgb: [u32; SystemColor::COUNT],
    /// Per [`SystemMetric`]: `i32::MIN` (not styled) or the value.
    pub(crate) metrics: [i32; METRICS],
}

impl Default for Palette {
    fn default() -> Self {
        Palette {
            rgb: [0; SystemColor::COUNT],
            metrics: [i32::MIN; METRICS],
        }
    }
}

impl Palette {
    /// The color of `s` (`None`: not styled).
    pub fn get(&self, s: SystemColor) -> Option<Color> {
        let v = self.rgb[s as usize];
        (v != 0).then_some(Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
    }
    /// Sets (`Some`, an RGB color or another system color resolved
    /// against this palette) or clears the color of `s`.
    /// `clDefault` and `clNone` are never styled.
    pub fn set(&mut self, s: SystemColor, c: Option<Color>) {
        if matches!(s, SystemColor::Default | SystemColor::None) {
            return;
        }
        self.rgb[s as usize] = match c {
            None => 0,
            Some(Color::Rgb(r, g, b)) => {
                0x0100_0000 | u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
            }
            Some(Color::System(o)) => {
                let v = self.rgb[o as usize];
                if v != 0 {
                    v
                } else {
                    0x0100_0000 | o.default_rgb()
                }
            }
        };
    }
    /// The value of metric `m` (`None`: not styled).
    pub fn metric(&self, m: SystemMetric) -> Option<i32> {
        let v = self.metrics[m as usize];
        (v != i32::MIN).then_some(v)
    }
    pub fn set_metric(&mut self, m: SystemMetric, v: Option<i32>) {
        self.metrics[m as usize] = v.unwrap_or(i32::MIN);
    }
    /// Whether nothing is styled.
    pub fn is_empty(&self) -> bool {
        self.rgb.iter().all(|v| *v == 0) && self.metrics.iter().all(|v| *v == i32::MIN)
    }
    /// The entries of `over` that are set replace this palette's.
    pub fn overlay(&mut self, over: &Palette) {
        for (a, b) in self.rgb.iter_mut().zip(over.rgb.iter()) {
            if *b != 0 {
                *a = *b;
            }
        }
        for (a, b) in self.metrics.iter_mut().zip(over.metrics.iter()) {
            if *b != i32::MIN {
                *a = *b;
            }
        }
    }
}

thread_local! {
    /// The palette paint code resolves system colors against (null: the
    /// platform's).  Palettes are never freed once made current (a style
    /// switch leaks the few hundred bytes of the old one), so the pointer
    /// stays valid for the thread's life.
    static CURRENT: Cell<*const Palette> = const { Cell::new(std::ptr::null()) };
    /// The palette of the style in effect (what [`end_paint`] puts back).
    static BASE: Cell<*const Palette> = const { Cell::new(std::ptr::null()) };
    /// Picks the palette of the control about to be painted (per-control
    /// `StyleName`/`StyleElements`, per-class palettes); set only when
    /// something needs it.
    static PAINT_HOOK: Cell<Option<PaintHook>> = const { Cell::new(None) };
    /// Told about `OnSettingChange` (a style following the desktop's
    /// light/dark or high contrast setting).
    static SETTING_HOOK: Cell<Option<SettingHook>> = const { Cell::new(None) };
    /// The control being painted has a style of its own (`StyleName` set on it
    /// or a container): the chrome opt-in then does not apply to it.
    static PAINT_STYLED: Cell<bool> = const { Cell::new(false) };
    /// [`adapt_image`]'s adaptation, installed by [`StyleManager`].
    static IMAGE_HOOK: Cell<Option<ImageHook>> = const { Cell::new(None) };
    /// The glyphs [`adapt_image`] adapted: (hash, glyph, adapted).
    static ADAPTED: RefCell<Vec<(u64, Image, Rc<Image>)>> = const { RefCell::new(Vec::new()) };
}

type PaintHook = fn(&App, ComponentId);
type SettingHook = fn(&mut App, &str);
type ImageHook = fn(&Image) -> Option<Rc<Image>>;

/// The color of system color `s` in the current palette as `0xRRGGBB`,
/// `None` when no style sets it (the platform's color applies).  The core
/// lookup of every paint routine: keep it this small.
#[inline]
pub fn sys_rgb(s: SystemColor) -> Option<u32> {
    let p = CURRENT.with(Cell::get);
    if p.is_null() {
        return None;
    }
    // SAFETY: palettes made current are leaked (never freed).
    let v = unsafe { (*p).rgb[s as usize] };
    (v != 0).then_some(v & 0x00FF_FFFF)
}

/// A metric of the current palette (`None`: the platform's).
#[inline]
pub fn sys_metric(m: SystemMetric) -> Option<i32> {
    let p = CURRENT.with(Cell::get);
    if p.is_null() {
        return None;
    }
    // SAFETY: as in `sys_rgb`.
    unsafe { &*p }.metric(m)
}

/// The current palette (`None`: the platform's colors).
pub fn current_palette() -> Option<&'static Palette> {
    let p = CURRENT.with(Cell::get);
    // SAFETY: as in `sys_rgb`.
    (!p.is_null()).then(|| unsafe { &*p })
}

/// Makes `p` the palette system colors resolve against (`None`: the
/// platform's).  Paint code of a control that must ignore the style can
/// set `None` around its drawing.
pub fn set_current_palette(p: Option<&'static Palette>) {
    CURRENT.with(|c| c.set(p.map_or(std::ptr::null(), |p| p as *const Palette)));
}

/// Runs `f` with `p` as the palette every control paints with (`None`:
/// the platform's colors) and per-control palettes off, then puts the
/// application's back: a picture of a form in another style (the
/// designer's previews) without switching the application's style.
pub fn with_palette<R>(p: Option<&'static Palette>, f: impl FnOnce() -> R) -> R {
    struct Restore(*const Palette, *const Palette, Option<PaintHook>);
    impl Drop for Restore {
        fn drop(&mut self) {
            BASE.with(|c| c.set(self.0));
            CURRENT.with(|c| c.set(self.1));
            PAINT_HOOK.with(|c| c.set(self.2));
        }
    }
    let _restore = Restore(
        BASE.with(Cell::get),
        CURRENT.with(Cell::get),
        PAINT_HOOK.with(Cell::get),
    );
    let p = p.map_or(std::ptr::null(), |p| p as *const Palette);
    BASE.with(|c| c.set(p));
    CURRENT.with(|c| c.set(p));
    PAINT_HOOK.with(|c| c.set(None));
    f()
}

/// Called by [`App::paint_info`] (and the native color messages) before a
/// control paints: picks its palette when per-control styling is in use.
#[inline]
pub(crate) fn select_for(app: &App, id: ComponentId) {
    if let Some(h) = PAINT_HOOK.with(Cell::get) {
        h(app, id);
    }
}

/// Called by `App::setting_changed` (`OnSettingChange`).
#[inline]
pub(crate) fn setting_changed(app: &mut App, section: &str) {
    if let Some(h) = SETTING_HOOK.with(Cell::get) {
        h(app, section);
    }
}

/// Records whether the control about to paint has an explicit style name
/// (the paint hook calls it).
pub(crate) fn set_paint_styled(on: bool) {
    PAINT_STYLED.with(|c| c.set(on));
}

/// Whether the control being painted has a style of its own (a designed
/// form in its project's style): the tokens' chrome leaves it alone.
pub fn painting_styled() -> bool {
    PAINT_STYLED.with(Cell::get)
}

/// Whether per-control or per-class palettes are in use (the paint hook
/// is installed).
pub fn per_control_active() -> bool {
    PAINT_HOOK.with(Cell::get).is_some()
}

/// After a paint (or a paint pass): system colors resolve against the
/// application's palette again, not the last painted control's.
#[inline]
pub(crate) fn end_paint() {
    PAINT_STYLED.with(|c| c.set(false));
    if PAINT_HOOK.with(Cell::get).is_some() {
        CURRENT.with(|c| c.set(BASE.with(Cell::get)));
    }
}

/// Sets the application's palette (and makes it current).
pub(crate) fn set_base_palette(p: Option<&'static Palette>) {
    let p = p.map_or(std::ptr::null(), |p| p as *const Palette);
    BASE.with(|c| c.set(p));
    CURRENT.with(|c| c.set(p));
}

pub(crate) fn set_paint_hook(h: Option<PaintHook>) {
    PAINT_HOOK.with(|c| c.set(h));
}

pub(crate) fn set_setting_hook(h: Option<SettingHook>) {
    SETTING_HOOK.with(|c| c.set(h));
}

/// The perceived lightness of a color (0..=255, Rec. 601 luma), with the
/// current palette for system colors: a dark style's `clWindow` is below
/// 128.
pub fn luminance(c: Color) -> u8 {
    let (r, g, b) = c.to_rgb_default();
    ((u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114) / 1000) as u8
}

/// Whether the current palette is dark (its `clWindow` is).
pub fn is_dark() -> bool {
    luminance(Color::WINDOW) < 128
}

/// `light` in a light palette, `dark` in a dark one: for the few colors
/// custom paint code picks itself (a chart's grid lines, a toggle's knob).
pub fn pick(light: Color, dark: Color) -> Color {
    if is_dark() { dark } else { light }
}

/// A color chosen for a light background, adapted to the current
/// palette: unchanged in a light one; in a dark one with its lightness
/// mirrored (hue and saturation kept), so a light gray fill becomes a dark
/// gray, black text white, and a dark blue link a light blue.  For custom
/// paint code with colors of its own (no system color fits).
pub fn adapt(c: Color) -> Color {
    if !is_dark() {
        return c;
    }
    adapt_dark(c)
}

/// [`adapt`]'s dark mapping, whatever the palette.
pub fn adapt_dark(c: Color) -> Color {
    let Color::Rgb(r, g, b) = c else { return c };
    let (h, l, s) = crate::graphics::rgb_to_hls(r, g, b);
    // HLS lightness is 0..=240; very light fills land on the dark styles'
    // surfaces (about #1C1C1C), not on black.
    let nl = (240 - i32::from(l)).clamp(26, 236) as u16;
    let (r, g, b) = crate::graphics::hls_to_rgb(h, nl, s);
    Color::Rgb(r, g, b)
}

/// A glyph adapted to the current palette: in a dark one, its black and
/// dark gray strokes (pixels with little color) get light, colored
/// pixels stay; `None` in a light one (draw the glyph as it is).  Image
/// lists, tool bars and trees draw their glyphs through it.
///
/// The adaptation is installed by [`StyleManager`] when it first applies a
/// style (a program that never sets one does not link it), and its results
/// are cached: painting the same glyph again costs a hash and a compare,
/// not a new image.  The cache is emptied when the style in effect changes.
#[inline]
pub fn adapt_image(img: &crate::graphics::Image) -> Option<Rc<crate::graphics::Image>> {
    IMAGE_HOOK.with(Cell::get).and_then(|h| h(img))
}

/// At most this many adapted glyphs are kept (then the cache starts over).
const ADAPTED_MAX: usize = 1024;

/// [`adapt_image`] once a style is in use.
#[inline(never)]
fn adapt_image_cached(img: &crate::graphics::Image) -> Option<Rc<crate::graphics::Image>> {
    // Icons are drawn in the style's colors already.
    if !is_dark() || crate::graphics::has_vector_source(img) {
        return None;
    }
    // FNV-1a over the size and the pixels.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for v in [img.width as u32, img.height as u32]
        .iter()
        .chain(img.pixels.iter())
    {
        hash = (hash ^ u64::from(*v)).wrapping_mul(0x0100_0000_01b3);
    }
    ADAPTED.with(|c| {
        if let Some((_, _, a)) = c.borrow().iter().find(|(h, o, _)| *h == hash && o == img) {
            return Some(a.clone());
        }
        let adapted = Rc::new(adapt_image_dark(img));
        let mut c = c.borrow_mut();
        if c.len() >= ADAPTED_MAX {
            c.clear();
        }
        let mut key = img.clone();
        key.encoded = None;
        c.push((hash, key, adapted.clone()));
        Some(adapted)
    })
}

/// Installs [`adapt_image`]'s adaptation (a style is in use).
pub(crate) fn install_image_adaptation() {
    IMAGE_HOOK.with(|c| c.set(Some(adapt_image_cached)));
}

/// Forgets the adapted glyphs (the style in effect changed).
pub(crate) fn clear_adapted_images() {
    ADAPTED.with(|c| c.borrow_mut().clear());
}

/// How many adapted glyphs [`adapt_image`] keeps now.
pub fn adapted_image_count() -> usize {
    ADAPTED.with(|c| c.borrow().len())
}

/// [`adapt_image`]'s dark mapping, whatever the palette.  Thin dark
/// strokes (lines, text, outlines) are made light; a large dark area (a
/// filled box, a screen) keeps its inside and gets a light edge, so it
/// does not turn into a bright block: an area is large when a pixel lies
/// at least `thick` pixels deep in it (3, or a sixth of the glyph's
/// side for big ones).
#[inline(never)]
pub fn adapt_image_dark(img: &crate::graphics::Image) -> crate::graphics::Image {
    let mut out = img.clone();
    out.encoded = None;
    let (w, h) = (img.width.max(0) as usize, img.height.max(0) as usize);
    let n = w * h;
    if out.pixels.len() < n {
        return out;
    }
    // The dark, nearly gray, visible pixels.
    let dark: Vec<bool> = out.pixels[..n]
        .iter()
        .map(|p| {
            let (r, g, b) = ((*p >> 16) as u8, (*p >> 8) as u8, *p as u8);
            let luma = (u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114) / 1000;
            *p >> 24 != 0 && r.max(g).max(b) - r.min(g).min(b) <= 48 && luma < 110
        })
        .collect();
    // How deep each one is in its dark area: the chessboard distance to
    // the nearest other pixel (outside the image counts as other).
    let mut depth: Vec<u16> = dark.iter().map(|d| if *d { u16::MAX } else { 0 }).collect();
    let at = |x: usize, y: usize| y * w + x;
    for y in 0..h {
        for x in 0..w {
            let i = at(x, y);
            if !dark[i] {
                continue;
            }
            let edge = x == 0 || y == 0 || x + 1 == w || y + 1 == h;
            let mut d = if edge { 1 } else { depth[i] };
            if !edge {
                for (dx, dy) in [(-1i32, 0i32), (-1, -1), (0, -1), (1, -1)] {
                    d = d.min(
                        depth[at((x as i32 + dx) as usize, (y as i32 + dy) as usize)]
                            .saturating_add(1),
                    );
                }
            }
            depth[i] = d;
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let i = at(x, y);
            if !dark[i] || x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                continue;
            }
            let mut d = depth[i];
            for (dx, dy) in [(1i32, 0i32), (1, 1), (0, 1), (-1, 1)] {
                d = d.min(
                    depth[at((x as i32 + dx) as usize, (y as i32 + dy) as usize)].saturating_add(1),
                );
            }
            depth[i] = d;
        }
    }
    // The deepest pixel of each dark area (8-connected).
    let thick = 3.max(w.min(h) / 6) as u16;
    let mut area = vec![usize::MAX; n];
    let mut deepest: Vec<u16> = Vec::new();
    let mut stack = Vec::new();
    for start in 0..n {
        if !dark[start] || area[start] != usize::MAX {
            continue;
        }
        let id = deepest.len();
        let mut max = 0;
        area[start] = id;
        stack.push(start);
        while let Some(i) = stack.pop() {
            max = max.max(depth[i]);
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        continue;
                    }
                    let j = at(nx as usize, ny as usize);
                    if dark[j] && area[j] == usize::MAX {
                        area[j] = id;
                        stack.push(j);
                    }
                }
            }
        }
        deepest.push(max);
    }
    for i in 0..n {
        // Strokes all light; a large area only along its edge.
        if !dark[i] || (deepest[area[i]] >= thick && depth[i] > 1) {
            continue;
        }
        let p = &mut out.pixels[i];
        let a = *p >> 24;
        let (r, g, b) = ((*p >> 16) as u8, (*p >> 8) as u8, *p as u8);
        let luma = (u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114) / 1000;
        // Lightness mirrored about the middle, the slight tint kept.
        let d = 230 - 2 * luma as i32;
        let f = |c: u8| (i32::from(c) + d).clamp(0, 255) as u32;
        *p = a << 24 | f(r) << 16 | f(g) << 8 | f(b);
    }
    out
}
