//! [`StyleManager`] (`TStyleManager`): the registered styles, the active
//! one, the system style, high contrast and `OnStyleChanged`.

use std::cell::RefCell;
use std::rc::Rc;

use super::style::{Style, StyleElement, StyleElements, all_elements, element_of};
use super::{Palette, set_current_palette};
use crate::app::App;
use crate::component::ComponentId;
use crate::types::{Color, EnumValue, SystemColor};

/// The style that follows the desktop: the platform's colors while it is
/// light, a dark style (`Windows11 Dark` / `Adwaita Dark` when registered,
/// else a built-in one) while it is dark.
pub const SYSTEM: &str = "System";
/// The platform's own colors, unstyled (VCL's `Windows` style): the
/// default.
pub const NATIVE: &str = "Native";
/// The name of the style used while the desktop is in high contrast mode
/// (made from the system's high contrast colors).
pub const HIGH_CONTRAST: &str = "High Contrast";

/// `OnStyleChanged` arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct StyleChangedArgs {
    /// The style asked for (`System`, `Windows11 Dark`, `Native`...).
    pub name: String,
    /// The style in effect (`Native` for the platform's colors; `High
    /// Contrast` in high contrast mode).
    pub effective: String,
    /// Whether the colors in effect are dark.
    pub dark: bool,
    /// Whether the desktop's high contrast mode is on (and followed).
    pub high_contrast: bool,
}

type Handler = Box<dyn FnMut(&mut App, &StyleChangedArgs)>;

/// A palette the paint hook picked (leaked) and what it was picked for.
struct Picked {
    style_name: String,
    class: &'static str,
    elements: u32,
    palette: Option<&'static Palette>,
}

struct Manager {
    styles: Vec<Rc<Style>>,
    chosen: String,
    effective: Option<Rc<Style>>,
    high_contrast: bool,
    follow_high_contrast: bool,
    handlers: Vec<Handler>,
    /// The palettes the paint hook picked, by (`StyleName` in effect,
    /// class, elements): what a name resolves to changes only when a style
    /// is registered or [`StyleManager::refresh`] runs, which empty it.
    cache: Vec<Picked>,
    /// Whether some control has a `StyleName`/`StyleElements` of its own.
    per_control: bool,
    /// The last native (title bar, common controls) mode applied.
    native_dark: Option<bool>,
    /// The palette of the style in effect.
    base: Option<Option<&'static Palette>>,
    /// Every palette made to live for good (see [`leak`]).
    leaked: Vec<&'static Palette>,
}

thread_local! {
    static BUILTIN_DARK: Rc<Style> = Rc::new(builtin_dark());
    static MGR: RefCell<Manager> = RefCell::new(Manager {
        styles: Vec::new(),
        chosen: NATIVE.to_string(),
        effective: None,
        high_contrast: false,
        follow_high_contrast: true,
        handlers: Vec::new(),
        cache: Vec::new(),
        per_control: false,
        native_dark: None,
        base: None,
        leaked: Vec::new(),
    });
}

/// `TStyleManager`: associated functions over the UI thread's styles.
/// [`App::set_style`] and friends call them.
pub struct StyleManager;

impl StyleManager {
    /// Registers `style` (replacing one of the same name) and returns it.
    pub fn register_style(style: Style) -> Rc<Style> {
        let st = Rc::new(style);
        MGR.with(|m| {
            let mut m = m.borrow_mut();
            m.styles.retain(|s| !s.name.eq_ignore_ascii_case(&st.name));
            m.styles.push(st.clone());
            // A `StyleName` may name it now (or the style it replaces).
            m.cache.clear();
        });
        st
    }

    /// Reads a `.ccls` file and registers it.
    pub fn register_style_file(path: impl AsRef<std::path::Path>) -> Result<Rc<Style>, String> {
        Ok(Self::register_style(Style::load(path)?))
    }

    /// Whether a style of that name is registered.
    pub fn is_registered(name: &str) -> bool {
        Self::style(name).is_some()
    }

    /// A registered style by name.
    pub fn style(name: &str) -> Option<Rc<Style>> {
        MGR.with(|m| {
            m.borrow()
                .styles
                .iter()
                .find(|s| s.name.eq_ignore_ascii_case(name))
                .cloned()
        })
    }

    /// The names `set_style` takes: `Native`, `System`, then the
    /// registered styles (`TStyleManager.StyleNames`).
    pub fn styles() -> Vec<String> {
        let mut v = vec![NATIVE.to_string(), SYSTEM.to_string()];
        MGR.with(|m| v.extend(m.borrow().styles.iter().map(|s| s.name.clone())));
        v
    }

    /// The style asked for (`Native` until one is set).
    pub fn active_style_name() -> String {
        MGR.with(|m| m.borrow().chosen.clone())
    }

    /// The style in effect (`None`: the platform's colors).
    pub fn active_style() -> Option<Rc<Style>> {
        MGR.with(|m| m.borrow().effective.clone())
    }

    /// Whether the colors in effect are dark.
    pub fn is_dark() -> bool {
        MGR.with(|m| m.borrow().effective.as_ref().is_some_and(|s| s.dark))
    }

    /// Whether high contrast colors are in effect.
    pub fn high_contrast_active() -> bool {
        MGR.with(|m| m.borrow().high_contrast)
    }

    /// A named color of the style in effect (`Accent`), else `fallback`.
    pub fn named_color(name: &str, fallback: Color) -> Color {
        MGR.with(|m| {
            m.borrow()
                .effective
                .as_ref()
                .and_then(|s| s.named_color(name))
        })
        .unwrap_or(fallback)
    }

    /// A design value of the style in effect (`CornerRadius`, see
    /// [`DESIGN_KEYS`](super::DESIGN_KEYS)), `None` when it sets none.
    pub fn design_value(name: &str) -> Option<String> {
        MGR.with(|m| {
            m.borrow()
                .effective
                .as_ref()
                .and_then(|s| s.design_value(name).map(str::to_string))
        })
    }

    /// [`design_value`](Self::design_value) as a number, else `fallback`.
    pub fn design_int(name: &str, fallback: i32) -> i32 {
        Self::design_value(name)
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(fallback)
    }

    /// `TStyleManager.SetStyle`: makes `name` the active style (`System`,
    /// `Native` or a registered style); every form repaints and
    /// `OnStyleChanged` fires.  `false` (and nothing changes) for an
    /// unknown name.
    pub fn set_style(app: &mut App, name: &str) -> bool {
        let known = name.eq_ignore_ascii_case(SYSTEM)
            || name.eq_ignore_ascii_case(NATIVE)
            || name.is_empty()
            || Self::is_registered(name);
        if !known {
            return false;
        }
        let name = if name.is_empty() { NATIVE } else { name };
        MGR.with(|m| m.borrow_mut().chosen = name.to_string());
        super::set_setting_hook(Some(setting_hook));
        Self::refresh(app);
        true
    }

    /// Follow the desktop's high contrast mode (the default): while it is
    /// on, its colors replace the active style's.
    pub fn set_follow_high_contrast(app: &mut App, on: bool) {
        MGR.with(|m| m.borrow_mut().follow_high_contrast = on);
        Self::refresh(app);
    }

    /// Adds an `OnStyleChanged` handler: runs after a style switch (or a
    /// change of the desktop's theme the active style follows), once the
    /// palette is in effect.
    pub fn on_style_changed(f: impl FnMut(&mut App, &StyleChangedArgs) + 'static) {
        MGR.with(|m| m.borrow_mut().handlers.push(Box::new(f)));
    }

    /// Removes every `OnStyleChanged` handler.
    pub fn clear_style_changed_handlers() {
        MGR.with(|m| m.borrow_mut().handlers.clear());
    }

    /// The style used for `name` now (resolving `System` against the
    /// desktop): `None` is the platform's colors.
    fn resolve(app: &App, name: &str) -> Option<Rc<Style>> {
        if name.eq_ignore_ascii_case(NATIVE) {
            return None;
        }
        if name.eq_ignore_ascii_case(SYSTEM) {
            if !app.dark_mode() {
                return None;
            }
            let pref = if cfg!(windows) {
                ["Windows11 Dark", "Adwaita Dark"]
            } else {
                ["Adwaita Dark", "Windows11 Dark"]
            };
            return pref
                .iter()
                .find_map(|n| Self::style(n))
                .or_else(|| Some(BUILTIN_DARK.with(Rc::clone)));
        }
        Self::style(name)
    }

    /// Re-evaluates the style in effect (the desktop's light/dark and high
    /// contrast settings) and applies it if it changed.  `OnSettingChange`
    /// calls it.
    pub fn refresh(app: &mut App) {
        let chosen = Self::active_style_name();
        let follow = MGR.with(|m| m.borrow().follow_high_contrast);
        let hc = follow && app.high_contrast();
        crate::visuals::note_high_contrast(hc);
        let style = if hc {
            Some(Rc::new(high_contrast_style(app)))
        } else {
            Self::resolve(app, &chosen)
        };
        let (changed, base) = MGR.with(|m| {
            let mut m = m.borrow_mut();
            let changed = m.high_contrast != hc
                || match (&m.effective, &style) {
                    (None, None) => false,
                    (Some(a), Some(b)) => **a != **b,
                    _ => true,
                };
            // A control's `System` style may follow a desktop change the
            // application's style does not: pick its palettes again.
            m.cache.clear();
            if changed || m.base.is_none() {
                m.high_contrast = hc;
                m.effective = style.clone();
                let base = style
                    .as_ref()
                    .filter(|s| !s.palette.is_empty())
                    .map(|s| leak(&mut m.leaked, &s.palette));
                m.base = Some(base);
            }
            (changed, m.base.flatten())
        });
        super::install_image_adaptation();
        if changed {
            super::clear_adapted_images();
        }
        super::set_base_palette(base);
        update_paint_hook();
        let dark = style.as_ref().is_some_and(|s| s.dark);
        let native_changed = MGR.with(|m| m.borrow_mut().native_dark.replace(dark) != Some(dark));
        if native_changed || changed {
            super::native::apply(app, dark, base);
        }
        if !changed {
            return;
        }
        repaint_all(app);
        let args = StyleChangedArgs {
            name: chosen,
            effective: style
                .as_ref()
                .map_or(NATIVE.to_string(), |s| s.name.clone()),
            dark,
            high_contrast: hc,
        };
        let mut handlers = MGR.with(|m| std::mem::take(&mut m.borrow_mut().handlers));
        for h in &mut handlers {
            h(app, &args);
        }
        MGR.with(|m| {
            let mut m = m.borrow_mut();
            handlers.append(&mut m.handlers);
            m.handlers = handlers;
        });
    }

    /// Called when a control gets a `StyleName`/`StyleElements` of its own.
    pub fn per_control_used() {
        MGR.with(|m| m.borrow_mut().per_control = true);
        // A control's own style may be dark while the application's is not.
        super::install_image_adaptation();
        update_paint_hook();
    }

    /// The palette control `id` paints with (what the paint hook makes
    /// current); `None` is the platform's colors.
    pub fn palette_for(app: &App, id: ComponentId) -> Option<&'static Palette> {
        let c = app.control(id)?;
        let elements = elements_bits(c.ctl().style_elements());
        let class = c.class_name();
        // `StyleName`: the control's, else the nearest container's.
        let mut name = "";
        let mut cur = Some(id);
        for _ in 0..64 {
            let Some(x) = cur.and_then(|i| app.control(i)) else {
                break;
            };
            name = x.ctl().style_name();
            if !name.is_empty() {
                break;
            }
            cur = x.ctl().parent();
        }
        // The paint hook asks for every control on every paint: one look in
        // the cache.
        let hit = MGR.with(|m| {
            let m = m.borrow();
            if m.high_contrast {
                return Some(m.base.flatten());
            }
            m.cache
                .iter()
                .find(|e| {
                    e.class == class
                        && e.elements == elements
                        && e.style_name.eq_ignore_ascii_case(name)
                })
                .map(|e| e.palette)
        });
        if let Some(p) = hit {
            return p;
        }
        let palette = Self::pick_palette(app, name, class, elements);
        MGR.with(|m| {
            m.borrow_mut().cache.push(Picked {
                style_name: name.to_string(),
                class,
                elements,
                palette,
            })
        });
        palette
    }

    /// The palette (leaked) of class `class` with style elements
    /// `elements` (bits of [`StyleElement::ALL`]) in style `name` (empty or
    /// unknown: the style in effect).
    #[inline(never)]
    fn pick_palette(app: &App, name: &str, class: &str, elements: u32) -> Option<&'static Palette> {
        let known = Self::is_registered(name)
            || name.eq_ignore_ascii_case(NATIVE)
            || name.eq_ignore_ascii_case(SYSTEM);
        let style = if known {
            Self::resolve(app, name)
        } else {
            Self::active_style()
        }?;
        let mut p = style.palette.clone();
        if let Some(cp) = style.class_palette(class) {
            p.overlay(cp);
        }
        let all = elements_bits(all_elements());
        if elements != all {
            for s in SystemColor::ALL {
                let bit = StyleElement::ALL
                    .iter()
                    .position(|e| *e == element_of(*s))
                    .map_or(0, |i| 1 << i);
                if elements & bit == 0 {
                    p.set(*s, None);
                }
            }
        }
        (!p.is_empty()).then(|| MGR.with(|m| leak(&mut m.borrow_mut().leaked, &p)))
    }
}

fn elements_bits(e: StyleElements) -> u32 {
    StyleElement::ALL
        .iter()
        .enumerate()
        .filter(|(_, x)| e.contains(**x))
        .map(|(i, _)| 1 << i)
        .sum()
}

/// `p` as a palette that lives for good (paint code keeps pointers to
/// current palettes): one made before if it has the same colors, so
/// switching styles back and forth leaks nothing new.
fn leak(leaked: &mut Vec<&'static Palette>, p: &Palette) -> &'static Palette {
    if let Some(l) = leaked.iter().find(|l| **l == p) {
        return l;
    }
    let l: &'static Palette = Box::leak(Box::new(p.clone()));
    leaked.push(l);
    l
}

/// Installs the paint hook when per-control or per-class palettes are in
/// use (and removes it otherwise).
fn update_paint_hook() {
    let need = MGR.with(|m| {
        let m = m.borrow();
        m.per_control || m.effective.as_ref().is_some_and(|s| s.has_class_palettes())
    });
    super::set_paint_hook(if need { Some(paint_hook) } else { None });
}

fn paint_hook(app: &App, id: ComponentId) {
    let mut styled = false;
    let mut cur = Some(id);
    for _ in 0..64 {
        let Some(x) = cur.and_then(|i| app.control(i)) else {
            break;
        };
        if !x.ctl().style_name().is_empty() {
            styled = true;
            break;
        }
        cur = x.ctl().parent();
    }
    super::set_paint_styled(styled);
    set_current_palette(StyleManager::palette_for(app, id));
}

fn setting_hook(app: &mut App, section: &str) {
    if matches!(
        section,
        "Theme" | "HighContrast" | "ImmersiveColorSet" | "Accent"
    ) {
        StyleManager::refresh(app);
    }
}

/// Invalidates every control (native ones repaint and ask their colors
/// again).
fn repaint_all(app: &mut App) {
    for id in app.registry.ids() {
        if app.control(id).is_some() {
            app.invalidate(id);
        }
    }
    app.request_paint();
}

/// The dark palette `System` uses when no dark style is registered
/// (Windows 11's dark colors).
pub fn builtin_dark() -> Style {
    let mut st = Style::new("System Dark", true);
    for (s, v) in DARK {
        st.palette.set(
            *s,
            Some(Color::Rgb((v >> 16) as u8, (v >> 8) as u8, *v as u8)),
        );
    }
    st
}

/// Windows 11's dark palette (also the bundled `Windows11 Dark` style's).
pub(crate) const DARK: &[(SystemColor, u32)] = &[
    (SystemColor::BtnFace, 0x202020),
    (SystemColor::BtnText, 0xFFFFFF),
    (SystemColor::BtnShadow, 0x454545),
    (SystemColor::BtnHighlight, 0x3C3C3C),
    (SystemColor::Window, 0x191919),
    (SystemColor::WindowText, 0xFFFFFF),
    (SystemColor::Highlight, 0x0067C0),
    (SystemColor::HighlightText, 0xFFFFFF),
    (SystemColor::GrayText, 0x8A8A8A),
    (SystemColor::InfoBk, 0x2B2B2B),
    (SystemColor::InfoText, 0xFFFFFF),
    (SystemColor::Form, 0x202020),
    (SystemColor::Menu, 0x2C2C2C),
    (SystemColor::MenuText, 0xFFFFFF),
    (SystemColor::ScrollBar, 0x2B2B2B),
    (SystemColor::Background, 0x000000),
    (SystemColor::ActiveCaption, 0x202020),
    (SystemColor::InactiveCaption, 0x2B2B2B),
    (SystemColor::WindowFrame, 0x3C3C3C),
    (SystemColor::CaptionText, 0xFFFFFF),
    (SystemColor::ActiveBorder, 0x3C3C3C),
    (SystemColor::InactiveBorder, 0x2B2B2B),
    (SystemColor::AppWorkSpace, 0x1C1C1C),
    (SystemColor::InactiveCaptionText, 0x9D9D9D),
    (SystemColor::DkShadow3D, 0x000000),
    (SystemColor::Light3D, 0x2D2D2D),
    (SystemColor::HotLight, 0x60CDFF),
    (SystemColor::GradientActiveCaption, 0x202020),
    (SystemColor::GradientInactiveCaption, 0x2B2B2B),
    (SystemColor::MenuHighlight, 0x3D3D3D),
    (SystemColor::MenuBar, 0x202020),
];

/// The high contrast style: the system's colors where it has them
/// (Windows), else white on black with yellow selection (Windows' High
/// Contrast Black).
pub fn high_contrast_style(app: &App) -> Style {
    let mut st = Style::new(HIGH_CONTRAST, true);
    let sys = super::native::system_colors(app);
    for s in SystemColor::ALL {
        let v = match &sys {
            Some(c) => c[*s as usize],
            None => hc_black(*s),
        };
        st.palette.set(
            *s,
            Some(Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)),
        );
    }
    st.dark = super::luminance(st.palette.get(SystemColor::Window).unwrap_or(Color::BLACK)) < 128;
    st
}

fn hc_black(s: SystemColor) -> u32 {
    use SystemColor as S;
    match s {
        S::Highlight | S::MenuHighlight | S::Accent => 0x1AEBFF,
        S::HighlightText => 0x000000,
        S::GrayText => 0x3FF23F,
        S::HotLight => 0xFFFF00,
        S::BtnText
        | S::WindowText
        | S::MenuText
        | S::InfoText
        | S::CaptionText
        | S::InactiveCaptionText => 0xFFFFFF,
        S::BtnShadow
        | S::BtnHighlight
        | S::WindowFrame
        | S::ActiveBorder
        | S::InactiveBorder
        | S::DkShadow3D
        | S::Light3D => 0xFFFFFF,
        S::ActiveCaption | S::GradientActiveCaption => 0x000000,
        _ => 0x000000,
    }
}

impl App {
    /// `TStyleManager.SetStyle` ([`StyleManager::set_style`]).
    pub fn set_style(&mut self, name: &str) -> bool {
        StyleManager::set_style(self, name)
    }
    /// The style asked for ([`StyleManager::active_style_name`]).
    pub fn active_style_name(&self) -> String {
        StyleManager::active_style_name()
    }
    /// The style in effect ([`StyleManager::active_style`]).
    pub fn active_style(&self) -> Option<Rc<Style>> {
        StyleManager::active_style()
    }
    /// [`StyleManager::styles`].
    pub fn style_names(&self) -> Vec<String> {
        StyleManager::styles()
    }
    /// [`StyleManager::register_style`].
    pub fn register_style(&mut self, style: Style) -> Rc<Style> {
        StyleManager::register_style(style)
    }
    /// [`StyleManager::on_style_changed`].
    pub fn on_style_changed(&mut self, f: impl FnMut(&mut App, &StyleChangedArgs) + 'static) {
        StyleManager::on_style_changed(f)
    }
}

/// The palette of the style in effect.
pub(super) fn base_palette() -> Option<&'static Palette> {
    MGR.with(|m| m.borrow().base.flatten())
}

impl StyleManager {
    /// The palette of the style in effect, for code that paints with the
    /// application's colors inside a control with a `StyleName` of its own
    /// (`None`: the platform's colors).
    pub fn base_palette() -> Option<&'static Palette> {
        base_palette()
    }

    /// Applies the native look (title bars, common controls) again, e.g.
    /// after a container's `StyleName` changed: native controls under it
    /// take its style's light or dark look.
    pub fn reapply_native(app: &mut App) {
        let dark = Self::is_dark();
        super::native::apply(app, dark, base_palette());
    }
}
