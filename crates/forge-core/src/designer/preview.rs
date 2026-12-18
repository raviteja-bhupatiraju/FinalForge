//! The Form Preview (FireMonkey's Multi-Device Preview, for native
//! controls): the form being designed shown at once at several DPIs
//! (100 %, 150 %, 200 %), in light and dark colors and at several window
//! sizes, each a read-only picture made from the designer's current `.rfm`
//! text, with the problems each configuration shows:
//!
//! * text that no longer fits its control (a caption wider than its
//!   button at 200 %: text does not grow exactly with the DPI);
//! * controls that overlap, leave their parent or are squeezed to nothing
//!   at another window size (anchors or `Align` that do not do what was
//!   meant), compared with the designed size;
//! * text whose color is too close to its background in a theme (a
//!   hard-coded `clBlack` on a dark form).
//!
//! The pictures are made off-screen: the text is loaded into an
//! application of its own ([`PreviewRenderer`]) on a widgetset that only
//! measures (with the fonts of the configuration's DPI), laid out at the
//! configuration's size and painted at its DPI (GDI on Windows) with the
//! theme's palette ([`ccl::styles::with_palette`]).  Nothing of the IDE's
//! application is touched, and the designed form is never changed.
//!
//! [`PreviewView`] draws the tiles; the IDE's Preview pane
//! (`crates/final-forge/features/form_preview.rs`) keeps them in step with the designer.

use std::cell::RefCell;
use std::collections::HashMap;

use ccl::app::App;
use ccl::component::{ClassRegistry, ComponentId, ComponentStateFlag};
use ccl::controls::*;
use ccl::event::Event;
#[cfg(not(windows))]
use ccl::graphics::MonospaceMetrics;
use ccl::graphics::{
    Canvas, FillRule, Image, ImageFilter, TextMetrics, blend_colors, fit_text, round_rect_path,
};
use ccl::messages::*;
use ccl::reflect::Value;
use ccl::styles::{Palette, StyleManager};
use ccl::types::*;
use ccl::widgetset::{InputEvent, ScreenInfo, Widgetset};

// ---------------------------------------------------------------------------
// Configurations
// ---------------------------------------------------------------------------

/// The colors a preview paints with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Theme {
    /// The project's style when it is a light one, else the platform's
    /// colors.
    Light,
    /// The project's style when it is a dark one, else Windows 11 Dark.
    Dark,
}

impl Theme {
    pub fn key(self) -> &'static str {
        match self {
            Theme::Light => "light",
            Theme::Dark => "dark",
        }
    }
    pub fn caption(self) -> &'static str {
        match self {
            Theme::Light => "Light",
            Theme::Dark => "Dark",
        }
    }
    pub fn parse(s: &str) -> Option<Theme> {
        match s.trim().to_ascii_lowercase().as_str() {
            "light" => Some(Theme::Light),
            "dark" => Some(Theme::Dark),
            _ => None,
        }
    }
}

/// A window size to preview at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SizePreset {
    pub name: String,
    /// The client size; 0 x 0: the size the form is designed at.
    pub width: i32,
    pub height: i32,
    /// Shown (unchecked presets are kept but not previewed).
    pub enabled: bool,
}

impl SizePreset {
    pub fn new(name: &str, width: i32, height: i32) -> Self {
        SizePreset {
            name: name.to_string(),
            width,
            height,
            enabled: true,
        }
    }
    /// The designed size.
    pub fn designed() -> Self {
        SizePreset::new("Designed", 0, 0)
    }
    pub fn is_designed(&self) -> bool {
        self.width <= 0 || self.height <= 0
    }
    /// The size it previews a form designed at `designed` at.
    pub fn size_for(&self, designed: Size) -> Size {
        if self.is_designed() {
            designed
        } else {
            Size::new(self.width, self.height)
        }
    }
}

/// What the Preview pane shows: every enabled size at every DPI in every
/// theme.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewOptions {
    /// Percentages (100, 150, 200).
    pub scales: Vec<i32>,
    pub themes: Vec<Theme>,
    pub presets: Vec<SizePreset>,
}

/// The DPI percentages the pane offers.
pub const SCALES: [i32; 3] = [100, 150, 200];

impl Default for PreviewOptions {
    fn default() -> Self {
        PreviewOptions {
            scales: SCALES.to_vec(),
            themes: vec![Theme::Light, Theme::Dark],
            presets: default_presets(),
        }
    }
}

/// The sizes a new installation previews: the designed one, a narrow
/// window and a large one.
pub fn default_presets() -> Vec<SizePreset> {
    vec![
        SizePreset::designed(),
        SizePreset::new("Narrow", 480, 640),
        SizePreset::new("Large", 1366, 768),
    ]
}

/// The settings keys (`feature.<key>=...` in the IDE's settings file).
pub const SETTING_PRESETS: &str = "preview.presets";
pub const SETTING_SCALES: &str = "preview.scales";
pub const SETTING_THEMES: &str = "preview.themes";

/// Presets as one settings value: `Designed=0x0;Narrow=480x640;!Large=1366x768`
/// (`!`: not shown).
pub fn format_presets(presets: &[SizePreset]) -> String {
    presets
        .iter()
        .map(|p| {
            format!(
                "{}{}={}x{}",
                if p.enabled { "" } else { "!" },
                p.name.replace([';', '='], " ").trim(),
                p.width.max(0),
                p.height.max(0)
            )
        })
        .collect::<Vec<_>>()
        .join(";")
}

/// Presets from [`format_presets`]'s text; entries that do not read are
/// skipped.
pub fn parse_presets(text: &str) -> Vec<SizePreset> {
    let mut out = Vec::new();
    for item in text.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let (enabled, item) = match item.strip_prefix('!') {
            Some(rest) => (false, rest),
            None => (true, item),
        };
        let Some((name, size)) = item.split_once('=') else {
            continue;
        };
        let Some((w, h)) = size.trim().split_once(['x', 'X']) else {
            continue;
        };
        let (Ok(w), Ok(h)) = (w.trim().parse::<i32>(), h.trim().parse::<i32>()) else {
            continue;
        };
        if name.trim().is_empty() || w < 0 || h < 0 || w > 10000 || h > 10000 {
            continue;
        }
        out.push(SizePreset {
            name: name.trim().to_string(),
            width: w,
            height: h,
            enabled,
        });
    }
    out
}

impl PreviewOptions {
    /// The options kept in the settings (`get` reads a key); what is not
    /// there is the default.
    pub fn from_settings(get: impl Fn(&str) -> Option<String>) -> Self {
        let mut o = PreviewOptions::default();
        if let Some(p) = get(SETTING_PRESETS)
            .map(|t| parse_presets(&t))
            .filter(|p| !p.is_empty())
        {
            o.presets = p;
        }
        if let Some(s) = get(SETTING_SCALES) {
            o.scales = SCALES
                .iter()
                .copied()
                .filter(|v| {
                    s.split(',')
                        .any(|x| x.trim().parse::<i32>().ok() == Some(*v))
                })
                .collect();
        }
        if let Some(t) = get(SETTING_THEMES) {
            o.themes = [Theme::Light, Theme::Dark]
                .into_iter()
                .filter(|th| t.split(',').any(|x| Theme::parse(x) == Some(*th)))
                .collect();
        }
        o
    }
    /// The settings values: `(key, value)`.
    pub fn to_settings(&self) -> Vec<(&'static str, String)> {
        vec![
            (SETTING_PRESETS, format_presets(&self.presets)),
            (
                SETTING_SCALES,
                self.scales
                    .iter()
                    .map(i32::to_string)
                    .collect::<Vec<_>>()
                    .join(","),
            ),
            (
                SETTING_THEMES,
                self.themes
                    .iter()
                    .map(|t| t.key())
                    .collect::<Vec<_>>()
                    .join(","),
            ),
        ]
    }
    /// The configurations to show, sizes first, then DPIs, then themes.
    pub fn configs(&self) -> Vec<PreviewConfig> {
        let mut out = Vec::new();
        for p in self.presets.iter().filter(|p| p.enabled) {
            for s in SCALES.iter().filter(|s| self.scales.contains(s)) {
                for t in [Theme::Light, Theme::Dark]
                    .into_iter()
                    .filter(|t| self.themes.contains(t))
                {
                    out.push(PreviewConfig {
                        scale: *s,
                        theme: t,
                        preset: p.clone(),
                    });
                }
            }
        }
        out
    }
}

/// One tile: a DPI, a theme and a size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewConfig {
    /// The DPI as a percentage of 96.
    pub scale: i32,
    pub theme: Theme,
    pub preset: SizePreset,
}

impl PreviewConfig {
    pub fn new(scale: i32, theme: Theme, preset: SizePreset) -> Self {
        PreviewConfig {
            scale,
            theme,
            preset,
        }
    }
    pub fn dpi(&self) -> i32 {
        ccl::dpi::mul_div(96, self.scale, 100)
    }
    /// `200% · Dark · Narrow 480 × 640`.
    pub fn label(&self, designed: Size) -> String {
        let s = self.preset.size_for(designed);
        format!(
            "{}% \u{00B7} {} \u{00B7} {} {} \u{00D7} {}",
            self.scale,
            self.theme.caption(),
            self.preset.name,
            s.cx,
            s.cy
        )
    }
    /// A key for caches.
    pub fn key(&self) -> String {
        format!(
            "{}/{}/{}x{}",
            self.scale,
            self.theme.key(),
            self.preset.width,
            self.preset.height
        )
    }
}

// ---------------------------------------------------------------------------
// Problems
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProblemKind {
    /// Text wider than its control.
    Clipped,
    /// Two controls overlap that did not at the designed size.
    Overlap,
    /// A control (partly) outside its parent that was inside.
    OffForm,
    /// A control squeezed to (almost) nothing.
    Squeezed,
    /// Text too close in color to its background.
    LowContrast,
}

impl ProblemKind {
    pub fn caption(self) -> &'static str {
        match self {
            ProblemKind::Clipped => "Text clipped",
            ProblemKind::Overlap => "Overlap",
            ProblemKind::OffForm => "Outside its parent",
            ProblemKind::Squeezed => "Squeezed",
            ProblemKind::LowContrast => "Low contrast",
        }
    }
}

/// A problem a configuration shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub kind: ProblemKind,
    /// The control's name (what the designer selects).
    pub control: String,
    /// Where, in the form's client coordinates at the configuration's
    /// size (logical pixels).
    pub rect: Rect,
    pub message: String,
}

// ---------------------------------------------------------------------------
// The widgetset of the off-screen application
// ---------------------------------------------------------------------------

/// A widgetset that makes no windows: it measures text with the fonts of
/// the DPI being previewed (GDI on Windows), so `AutoSize` and the
/// clipping check see what a program on such a monitor sees.
struct PreviewWidgetset {
    #[cfg(windows)]
    metrics: Vec<(i32, ccl::widgetsets::win32::canvas::GdiMetrics)>,
    #[cfg(not(windows))]
    metrics: Vec<(i32, MonospaceMetrics)>,
    dpi: i32,
    next_handle: u64,
}

impl PreviewWidgetset {
    fn new() -> Self {
        let mut w = PreviewWidgetset {
            metrics: Vec::new(),
            dpi: 96,
            next_handle: 1,
        };
        w.set_dpi(96);
        w
    }
    fn set_dpi(&mut self, dpi: i32) {
        self.dpi = dpi;
        if !self.metrics.iter().any(|(d, _)| *d == dpi) {
            #[cfg(windows)]
            self.metrics.push((
                dpi,
                ccl::widgetsets::win32::canvas::GdiMetrics::with_dpi(dpi),
            ));
            #[cfg(not(windows))]
            self.metrics.push((
                dpi,
                MonospaceMetrics {
                    cell: Size::new(7, 15),
                },
            ));
        }
    }
}

impl Widgetset for PreviewWidgetset {
    fn name(&self) -> &'static str {
        "preview"
    }
    fn init(&mut self) -> ScreenInfo {
        ScreenInfo {
            width: 3840,
            height: 2160,
            pixels_per_inch: 96,
        }
    }
    fn unattended(&self) -> bool {
        true
    }
    fn poll_events(&mut self, _app: &App, _out: &mut Vec<InputEvent>) {}
    fn wait_event(&mut self, _app: &App, _timeout: Option<std::time::Duration>) {}
    fn create_handle(&mut self, _app: &App, _id: ComponentId) -> NativeHandle {
        self.next_handle += 1;
        NativeHandle(self.next_handle)
    }
    fn destroy_handle(&mut self, _app: &App, _id: ComponentId, _handle: NativeHandle) {}
    fn sync_control(&mut self, _app: &App, _id: ComponentId, _dirty: Dirty) {}
    fn metrics(&self) -> &dyn TextMetrics {
        let i = self
            .metrics
            .iter()
            .position(|(d, _)| *d == self.dpi)
            .unwrap_or(0);
        &self.metrics[i].1
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

// ---------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------

/// The widest picture kept for a tile (device pixels).
pub const THUMB_MAX: i32 = 640;

/// A configuration's picture and problems.
#[derive(Clone, Debug)]
pub struct Rendering {
    /// The picture, at most [`THUMB_MAX`] pixels wide.
    pub image: Image,
    /// The form's client size at the configuration (logical pixels).
    pub size: Size,
    pub problems: Vec<Problem>,
}

/// Where a control is at some size: its parent's name, its rectangle in
/// the form's client coordinates and its parent's client area there.
#[derive(Clone, Debug, PartialEq)]
struct Placed {
    name: String,
    parent: String,
    rect: Rect,
    parent_client: Rect,
}

thread_local! {
    /// The palettes of the styles previews paint with, made once per
    /// style (and again when the style changed).
    static PALETTES: RefCell<HashMap<String, &'static Palette>> = RefCell::new(HashMap::new());
}

fn leaked_palette(name: &str, p: &Palette) -> &'static Palette {
    PALETTES.with(|m| {
        let mut m = m.borrow_mut();
        match m.get(name) {
            Some(old) if **old == *p => old,
            _ => {
                let leaked: &'static Palette = Box::leak(Box::new(p.clone()));
                m.insert(name.to_string(), leaked);
                leaked
            }
        }
    })
}

/// The palette `theme` paints with for a project whose application style
/// is `project_style` (`Native`, `System` or a style's name); `None`: the
/// platform's colors.
pub fn theme_palette(theme: Theme, project_style: &str) -> Option<&'static Palette> {
    let own = StyleManager::style(project_style).filter(|s| !s.palette().is_empty());
    match theme {
        Theme::Light => own
            .filter(|s| !s.dark)
            .map(|s| leaked_palette(&s.name, s.palette())),
        Theme::Dark => {
            if let Some(s) = own.filter(|s| s.dark) {
                return Some(leaked_palette(&s.name, s.palette()));
            }
            let pick = |n: &str| StyleManager::style(n).filter(|s| s.dark);
            let dark = pick("Windows11 Dark")
                .or_else(|| pick("Adwaita Dark"))
                .or_else(|| {
                    ccl::styles::bundled::register_all();
                    pick("Windows11 Dark")
                })?;
            Some(leaked_palette(&dark.name, dark.palette()))
        }
    }
}

/// Makes the pictures: an application of its own (no windows) that loads
/// the form's text for each configuration.
pub struct PreviewRenderer {
    app: App,
    /// The layout at the designed size, by the text's hash.
    baseline: Option<(u64, Size, Vec<Placed>)>,
    /// The project's application style (see [`theme_palette`]).
    pub project_style: String,
}

/// A hash of `.rfm` text (cache keys).
pub fn text_hash(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

impl PreviewRenderer {
    /// A renderer that knows the classes of `classes` (the IDE's, with
    /// its packages' stand-ins).
    pub fn new(classes: &ClassRegistry) -> Self {
        let mut app = App::lean(Box::new(PreviewWidgetset::new()));
        app.classes = classes.clone();
        PreviewRenderer {
            app,
            baseline: None,
            project_style: ccl::styles::NATIVE.to_string(),
        }
    }

    fn set_dpi(&mut self, dpi: i32) {
        if let Some(ws) = self
            .app
            .widgetset_mut()
            .as_any_mut()
            .downcast_mut::<PreviewWidgetset>()
        {
            ws.set_dpi(dpi);
        }
    }

    /// Loads `text` at `dpi` and lays it out at `size` (`None`: as
    /// designed): the form and its designed size.
    fn load(
        &mut self,
        text: &str,
        dpi: i32,
        size: Option<Size>,
    ) -> Result<(ComponentId, Size), String> {
        self.set_dpi(dpi);
        // Whatever an earlier picture left.
        let forms: Vec<ComponentId> = self
            .app
            .registry
            .ids()
            .into_iter()
            .filter(|id| {
                self.app
                    .get_dyn(*id)
                    .is_some_and(|c| c.base().owner().is_none())
            })
            .collect();
        for f in forms {
            self.app.destroy(f);
        }
        self.app.sync();
        let report = ccl::rfm::load(&mut self.app, text).map_err(|e| e.to_string())?;
        let root = report.root.ok_or("the text has no form")?;
        if self.app.control(root).is_none() {
            return Err("a data module has no picture".into());
        }
        prepare(&mut self.app, root);
        let designed = self
            .app
            .control(root)
            .map(|c| Size::new(c.ctl().width(), c.ctl().height()))
            .unwrap_or_default();
        let s = size.unwrap_or(designed);
        if let Some(c) = self.app.control_mut(root) {
            c.ctl_mut().set_bounds(0, 0, s.cx.max(1), s.cy.max(1));
        }
        self.app.show_form(root);
        for id in std::iter::once(root).chain(self.app.descendants(root)) {
            if let Some(c) = self.app.control_mut(id) {
                c.ctl_mut().mark_dirty(
                    Dirty::BOUNDS | Dirty::FONT | Dirty::CONTENT | Dirty::LAYOUT | Dirty::PAINT,
                );
            }
        }
        self.app.sync();
        // No control shows the focus (a selected edit, a focus rectangle):
        // the picture is of the form, not of a moment of using it.
        if let Some(f) = self.app.screen.focused.take() {
            self.app.dispatch(f, Message::KillFocus);
        }
        self.app.sync();
        Ok((root, designed))
    }

    /// The layout at the designed size (what the other sizes are compared
    /// with), made once per text.
    fn baseline(&mut self, text: &str) -> Result<(Size, Vec<Placed>), String> {
        let h = text_hash(text);
        if let Some((k, s, b)) = &self.baseline
            && *k == h
        {
            return Ok((*s, b.clone()));
        }
        let (root, designed) = self.load(text, 96, None)?;
        let placed = placements(&self.app, root);
        self.baseline = Some((h, designed, placed.clone()));
        Ok((designed, placed))
    }

    /// The size the form in `text` is designed at.
    pub fn designed_size(&mut self, text: &str) -> Result<Size, String> {
        self.baseline(text).map(|b| b.0)
    }

    /// The picture and problems of `text` in configuration `cfg`.
    pub fn render(&mut self, text: &str, cfg: &PreviewConfig) -> Result<Rendering, String> {
        self.render_with(text, cfg, None)
    }

    /// Like [`render`](Self::render), with the picture about `width`
    /// pixels wide (an enlarged tile): laid out at the configuration's DPI,
    /// painted at the DPI that fills the width (at least the
    /// configuration's).
    pub fn render_zoomed(
        &mut self,
        text: &str,
        cfg: &PreviewConfig,
        width: i32,
    ) -> Result<Rendering, String> {
        self.render_with(text, cfg, Some(width))
    }

    fn render_with(
        &mut self,
        text: &str,
        cfg: &PreviewConfig,
        width: Option<i32>,
    ) -> Result<Rendering, String> {
        let (designed, base) = self.baseline(text)?;
        let size = cfg.preset.size_for(designed);
        let dpi = cfg.dpi();
        let paint_dpi = match width {
            Some(w) => {
                (i64::from(w) * 96 / i64::from(size.cx.max(1))).clamp(i64::from(dpi), 480) as i32
            }
            None => dpi,
        };
        let (root, _) = self.load(text, dpi, Some(size))?;
        let palette = theme_palette(cfg.theme, &self.project_style);
        let app = &self.app;
        let (image, problems) = ccl::styles::with_palette(palette, || {
            let image = paint_form(app, root, size, paint_dpi);
            let mut problems = Vec::new();
            clipped_text(app, root, cfg.scale, &mut problems);
            if !cfg.preset.is_designed() && size != designed {
                layout_problems(app, root, &base, size, &mut problems);
            }
            low_contrast(app, root, cfg.theme, &mut problems);
            (image, problems)
        });
        let image = if width.is_none() && image.width > THUMB_MAX {
            let h = (i64::from(image.height) * i64::from(THUMB_MAX) / i64::from(image.width.max(1)))
                as i32;
            image.scaled_smooth(THUMB_MAX, h.max(1))
        } else {
            image
        };
        Ok(Rendering {
            image,
            size,
            problems,
        })
    }
}

/// Readies a loaded copy for its picture: its non-visual components are
/// "being designed" (bindings and data-aware controls keep the streamed
/// values, as the designer shows them), its datasets stay closed.
pub(crate) fn prepare(app: &mut App, root: ComponentId) {
    for id in app.registry.owned_by(root) {
        let Some(c) = app.get_dyn_mut(id) else {
            continue;
        };
        if c.as_data_set().is_some() {
            let _ = c.set_prop("Active", Value::Bool(false));
        }
        if c.as_control().is_none() {
            c.base_mut().state.include(ComponentStateFlag::Designing);
        }
    }
}

/// Whether `id` and every parent up to `root` are visible.
fn showing(app: &App, root: ComponentId, id: ComponentId) -> bool {
    let mut cur = Some(id);
    for _ in 0..256 {
        let Some(i) = cur else { return true };
        if i == root {
            return true;
        }
        let Some(c) = app.control(i) else {
            return false;
        };
        if !c.ctl().visible() {
            return false;
        }
        cur = c.ctl().parent();
    }
    true
}

fn placements(app: &App, root: ComponentId) -> Vec<Placed> {
    let mut out = Vec::new();
    for id in app.descendants(root) {
        let Some(c) = app.control(id) else { continue };
        if !showing(app, root, id) || c.ctl().name().is_empty() {
            continue;
        }
        let parent = c.ctl().parent().unwrap_or(root);
        let pname = if parent == root {
            String::new()
        } else {
            app.get_dyn(parent)
                .map(|p| p.name().to_string())
                .unwrap_or_default()
        };
        out.push(Placed {
            name: c.ctl().name().to_string(),
            parent: pname,
            rect: super::bounds_in_root(app, root, id),
            parent_client: super::client_in_root(app, root, parent),
        });
    }
    out
}

/// Paints the form at `dpi`: device pixels.
#[cfg(windows)]
fn paint_form(app: &App, root: ComponentId, size: Size, dpi: i32) -> Image {
    use ccl::widgetsets::win32::canvas::{GdiCanvas, GdiMetrics};
    use ccl::widgetsets::win32::ffi::*;
    let metrics = GdiMetrics::with_dpi(dpi);
    let (w, h) = (metrics.dev(size.cx).max(1), metrics.dev(size.cy).max(1));
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        ReleaseDC(std::ptr::null_mut(), screen);
        let info = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: 0,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(
            dc,
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        if bmp.is_null() || bits.is_null() {
            DeleteDC(dc);
            return Image::new(1, 1);
        }
        let old = SelectObject(dc, bmp);
        {
            let mut c = GdiCanvas::new(dc, &metrics);
            paint_tree(app, root, &mut c, Point::default());
        }
        GdiFlush();
        let px = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize);
        let mut img = Image::new(w, h);
        for (i, p) in px.iter().enumerate() {
            img.pixels[i] = 0xFF00_0000 | (p & 0x00FF_FFFF);
        }
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        img
    }
}

/// Paints the form at 96 DPI with CCL's own rasterizer, scaled to `dpi`.
#[cfg(not(windows))]
fn paint_form(app: &App, root: ComponentId, size: Size, dpi: i32) -> Image {
    let mut img = Image::new(size.cx.max(1), size.cy.max(1));
    {
        let mut c = ccl::bitmap::BitmapCanvas::new(&mut img);
        paint_tree(app, root, &mut c, Point::default());
    }
    if dpi > 96 {
        let (w, h) = (
            ccl::dpi::mul_div(img.width, dpi, 96),
            ccl::dpi::mul_div(img.height, dpi, 96),
        );
        img.scaled_smooth(w, h)
    } else {
        img
    }
}

/// Paints control `id` and its visible children at `at`.
fn paint_tree(app: &App, id: ComponentId, c: &mut dyn Canvas, at: Point) {
    let Some(ctl) = app.control(id) else { return };
    let Some(info) = app.paint_info(id) else {
        return;
    };
    let b = Rect::bounds(at.x, at.y, ctl.ctl().width(), ctl.ctl().height());
    let o = c.set_origin(Point::default());
    let outer = c.set_clip(None);
    let clip = outer.map_or(b, |r| r.intersect(&b));
    if clip.is_empty() {
        c.set_clip(outer);
        c.set_origin(o);
        return;
    }
    c.set_clip(Some(clip));
    c.set_origin(at);
    if info.color != Color::NONE {
        c.fill_rect(Rect::new(0, 0, b.width(), b.height()), info.color);
    }
    ctl.paint_with_app(app, c, &info);
    let co = ctl.client_origin();
    for ch in ctl.ctl().children().to_vec() {
        if let Some(cc) = app.control(ch)
            && cc.ctl().visible()
        {
            let cb = cc.ctl().bounds();
            c.set_origin(Point::default());
            c.set_clip(Some(clip));
            paint_tree(
                app,
                ch,
                c,
                Point::new(at.x + co.x + cb.left, at.y + co.y + cb.top),
            );
        }
    }
    c.set_origin(Point::default());
    c.set_clip(outer);
    c.set_origin(o);
}

/// A caption as it shows (accelerator ampersands taken out).
fn shown_caption(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(ch) = it.next() {
        if ch == '&' {
            if it.peek() == Some(&'&') {
                out.push('&');
                it.next();
            }
            continue;
        }
        out.push(ch);
    }
    out
}

fn bool_prop(app: &App, id: ComponentId, name: &str) -> Option<bool> {
    app.get_dyn(id)?.get_prop(name).and_then(|v| v.as_bool())
}

/// The room a control of class `class` keeps beside its text (borders,
/// a check box's box, a group box's frame); `None`: its text is not
/// checked.
fn text_padding(app: &App, id: ComponentId, class: &str) -> Option<i32> {
    let auto = bool_prop(app, id, "AutoSize").unwrap_or(false);
    let wrap = bool_prop(app, id, "WordWrap").unwrap_or(false);
    match class {
        "Label" | "StaticText" | "LinkLabel" if !auto && !wrap => Some(0),
        "Button" | "BitBtn" | "ToggleBox" if !wrap => Some(12),
        "SpeedButton" => Some(6),
        "CheckBox" | "RadioButton" if !auto && !wrap => Some(20),
        "GroupBox" | "RadioGroup" | "CheckGroup" => Some(16),
        _ => None,
    }
}

/// Text wider than its control at the configuration's DPI.
fn clipped_text(app: &App, root: ComponentId, scale: i32, out: &mut Vec<Problem>) {
    let m = app.widgetset().metrics();
    for id in app.descendants(root) {
        let Some(c) = app.control(id) else { continue };
        if !showing(app, root, id) {
            continue;
        }
        let class = ccl::component::modern_class_name(c.class_name());
        let Some(pad) = text_padding(app, id, class) else {
            continue;
        };
        let text = shown_caption(c.ctl().caption());
        if text.trim().is_empty() {
            continue;
        }
        // A glyph beside the text takes room too.
        let glyph = if matches!(class, "BitBtn" | "SpeedButton")
            && app
                .get_dyn(id)
                .and_then(|g| g.get_prop("Glyph"))
                .is_some_and(|v| !matches!(v, Value::Nil) && !v.to_text().is_empty())
        {
            20
        } else {
            0
        };
        let font = app.effective_font(id);
        let need = m.text_width(&text, &font) + pad + glyph;
        let have = c.ctl().width();
        if need > have && have > 0 {
            out.push(Problem {
                kind: ProblemKind::Clipped,
                control: c.ctl().name().to_string(),
                rect: super::bounds_in_root(app, root, id),
                message: format!(
                    "\u{201C}{}\u{201D} needs {need} px but {} is {have} px wide at {scale}%",
                    text.trim(),
                    c.ctl().name()
                ),
            });
        }
    }
}

/// Overlaps, controls outside their parent and squeezed ones at `size`,
/// against the designed layout `base`.
fn layout_problems(
    app: &App,
    root: ComponentId,
    base: &[Placed],
    size: Size,
    out: &mut Vec<Problem>,
) {
    let now = placements(app, root);
    let before = |n: &str| base.iter().find(|p| p.name == n);
    let at = format!("{} \u{00D7} {}", size.cx, size.cy);
    for p in &now {
        let Some(b) = before(&p.name) else { continue };
        if (p.rect.width() <= 2 || p.rect.height() <= 2)
            && b.rect.width() > 2
            && b.rect.height() > 2
        {
            out.push(Problem {
                kind: ProblemKind::Squeezed,
                control: p.name.clone(),
                rect: p.rect,
                message: format!(
                    "{} is squeezed to {} \u{00D7} {} px at {at}",
                    p.name,
                    p.rect.width().max(0),
                    p.rect.height().max(0)
                ),
            });
            continue;
        }
        let inside = |r: Rect, c: Rect| {
            r.left >= c.left && r.top >= c.top && r.right <= c.right && r.bottom <= c.bottom
        };
        if inside(b.rect, b.parent_client) && !inside(p.rect, p.parent_client) {
            let whose = if p.parent.is_empty() {
                "the form".to_string()
            } else {
                p.parent.clone()
            };
            out.push(Problem {
                kind: ProblemKind::OffForm,
                control: p.name.clone(),
                rect: p.rect.intersect(&p.parent_client).or_if_empty(p.rect),
                message: format!("{} goes outside {whose} at {at}", p.name),
            });
        }
    }
    for (i, a) in now.iter().enumerate() {
        for b in &now[i + 1..] {
            if a.parent != b.parent {
                continue;
            }
            let x = a.rect.intersect(&b.rect);
            if x.is_empty() || x.width() * x.height() <= 4 {
                continue;
            }
            let (Some(a0), Some(b0)) = (before(&a.name), before(&b.name)) else {
                continue;
            };
            if !a0.rect.intersect(&b0.rect).is_empty() {
                continue;
            }
            out.push(Problem {
                kind: ProblemKind::Overlap,
                control: b.name.clone(),
                rect: x,
                message: format!("{} overlaps {} at {at}", b.name, a.name),
            });
        }
    }
}

trait RectExt {
    fn or_if_empty(self, other: Rect) -> Rect;
}

impl RectExt for Rect {
    /// `self`, or `other` when `self` is empty.
    fn or_if_empty(self, other: Rect) -> Rect {
        if self.is_empty() { other } else { self }
    }
}

/// WCAG relative luminance of an sRGB color.
fn wcag_luminance((r, g, b): (u8, u8, u8)) -> f64 {
    let lin = |c: u8| {
        let c = f64::from(c) / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

/// The WCAG contrast ratio of two colors (1 to 21), system colors in
/// the current palette.
pub fn contrast_ratio(a: Color, b: Color) -> f64 {
    let (la, lb) = (
        wcag_luminance(a.to_rgb_default()),
        wcag_luminance(b.to_rgb_default()),
    );
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// The color behind control `id`'s text: its own, else its parent's.
fn background(app: &App, root: ComponentId, id: ComponentId, class: &str) -> Color {
    let fielded = matches!(
        class,
        "Edit"
            | "Memo"
            | "ListBox"
            | "ComboBox"
            | "CheckListBox"
            | "TreeView"
            | "ListView"
            | "StringGrid"
            | "DrawGrid"
            | "DBGrid"
            | "MaskEdit"
            | "SpinEdit"
            | "RichEdit"
    );
    let mut cur = Some(id);
    for _ in 0..256 {
        let Some(i) = cur else { break };
        let c = app.effective_color(i);
        match c {
            Color::System(SystemColor::None | SystemColor::Default) => {}
            Color::System(SystemColor::BtnFace) if fielded && i == id => return Color::WINDOW,
            c => return c,
        }
        if i == root {
            break;
        }
        cur = app.control(i).and_then(|c| c.ctl().parent());
    }
    Color::BTN_FACE
}

/// Text too close in color to its background (4.5:1, 3:1 for large
/// text).
fn low_contrast(app: &App, root: ComponentId, theme: Theme, out: &mut Vec<Problem>) {
    for id in app.descendants(root) {
        let Some(c) = app.control(id) else { continue };
        if !showing(app, root, id) {
            continue;
        }
        let class = ccl::component::modern_class_name(c.class_name());
        let has_text = !c.ctl().caption().trim().is_empty() || !c.ctl().text().trim().is_empty();
        if !has_text
            || matches!(class, "Panel" | "Form" | "ScrollBox" | "TabSheet")
                && c.ctl().caption().trim().is_empty()
        {
            continue;
        }
        let font = app.effective_font(id);
        let fg = match font.color {
            Color::System(SystemColor::Default | SystemColor::None) => Color::WINDOW_TEXT,
            c => c,
        };
        let bg = background(app, root, id, class);
        let large = font.size >= 18 || (font.size >= 14 && font.style.contains(FontStyle::Bold));
        let need = if large { 3.0 } else { 4.5 };
        let ratio = contrast_ratio(fg, bg);
        if ratio < need {
            let hex = |c: Color| {
                let (r, g, b) = c.to_rgb_default();
                format!("#{r:02X}{g:02X}{b:02X}")
            };
            out.push(Problem {
                kind: ProblemKind::LowContrast,
                control: c.ctl().name().to_string(),
                rect: super::bounds_in_root(app, root, id),
                message: format!(
                    "{} text {} on {} is {ratio:.1}:1 in {} (needs {need}:1)",
                    c.ctl().name(),
                    hex(fg),
                    hex(bg),
                    theme.caption().to_ascii_lowercase()
                ),
            });
        }
    }
}

// ---------------------------------------------------------------------------
// The view
// ---------------------------------------------------------------------------

/// One tile of [`PreviewView`].
#[derive(Clone, Debug, Default)]
pub struct TileView {
    pub label: String,
    /// The picture (`None`: not made yet).
    pub image: Option<Image>,
    /// The form's size in the picture (logical pixels).
    pub size: Size,
    pub problems: Vec<Problem>,
    /// Why there is no picture.
    pub error: Option<String>,
    /// The picture is of an older version of the form.
    pub stale: bool,
}

/// A click on a tile or on one of its problems.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PreviewHitArgs {
    pub tile: usize,
    pub problem: Option<usize>,
}

/// Where things are in the view.
#[derive(Clone, Debug, Default, PartialEq)]
struct TileBox {
    /// The whole tile (label and picture).
    outer: Rect,
    /// The picture.
    image: Rect,
}

/// The tiles of the Preview pane, or one of them enlarged with its list
/// of problems.  It is as tall as its content (put it in a scroll box).
pub struct PreviewView {
    pub ctl: ControlBase,
    pub tiles: Vec<TileView>,
    /// The tile shown enlarged.
    pub expanded: Option<usize>,
    /// What shows when there are no tiles.
    pub message: String,
    hover: Option<(usize, Option<usize>)>,
    /// A click on a tile's picture (not on a problem): enlarges it.
    pub on_tile: Event<PreviewHitArgs>,
    /// A click on a problem (on the picture or in the list).
    pub on_problem: Event<PreviewHitArgs>,
    /// The enlarged tile went back to all tiles.
    pub on_back: Event<()>,
}

impl Default for PreviewView {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(300, 300);
        ctl.tab_stop = true;
        ctl.color = Color::BTN_FACE;
        PreviewView {
            ctl,
            tiles: Vec::new(),
            expanded: None,
            message: String::new(),
            hover: None,
            on_tile: Event::new(),
            on_problem: Event::new(),
            on_back: Event::new(),
        }
    }
}

ccl::impl_component!(PreviewView, class = "PreviewView", control = ctl);

impl ccl::component::Component for PreviewView {}

ccl::published! { impl PreviewView { @base ctl; } }

const PAD: i32 = 10;
const GAP: i32 = 12;
const LABEL_H: i32 = 22;
const MIN_TILE: i32 = 200;
const BACK_H: i32 = 30;
const ROW_H: i32 = 22;

fn tile_aspect(t: &TileView) -> f64 {
    if t.size.cx > 0 && t.size.cy > 0 {
        f64::from(t.size.cy) / f64::from(t.size.cx)
    } else {
        0.75
    }
}

impl PreviewView {
    /// The tiles' places at width `width`.
    fn boxes(&self, width: i32) -> Vec<TileBox> {
        let inner = (width - 2 * PAD).max(60);
        if let Some(e) = self.expanded.filter(|e| *e < self.tiles.len()) {
            let mut v = vec![TileBox::default(); self.tiles.len()];
            let h = ((f64::from(inner) * tile_aspect(&self.tiles[e])) as i32).min(inner * 2);
            let top = BACK_H + PAD;
            v[e] = TileBox {
                outer: Rect::bounds(PAD, top, inner, LABEL_H + h),
                image: Rect::bounds(PAD, top + LABEL_H, inner, h),
            };
            return v;
        }
        let cols = ((inner + GAP) / (MIN_TILE + GAP)).max(1);
        let tw = (inner - (cols - 1) * GAP) / cols;
        let mut out = Vec::with_capacity(self.tiles.len());
        let mut y = PAD;
        for row in self.tiles.chunks(cols as usize) {
            let ih: Vec<i32> = row
                .iter()
                .map(|t| ((f64::from(tw) * tile_aspect(t)) as i32).clamp(40, tw * 2))
                .collect();
            let row_h = ih.iter().copied().max().unwrap_or(0) + LABEL_H;
            for (i, h) in ih.iter().enumerate() {
                let x = PAD + i as i32 * (tw + GAP);
                out.push(TileBox {
                    outer: Rect::bounds(x, y, tw, row_h),
                    image: Rect::bounds(x, y + LABEL_H, tw, *h),
                });
            }
            y += row_h + GAP;
        }
        out
    }

    /// The height the view needs at width `width`.
    pub fn content_height(&self, width: i32) -> i32 {
        let boxes = self.boxes(width);
        let bottom = boxes.iter().map(|b| b.outer.bottom).max().unwrap_or(0);
        let list = self
            .expanded
            .and_then(|e| self.tiles.get(e))
            .map_or(0, |t| PAD + ROW_H * t.problems.len().max(1) as i32 + ROW_H);
        (bottom + list + PAD).max(80)
    }

    /// The tiles (some or all) inside `area` (view coordinates) at the
    /// view's width: what is worth making pictures for.
    pub fn tiles_in(&self, area: Rect) -> Vec<usize> {
        self.boxes(self.ctl.width())
            .iter()
            .enumerate()
            .filter(|(_, b)| !b.outer.is_empty() && !b.outer.intersect(&area).is_empty())
            .map(|(i, _)| i)
            .collect()
    }

    /// Where problem `p` of tile `t` is drawn (view coordinates).
    pub fn problem_rect(&self, t: usize, p: usize) -> Option<Rect> {
        let b = self.boxes(self.ctl.width()).get(t)?.clone();
        let tile = self.tiles.get(t)?;
        let pr = tile.problems.get(p)?;
        Some(map_rect(pr.rect, tile.size, b.image))
    }

    /// The middle of tile `t`'s picture (view coordinates).
    pub fn tile_point(&self, t: usize) -> Option<Point> {
        let b = self.boxes(self.ctl.width()).get(t)?.clone();
        Some(Point::new(
            b.image.left + b.image.width() / 2,
            b.image.top + b.image.height() / 2,
        ))
    }

    /// The row of problem `p` in the enlarged tile's list.
    fn list_row(&self, p: usize) -> Option<Rect> {
        let e = self.expanded?;
        let b = self.boxes(self.ctl.width()).get(e)?.clone();
        Some(Rect::bounds(
            PAD,
            b.outer.bottom + PAD + ROW_H + p as i32 * ROW_H,
            (self.ctl.width() - 2 * PAD).max(10),
            ROW_H,
        ))
    }

    /// What is at `p`: a tile and maybe one of its problems.
    pub fn hit(&self, p: Point) -> Option<(usize, Option<usize>)> {
        let boxes = self.boxes(self.ctl.width());
        if let Some(e) = self.expanded
            && let Some(t) = self.tiles.get(e)
        {
            for i in 0..t.problems.len() {
                if self.list_row(i).is_some_and(|r| r.contains(p)) {
                    return Some((e, Some(i)));
                }
            }
        }
        for (i, b) in boxes.iter().enumerate() {
            if !b.outer.contains(p) {
                continue;
            }
            let t = &self.tiles[i];
            // The smallest problem under the mouse wins.
            let mut best: Option<(usize, i32)> = None;
            for (k, pr) in t.problems.iter().enumerate() {
                let r = map_rect(pr.rect, t.size, b.image).inflate(3, 3);
                if r.contains(p) {
                    let area = r.width() * r.height();
                    if best.is_none_or(|(_, a)| area < a) {
                        best = Some((k, area));
                    }
                }
            }
            return Some((i, best.map(|b| b.0)));
        }
        None
    }

    fn set_hover(&mut self, h: Option<(usize, Option<usize>)>) {
        if h == self.hover {
            return;
        }
        self.hover = h;
        let hint = match h {
            Some((t, Some(p))) => self
                .tiles
                .get(t)
                .and_then(|t| t.problems.get(p))
                .map(|p| format!("{}: {} (click to select it)", p.kind.caption(), p.message)),
            Some((t, None)) if self.expanded.is_none() => self
                .tiles
                .get(t)
                .map(|t| format!("{} (click to enlarge)", t.label)),
            _ => None,
        };
        self.ctl.set_hint(hint.unwrap_or_default());
        self.ctl.set_show_hint(true);
        self.ctl.invalidate();
    }

    /// Enlarges tile `t` (`None`: back to all tiles).
    pub fn set_expanded(&mut self, t: Option<usize>) {
        self.expanded = t.filter(|t| *t < self.tiles.len());
        self.hover = None;
        self.ctl.invalidate();
    }
}

/// `text` cut to `width` with an ellipsis.
fn ellipsize(m: &dyn TextMetrics, text: &str, width: i32, font: &Font) -> String {
    if m.text_width(text, font) <= width {
        return text.to_string();
    }
    let dots = "\u{2026}";
    let cut = fit_text(m, text, (width - m.text_width(dots, font)).max(0), font);
    format!("{}{dots}", cut.trim_end())
}

/// `r` (form coordinates of a form of size `size`) in `into`.
fn map_rect(r: Rect, size: Size, into: Rect) -> Rect {
    if size.cx <= 0 || size.cy <= 0 {
        return Rect::default();
    }
    let sx = f64::from(into.width()) / f64::from(size.cx);
    let sy = f64::from(into.height()) / f64::from(size.cy);
    let x = |v: i32| into.left + (f64::from(v) * sx).round() as i32;
    let y = |v: i32| into.top + (f64::from(v) * sy).round() as i32;
    let out = Rect::new(x(r.left), y(r.top), x(r.right), y(r.bottom));
    // Keep tiny problems visible.
    if out.width() < 4 || out.height() < 4 {
        out.inflate(2, 2)
    } else {
        out
    }
}

/// The color of a kind of problem.
fn problem_color(k: ProblemKind) -> Color {
    match k {
        ProblemKind::LowContrast => Color::Rgb(176, 96, 236),
        ProblemKind::Clipped => Color::Rgb(232, 120, 24),
        _ => Color::Rgb(220, 50, 50),
    }
}

impl Control for PreviewView {
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        key == VirtualKey::ESCAPE && self.expanded.is_some()
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        ccl::fire!(self.ctl.on_key_down, app, self, args);
        if args.key == Some(VirtualKey::ESCAPE) && self.expanded.is_some() {
            args.key = None;
            self.set_expanded(None);
            ccl::fire!(self.on_back, app, self, &mut ());
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        ccl::fire!(self.ctl.on_mouse_move, app, self, args);
        let h = self.hit(Point::new(args.x, args.y));
        self.set_hover(h);
    }
    fn mouse_leave(&mut self, app: &mut App) {
        ccl::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        self.set_hover(None);
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        ccl::fire!(self.ctl.on_mouse_down, app, self, args);
        app.set_focus(self.ctl.base.id());
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        ccl::fire!(self.ctl.on_mouse_up, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        let p = Point::new(args.x, args.y);
        if self.expanded.is_some() && p.y < BACK_H {
            self.set_expanded(None);
            ccl::fire!(self.on_back, app, self, &mut ());
            return;
        }
        match self.hit(p) {
            Some((t, Some(pr))) => {
                let mut a = PreviewHitArgs {
                    tile: t,
                    problem: Some(pr),
                };
                ccl::fire!(self.on_problem, app, self, &mut a);
            }
            Some((t, None)) => {
                if self.expanded == Some(t) {
                    return;
                }
                self.set_expanded(Some(t));
                let mut a = PreviewHitArgs {
                    tile: t,
                    problem: None,
                };
                ccl::fire!(self.on_tile, app, self, &mut a);
            }
            None => {}
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let w = self.ctl.width();
        c.fill_rect(Rect::new(0, 0, w, self.ctl.height()), info.color);
        let font = info.font.clone();
        let small = Font {
            size: 8,
            ..font.clone()
        };
        let mut bold = font.clone();
        bold.style.include(FontStyle::Bold);
        let muted = Color::GRAY_TEXT;
        let accent = Color::HIGHLIGHT;
        if self.tiles.is_empty() {
            let r = Rect::bounds(PAD, PAD, (w - 2 * PAD).max(10), 60);
            c.text_rect(
                r,
                &self.message,
                &font,
                muted,
                Alignment::Center,
                TextLayout::Center,
            );
            return;
        }
        let visible = c.visible_rect();
        let boxes = self.boxes(w);
        if let Some(e) = self.expanded {
            // The bar back to all tiles.
            let bar = Rect::new(0, 0, w, BACK_H);
            c.fill_rect(bar, Color::WINDOW);
            c.fill_rect(
                Rect::new(0, BACK_H - 1, w, BACK_H),
                Color::System(SystemColor::BtnShadow),
            );
            let back = "\u{2190}  All previews";
            c.text_out(
                Point::new(PAD, (BACK_H - c.text_height(&font)) / 2),
                back,
                &font,
                accent,
            );
            let hint = "Esc";
            let hw = c.text_width(hint, &small);
            c.text_out(
                Point::new(w - PAD - hw, (BACK_H - c.text_height(&small)) / 2),
                hint,
                &small,
                muted,
            );
            let _ = e;
        }
        for (i, (t, b)) in self.tiles.iter().zip(boxes.iter()).enumerate() {
            if b.outer.is_empty()
                || visible.is_some_and(|v| v.intersect(&b.outer.inflate(4, 4)).is_empty())
            {
                continue;
            }
            let hovered = self.hover.is_some_and(|h| h.0 == i);
            // The label and the problem count.
            let count = t.problems.len();
            let badge = if t.image.is_none() && t.error.is_none() {
                String::new()
            } else if t.error.is_some() {
                "!".to_string()
            } else if count == 0 {
                "\u{2713}".to_string()
            } else {
                count.to_string()
            };
            let bw = if badge.is_empty() {
                0
            } else {
                (c.text_width(&badge, &small) + 12).max(20)
            };
            let label_font = if self.expanded.is_some() {
                &bold
            } else {
                &font
            };
            let label = ellipsize(
                &*c,
                &t.label,
                (b.outer.width() - bw - 6).max(10),
                label_font,
            );
            c.text_out(
                Point::new(
                    b.outer.left,
                    b.outer.top + (LABEL_H - 4 - c.text_height(label_font)) / 2,
                ),
                &label,
                label_font,
                Color::BTN_TEXT,
            );
            if bw > 0 {
                let bg = if t.error.is_some() || count > 0 {
                    if t.problems
                        .iter()
                        .all(|p| p.kind == ProblemKind::LowContrast)
                        && t.error.is_none()
                    {
                        problem_color(ProblemKind::LowContrast)
                    } else {
                        Color::Rgb(214, 64, 52)
                    }
                } else {
                    Color::Rgb(46, 160, 67)
                };
                let r = Rect::bounds(b.outer.right - bw, b.outer.top + 2, bw, LABEL_H - 8);
                let old = c.set_antialias(true);
                let rad = f64::from(r.height()) / 2.0;
                c.fill_path(
                    &[round_rect_path(
                        f64::from(r.left),
                        f64::from(r.top),
                        f64::from(r.right),
                        f64::from(r.bottom),
                        rad,
                        rad,
                    )],
                    bg,
                    FillRule::NonZero,
                );
                c.set_antialias(old);
                c.text_rect(
                    r,
                    &badge,
                    &small,
                    Color::WHITE,
                    Alignment::Center,
                    TextLayout::Center,
                );
            }
            // The picture.
            let ir = b.image;
            c.fill_rect(
                ir.offset(2, 2),
                blend_colors(info.color, Color::Rgb(0, 0, 0), 0.18),
            );
            match &t.image {
                Some(img) => {
                    c.draw_image_ex(
                        ir,
                        img,
                        Rect::new(0, 0, img.width, img.height),
                        if t.stale { 150 } else { 255 },
                        ImageFilter::Box,
                    );
                }
                None => {
                    c.fill_rect(ir, Color::WINDOW);
                    let text = t
                        .error
                        .clone()
                        .unwrap_or_else(|| "Rendering\u{2026}".into());
                    c.text_rect(
                        ir.inflate(-6, -6),
                        &text,
                        &small,
                        muted,
                        Alignment::Center,
                        TextLayout::Center,
                    );
                }
            }
            c.frame_rect(
                ir,
                if hovered && self.expanded.is_none() {
                    accent
                } else {
                    Color::System(SystemColor::BtnShadow)
                },
            );
            if hovered && self.expanded.is_none() {
                c.frame_rect(ir.inflate(1, 1), accent);
            }
            // The problems.
            if t.image.is_some() {
                for (k, p) in t.problems.iter().enumerate() {
                    let r = map_rect(p.rect, t.size, ir).intersect(&ir.inflate(2, 2));
                    if r.is_empty() {
                        continue;
                    }
                    let col = problem_color(p.kind);
                    let hot = self.hover == Some((i, Some(k)));
                    c.frame_rect(r, col);
                    c.frame_rect(r.inflate(1, 1), col);
                    if hot {
                        c.frame_rect(r.inflate(2, 2), col);
                    }
                }
            }
        }
        // The enlarged tile's problems, one per row.
        if let Some(e) = self.expanded
            && let (Some(t), Some(b)) = (self.tiles.get(e), boxes.get(e))
        {
            let top = b.outer.bottom + PAD;
            let head = if t.problems.is_empty() {
                "No problems in this configuration".to_string()
            } else {
                format!(
                    "{} problem{} \u{00B7} click one to select its control",
                    t.problems.len(),
                    if t.problems.len() == 1 { "" } else { "s" }
                )
            };
            c.text_out(
                Point::new(PAD, top + (ROW_H - c.text_height(&bold)) / 2),
                &head,
                &bold,
                Color::BTN_TEXT,
            );
            for (k, p) in t.problems.iter().enumerate() {
                let Some(r) = self.list_row(k) else { continue };
                if self.hover == Some((e, Some(k))) {
                    c.fill_rect(r, blend_colors(Color::HIGHLIGHT, info.color, 0.82));
                }
                let col = problem_color(p.kind);
                let old = c.set_antialias(true);
                c.fill_ellipse(Rect::bounds(r.left + 4, r.top + (ROW_H - 8) / 2, 8, 8), col);
                c.set_antialias(old);
                let kind = format!("{}:", p.kind.caption());
                let kw = c.text_width(&kind, &bold);
                c.text_out(
                    Point::new(r.left + 18, r.top + (ROW_H - c.text_height(&bold)) / 2),
                    &kind,
                    &bold,
                    Color::BTN_TEXT,
                );
                let msg = ellipsize(&*c, &p.message, (r.width() - 24 - kw).max(10), &font);
                c.text_out(
                    Point::new(r.left + 22 + kw, r.top + (ROW_H - c.text_height(&font)) / 2),
                    &msg,
                    &font,
                    Color::BTN_TEXT,
                );
            }
        }
    }
}
