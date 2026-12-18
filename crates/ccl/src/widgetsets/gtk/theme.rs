//! W2-S and N4 on GTK: a dark style sets `gtk-application-prefer-dark-theme`
//! (the theme's dark variant draws the native widgets: Adwaita dark) and a
//! CSS provider colors the native widgets (entries, buttons, lists, menus)
//! from the style's palette; and the desktop's theme settings (dark theme,
//! high contrast theme, text scaling).

use std::cell::Cell;
use std::sync::OnceLock;

use super::*;

struct ThemeApi {
    g_object_set: unsafe extern "C" fn(P, *const c_char, ...),
    g_object_get: unsafe extern "C" fn(P, *const c_char, ...),
    gtk_settings_get_default: unsafe extern "C" fn() -> P,
    /// For the theme's selection color (`clAccent`); optional.
    style_context_new: Option<unsafe extern "C" fn() -> P>,
    style_context_set_screen: Option<unsafe extern "C" fn(P, P)>,
    style_context_lookup_color:
        Option<unsafe extern "C" fn(P, *const c_char, *mut GdkRGBA) -> gboolean>,
    _libs: Vec<libloading::Library>,
}

fn tapi() -> Option<&'static ThemeApi> {
    static TAPI: OnceLock<Option<ThemeApi>> = OnceLock::new();
    TAPI.get_or_init(|| {
        let libs = super::runtime::load_libraries().ok()?;
        unsafe fn get<T: Copy>(libs: &[libloading::Library], name: &str) -> Option<T> {
            libs.iter()
                .find_map(|l| unsafe { l.get::<T>(name.as_bytes()) }.ok().map(|s| *s))
        }
        unsafe {
            Some(ThemeApi {
                g_object_set: get(&libs, "g_object_set\0")?,
                g_object_get: get(&libs, "g_object_get\0")?,
                gtk_settings_get_default: get(&libs, "gtk_settings_get_default\0")?,
                style_context_new: get(&libs, "gtk_style_context_new\0"),
                style_context_set_screen: get(&libs, "gtk_style_context_set_screen\0"),
                style_context_lookup_color: get(&libs, "gtk_style_context_lookup_color\0"),
                _libs: libs,
            })
        }
    })
    .as_ref()
}

thread_local! {
    /// The CSS provider of the style's colors (made on first use).
    static PROVIDER: Cell<P> = const { Cell::new(std::ptr::null_mut()) };
}

fn settings() -> Option<(&'static ThemeApi, P)> {
    let t = tapi()?;
    let s = unsafe { (t.gtk_settings_get_default)() };
    (!s.is_null()).then_some((t, s))
}

fn get_bool(name: &str) -> Option<bool> {
    let (t, s) = settings()?;
    let n = cstr(name);
    let mut v: gboolean = 0;
    unsafe {
        (t.g_object_get)(
            s,
            n.as_ptr(),
            &mut v as *mut gboolean,
            std::ptr::null::<c_char>(),
        )
    };
    Some(v != 0)
}

fn get_int(name: &str) -> Option<i32> {
    let (t, s) = settings()?;
    let n = cstr(name);
    let mut v: c_int = 0;
    unsafe {
        (t.g_object_get)(
            s,
            n.as_ptr(),
            &mut v as *mut c_int,
            std::ptr::null::<c_char>(),
        )
    };
    Some(v)
}

/// The GTK theme's name (`Adwaita`, `Adwaita-dark`, `HighContrast`).
fn theme_name() -> Option<String> {
    let (t, s) = settings()?;
    let n = cstr("gtk-theme-name");
    let mut v: *mut c_char = std::ptr::null_mut();
    unsafe {
        (t.g_object_get)(
            s,
            n.as_ptr(),
            &mut v as *mut *mut c_char,
            std::ptr::null::<c_char>(),
        )
    };
    if v.is_null() {
        return None;
    }
    let name = unsafe { std::ffi::CStr::from_ptr(v) }
        .to_string_lossy()
        .into_owned();
    unsafe { (api().g_free)(v as P) };
    Some(name)
}

/// Whether the desktop prefers dark: `GTK_THEME` or the theme name ends in
/// `-dark`/`:dark`, or the dark variant is asked for.
pub(super) fn dark_mode() -> Option<bool> {
    if let Ok(t) = std::env::var("GTK_THEME") {
        return Some(t.to_ascii_lowercase().contains("dark"));
    }
    let name = theme_name()?.to_ascii_lowercase();
    // A GTK 3 theme named like a dark one wins; else the desktop's own setting (GNOME 42+ and
    // KDE do not rename the GTK 3 theme when they turn dark).
    Some(
        name.contains("dark")
            || (cfg!(target_os = "linux") && desktop_prefers_dark().unwrap_or(false)),
    )
}

/// `(<<uint32 1>>,)`, the answer of the `org.freedesktop.appearance` `color-scheme` portal
/// setting: 1 dark, 2 light, 0 no preference.
pub(super) fn parse_portal_scheme(out: &str) -> Option<bool> {
    let digits: String = out
        .rsplit("uint32")
        .next()?
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    match digits.as_str() {
        "1" => Some(true),
        "2" => Some(false),
        _ => None,
    }
}

/// `'prefer-dark'`, the answer of `gsettings get org.gnome.desktop.interface color-scheme`.
pub(super) fn parse_gsettings_scheme(out: &str) -> Option<bool> {
    match out.trim().trim_matches('\'') {
        "prefer-dark" => Some(true),
        "prefer-light" => Some(false),
        _ => None,
    }
}

/// KDE's `kdeglobals`: the color scheme's name says `Dark`, else the window background is dark.
pub(super) fn kdeglobals_dark(text: &str) -> Option<bool> {
    let mut section = "";
    let (mut scheme, mut bg) = (None, None);
    for line in text.lines() {
        let line = line.trim();
        if let Some(sec) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = sec;
        } else if let Some((k, v)) = line.split_once('=') {
            match (section, k.trim()) {
                ("General", "ColorScheme") => scheme = Some(v.trim().to_ascii_lowercase()),
                ("Colors:Window", "BackgroundNormal") => {
                    // Clamped: a hand-edited file's out-of-range number must not overflow below.
                    let c: Vec<u32> = v
                        .split(',')
                        .filter_map(|x| x.trim().parse::<u32>().ok())
                        .map(|x| x.min(255))
                        .collect();
                    if c.len() >= 3 {
                        bg = Some((c[0] * 299 + c[1] * 587 + c[2] * 114) / 1000);
                    }
                }
                _ => {}
            }
        }
    }
    match (scheme, bg) {
        (Some(s), _) if s.contains("dark") => Some(true),
        (_, Some(l)) => Some(l < 128),
        (Some(_), None) => Some(false),
        _ => None,
    }
}

/// The desktop's light/dark preference (Linux): KDE's `kdeglobals`, the settings portal, GNOME's
/// gsettings.  `None` when the desktop says nothing.  Cached for a second (it starts programs).
fn desktop_prefers_dark() -> Option<bool> {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    static CACHE: Mutex<Option<(Instant, Option<bool>)>> = Mutex::new(None);
    // A poisoned cache is just stale data; keep using it rather than giving up on detection.
    if let Some((t, v)) = *CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        && t.elapsed() < Duration::from_secs(1)
    {
        return v;
    }
    let run = |prog: &str, args: &[&str]| {
        std::process::Command::new(prog)
            .args(args)
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
    };
    let kde =
        std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.to_ascii_uppercase().contains("KDE"));
    let from_kde = || {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".config"))
            })?;
        kdeglobals_dark(&std::fs::read_to_string(base.join("kdeglobals")).ok()?)
    };
    let from_portal = || {
        parse_portal_scheme(&run(
            "gdbus",
            &[
                "call",
                "--session",
                "--timeout",
                "1",
                "--dest",
                "org.freedesktop.portal.Desktop",
                "--object-path",
                "/org/freedesktop/portal/desktop",
                "--method",
                "org.freedesktop.portal.Settings.Read",
                "org.freedesktop.appearance",
                "color-scheme",
            ],
        )?)
    };
    let from_gsettings = || {
        parse_gsettings_scheme(&run(
            "gsettings",
            &["get", "org.gnome.desktop.interface", "color-scheme"],
        )?)
    };
    let v = if kde {
        from_kde().or_else(from_portal)
    } else {
        from_portal().or_else(from_gsettings)
    };
    if let Ok(mut c) = CACHE.lock() {
        *c = Some((Instant::now(), v));
    }
    v
}

#[cfg(test)]
mod scheme_tests {
    use super::*;

    #[test]
    fn the_portal_colour_scheme_answer_maps_to_dark_light_or_none() {
        assert_eq!(parse_portal_scheme("(<<uint32 1>>,)\n"), Some(true));
        assert_eq!(parse_portal_scheme("(<<uint32 2>>,)"), Some(false));
        assert_eq!(parse_portal_scheme("(<<uint32 0>>,)"), None);
        assert_eq!(parse_portal_scheme(""), None);
    }

    #[test]
    fn the_gsettings_colour_scheme_maps_to_dark_light_or_none() {
        assert_eq!(parse_gsettings_scheme("'prefer-dark'\n"), Some(true));
        assert_eq!(parse_gsettings_scheme("'prefer-light'"), Some(false));
        assert_eq!(parse_gsettings_scheme("'default'"), None);
    }

    #[test]
    fn kdeglobals() {
        assert_eq!(
            kdeglobals_dark("[General]\nColorScheme=BreezeDark\n"),
            Some(true)
        );
        assert_eq!(
            kdeglobals_dark(
                "[General]\nColorScheme=BreezeLight\n[Colors:Window]\nBackgroundNormal=239,240,241\n"
            ),
            Some(false)
        );
        assert_eq!(
            kdeglobals_dark("[Colors:Window]\nBackgroundNormal=35,38,41\n"),
            Some(true)
        );
        assert_eq!(kdeglobals_dark("[Other]\nx=1\n"), None);
        // Out of range: clamped, no overflow.
        assert_eq!(
            kdeglobals_dark("[Colors:Window]\nBackgroundNormal=4294967295,4294967295,4294967295\n"),
            Some(false)
        );
    }
}

/// Whether a high contrast theme is in use.
pub(super) fn high_contrast() -> Option<bool> {
    let name = std::env::var("GTK_THEME").ok().or_else(theme_name)?;
    Some(name.to_ascii_lowercase().contains("highcontrast"))
}

/// The text scaling factor: `gtk-xft-dpi` over 96 dpi.
pub(super) fn text_scale_factor() -> Option<f64> {
    let dpi = get_int("gtk-xft-dpi")?;
    (dpi > 0).then(|| (f64::from(dpi) / 1024.0 / 96.0).clamp(0.5, 3.0))
}

/// A system metric from GTK's settings (XPLAT-08): the double-click time and distance, the drag
/// threshold and the caret blink time; the others (GTK has no setting for them) stay unknown.
pub(super) fn system_metric(metric: crate::utils::SystemMetric) -> Option<i32> {
    use crate::utils::SystemMetric as M;
    let name = match metric {
        M::DoubleClickTime => "gtk-double-click-time",
        M::DoubleClickWidth => "gtk-double-click-distance",
        M::DragThreshold => "gtk-dnd-drag-threshold",
        M::CaretBlinkTime => "gtk-cursor-blink-time",
        _ => return None,
    };
    get_int(name).filter(|v| *v > 0)
}

/// Whether animations are off (`gtk-enable-animations`).
#[allow(dead_code)]
pub(super) fn animations_off() -> Option<bool> {
    get_bool("gtk-enable-animations").map(|on| !on)
}

/// The theme's accent: its selection color (`theme_selected_bg_color`,
/// which Adwaita and most themes define).
pub(super) fn accent_color() -> Option<Color> {
    let t = tapi()?;
    let (new, set_screen, lookup) = (
        t.style_context_new?,
        t.style_context_set_screen?,
        t.style_context_lookup_color?,
    );
    let api = api();
    unsafe {
        let ctx = new();
        if ctx.is_null() {
            return None;
        }
        set_screen(ctx, (api.gdk_screen_get_default)());
        let mut c = GdkRGBA::default();
        let name = cstr("theme_selected_bg_color");
        let ok = lookup(ctx, name.as_ptr(), &mut c) != 0;
        (api.g_object_unref)(ctx);
        let b = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        ok.then(|| Color::Rgb(b(c.red), b(c.green), b(c.blue)))
    }
}

/// Sets the integer (or enum or flags) property `name` of GObject `obj`.
pub(super) fn set_int_property(obj: P, name: &str, value: c_int) {
    if let Some(t) = tapi() {
        let n = cstr(name);
        unsafe { (t.g_object_set)(obj, n.as_ptr(), value, std::ptr::null::<c_char>()) };
    }
}

/// `gtk-application-prefer-dark-theme` (a form's `TitleBarTheme`).
pub(super) fn prefer_dark(on: bool) {
    if let Some((t, s)) = settings() {
        let n = cstr("gtk-application-prefer-dark-theme");
        unsafe { (t.g_object_set)(s, n.as_ptr(), on as gboolean, std::ptr::null::<c_char>()) };
    }
}

thread_local! {
    /// What `apply` set last: setting the dark preference or loading the
    /// style sheet again makes GTK reload its theme (tens of ms), even when
    /// it is the same, and the IDE applies the same look more than once
    /// while it starts.
    static APPLIED_DARK: Cell<Option<bool>> = const { Cell::new(None) };
    static APPLIED_CSS: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Applies a style: the dark variant of the theme, the palette's colors
/// on the native widgets, and a repaint of every form.
pub(crate) fn apply(app: &App, dark: bool, base: Option<&'static crate::styles::Palette>) {
    if APPLIED_DARK.with(|d| d.get()) != Some(dark)
        && let Some((t, s)) = settings()
    {
        let n = cstr("gtk-application-prefer-dark-theme");
        unsafe { (t.g_object_set)(s, n.as_ptr(), dark as gboolean, std::ptr::null::<c_char>()) };
        APPLIED_DARK.with(|d| d.set(Some(dark)));
    }
    let mut css = base.map(css_for).unwrap_or_default();
    if crate::styles::tokens::chrome() {
        let t = crate::styles::tokens::current();
        css.push_str(&chrome_css(&t));
        set_overlay_scrolling(t.appearance.overlay_scrollbars);
    }
    let api = api();
    let same_css = APPLIED_CSS.with(|c| c.borrow().as_deref() == Some(css.as_str()));
    PROVIDER.with(|p| unsafe {
        if same_css && !p.get().is_null() {
            return;
        }
        APPLIED_CSS.with(|c| *c.borrow_mut() = Some(css.clone()));
        if p.get().is_null() {
            let provider = (api.gtk_css_provider_new)();
            (api.gtk_style_context_add_provider_for_screen)(
                (api.gdk_screen_get_default)(),
                provider,
                GTK_STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
            );
            p.set(provider);
        }
        let c = cstr(&css);
        (api.gtk_css_provider_load_from_data)(p.get(), c.as_ptr(), -1, std::ptr::null_mut());
    });
    for f in app.screen.forms.iter() {
        if let Some(n) = native(*f)
            && !n.outer.is_null()
        {
            unsafe { (api.gtk_widget_queue_draw)(n.outer) };
        }
    }
}

/// CSS giving the native widgets the palette's colors.  Without transitions: the theme's
/// (Adwaita: 200 ms) faded a button's face to the new style while its label, which has none,
/// took the new color at once, so a switch to Dark showed blank white buttons for a moment.
fn css_for(p: &crate::styles::Palette) -> String {
    use crate::types::SystemColor as S;
    let c = |s: S| {
        let v = p.get(s).unwrap_or(Color::System(s));
        crate::styles::hex(v)
    };
    format!(
        ".ccl entry, .ccl textview text, .ccl textview, .ccl spinbutton, .ccl list, .ccl treeview, .ccl-list, .ccl-list viewport, .ccl-list list, .ccl-list row {{ background-color: {win}; color: {wt}; transition: none; }}\n\
         .ccl button, .ccl combobox button {{ background-image: none; background-color: {face}; color: {bt}; border-color: {sh}; transition: none; }}\n\
         .ccl button:hover {{ background-color: {hl3}; }}\n\
         .ccl check, .ccl radio {{ background-color: {win}; border-color: {sh}; color: {wt}; transition: none; }}\n\
         .ccl label, .ccl checkbutton, .ccl radiobutton {{ color: {bt}; }}\n\
         .ccl *:selected, .ccl selection {{ background-color: {hl}; color: {hlt}; transition: none; }}\n\
         .ccl *:disabled {{ color: {gray}; }}\n\
         .ccl entry.dim-label {{ color: {gray}; opacity: 1; }}\n\
         .ccl progressbar trough {{ background-color: {win}; transition: none; }}\n\
         menubar, menu, .menu, menuitem {{ background-color: {menu}; color: {mt}; transition: none; }}\n\
         menuitem:hover {{ background-color: {mh}; }}\n\
         tooltip, tooltip * {{ background-color: {ib}; color: {it}; }}\n",
        win = c(S::Window),
        wt = c(S::WindowText),
        face = c(S::BtnFace),
        bt = c(S::BtnText),
        sh = c(S::BtnShadow),
        hl3 = c(S::BtnHighlight),
        hl = c(S::Highlight),
        hlt = c(S::HighlightText),
        gray = c(S::GrayText),
        menu = c(S::Menu),
        mt = c(S::MenuText),
        mh = c(S::MenuHighlight),
        ib = c(S::InfoBk),
        it = c(S::InfoText),
    )
}

/// `gtk-overlay-scrolling`: thin scroll bars that appear on hover or scroll.
fn set_overlay_scrolling(on: bool) {
    if let Some((t, s)) = settings() {
        let n = cstr("gtk-overlay-scrolling");
        unsafe { (t.g_object_set)(s, n.as_ptr(), on as gboolean, std::ptr::null::<c_char>()) };
    }
}

/// CSS giving the native widgets the design tokens' accent, shape and
/// density (only for programs that opted in: `tokens::set_chrome`).
fn chrome_css(t: &crate::styles::tokens::DesignTokens) -> String {
    use crate::styles::hex;
    let m = &t.metrics;
    let r = t.radius_small;
    let ring = t.focus_ring_width;
    let sb = m.scrollbar;
    let thumb = if t.high_contrast {
        t.text
    } else {
        t.text_muted
    };
    let (sb_rest, sb_hover) = (sb.max(6) - 2, sb + 4);
    let overlay = t.appearance.overlay_scrollbars;
    let font = t.appearance.ui_font_px.map(|px| format!(".ccl label, .ccl entry, .ccl button, .ccl combobox, .ccl spinbutton, .ccl checkbutton, .ccl radiobutton, menuitem {{ font-size: {px}px; }}\n")).unwrap_or_default();
    let mut css = font;
    css.push_str(&format!(
        "button, entry, spinbutton, combobox button {{ border-radius: {r}px; border-style: solid; border-width: 1px; border-color: {bd}; }}\n\
         entry, spinbutton {{ min-height: {ch}px; padding-top: 0; padding-bottom: 0; }}\n\
         button, combobox button {{ min-height: {ch}px; padding: 0 {ph}px; }}\n\
         entry:focus, spinbutton:focus-within, button:focus {{ outline-color: {fr}; outline-style: solid; outline-width: {ring}px; outline-offset: -{ring}px; border-color: {fr}; }}\n\
         button.suggested-action, button.default {{ background-image: none; background-color: {ac}; color: {oa}; border-color: {ac}; }}\n\
         button.suggested-action:hover, button.default:hover {{ background-color: {ah}; }}\n\
         button.suggested-action:active, button.default:active {{ background-color: {ap}; }}\n\
         entry selection, textview selection, *:selected, selection {{ background-color: {ac}; color: {oa}; }}\n\
         check:checked, radio:checked, switch:checked {{ background-image: none; background-color: {ac}; color: {oa}; border-color: {ac}; }}\n\
         progressbar progress {{ background-image: none; background-color: {pg}; border-radius: {r}px; }}\n\
         scale highlight {{ background-image: none; background-color: {ac}; }}\n\
         scale slider {{ background-image: none; background-color: {ac}; border-color: {ac}; }}\n\
         *:link, link {{ color: {at}; }}\n\
         notebook tab {{ min-height: {th}px; padding: 0 {ph}px; }}\n\
         tooltip.background {{ border-radius: {r}px; }}\n\
         menu, .menu {{ border-radius: {r}px; border: 1px solid {bd}; }}\n\
         menuitem {{ min-height: {mih}px; padding: {pv}px 8px; }}\n\
         scrollbar slider {{ background-image: none; border-radius: {rad}px; }}\n",
        r = r,
        ch = m.control_height,
        ph = m.padding_h + 2,
        th = m.panel_tab_height,
        mih = (m.menu_item_height - 2 * m.padding_v).max(12),
        pv = m.padding_v,
        fr = hex(t.focus_ring),
        ring = ring,
        ac = hex(t.accent),
        oa = hex(t.on_accent),
        ah = hex(t.accent_hover),
        ap = hex(t.accent_pressed),
        pg = hex(t.progress),
        at = hex(t.accent_text),
        bd = hex(t.border),
        rad = sb_rest / 2,
    ));
    if overlay {
        css.push_str(&format!(
            "scrollbar {{ background-color: transparent; border: none; }}\n\
             scrollbar trough {{ background-color: transparent; border: none; }}\n\
             scrollbar slider {{ min-width: {w}px; min-height: {w}px; background-color: {th}; }}\n\
             scrollbar.overlay-indicator:not(.hovering) slider {{ min-width: {w}px; min-height: {w}px; }}\n\
             scrollbar.hovering slider, scrollbar slider:hover {{ min-width: {hw}px; min-height: {hw}px; background-color: {ac}; }}\n\
             scrollbar.hovering trough {{ background-color: {sub}; }}\n",
            w = sb_rest,
            hw = sb_hover,
            th = hex(thumb),
            ac = hex(t.accent),
            sub = hex(t.accent_subtle),
        ));
    } else {
        css.push_str(&format!(
            "scrollbar trough {{ background-color: {sub}; }}\n\
             scrollbar slider {{ min-width: {w}px; min-height: {w}px; background-color: {th}; }}\n\
             scrollbar slider:hover {{ background-color: {ac}; }}\n",
            w = sb + 4,
            th = hex(thumb),
            ac = hex(t.accent),
            sub = hex(t.face),
        ));
    }
    css
}

#[cfg(test)]
mod css_tests {
    use super::*;
    use crate::types::SystemColor as S;

    #[test]
    fn every_rule_that_colors_a_native_widget_switches_at_once_without_a_transition() {
        let mut p = crate::styles::Palette::default();
        p.set(S::BtnFace, Some(Color::Rgb(0x2b, 0x2b, 0x2b)));
        p.set(S::BtnText, Some(Color::Rgb(0xee, 0xee, 0xee)));
        let css = css_for(&p);
        for rule in css.lines().filter(|r| r.contains("background-color")) {
            let sel = rule.split('{').next().unwrap_or_default();
            if sel.contains(":hover") || sel.contains("tooltip") {
                continue; // a state of an element whose own rule has none; tooltips open fresh
            }
            assert!(
                rule.contains("transition: none"),
                "a theme's transition would fade this face while its text changes at once: {rule}"
            );
        }
    }
}
