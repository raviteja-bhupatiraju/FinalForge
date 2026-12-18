//! The looks of the terminal widgetset.
//!
//! [`Theme::Textual`], the default, follows Python's Textual framework (its `textual-dark` and `textual-light`
//! themes): surfaces layered by small steps of the background instead of lines everywhere, one primary color, solid
//! buttons with "tall" edges (`▔` lighter above, `▁` darker below), fields and lists edged by thin quarter-cell lines,
//! rounded containers with their caption in the border, a header bar and a footer of key hints, slim scroll bars,
//! `━` bars and `▐X▌` toggles.  [`Theme::Classic`] is the earlier look: box drawing, flat faces, the style's colors.
//!
//! `CCL_TUI_THEME=textual|classic` chooses, as do [`TuiConfig::theme`](super::TuiConfig) and
//! [`TuiWidgetset::set_theme`](super::TuiWidgetset::set_theme).  Dark or light follows the application's style when it
//! has one, else the terminal's background, else Textual's default, dark ([`is_dark`]).
//!
//! The palette works through the style system: while a frame is painted, [`scope`] makes a palette of Textual's
//! colors the current one, so every control (and every color derived from a system color) paints in them; the skins
//! (`skin_textual.rs`) then give the controls their Textual forms.  The colors of a window over the screen are a
//! level up ([`Tx::new`]'s `level`): a dialog is the surface, its fields a step lighter.

use std::cell::Cell;

use super::cell::Rgb;
use crate::styles::Palette;
use crate::types::{Color, SystemColor};

/// The look of the terminal widgetset.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Theme {
    /// Python's Textual (the default).
    #[default]
    Textual,
    /// Box drawing and flat faces in the style's colors.
    Classic,
}

impl Theme {
    pub fn parse(s: &str) -> Option<Theme> {
        match s.trim().to_ascii_lowercase().as_str() {
            "textual" | "default" | "modern" => Some(Theme::Textual),
            "classic" | "plain" => Some(Theme::Classic),
            _ => None,
        }
    }
    /// `CCL_TUI_THEME`, else the default.
    pub fn from_env() -> Theme {
        std::env::var("CCL_TUI_THEME")
            .ok()
            .and_then(|v| Theme::parse(&v))
            .unwrap_or_default()
    }
    pub fn name(self) -> &'static str {
        match self {
            Theme::Textual => "textual",
            Theme::Classic => "classic",
        }
    }
}

/// The colors of the Textual look at one surface level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tx {
    pub dark: bool,
    /// The level's own surface: the screen, or a window's face.
    pub bg: Rgb,
    /// Fields and lists on it.
    pub surface: Rgb,
    /// Buttons, bars, menus: a step above the surface.
    pub panel: Rgb,
    pub primary: Rgb,
    pub secondary: Rgb,
    pub accent: Rgb,
    pub success: Rgb,
    pub warning: Rgb,
    pub error: Rgb,
    pub fg: Rgb,
    /// Quiet text: the foreground some 40 % of the way to the background.
    pub muted: Rgb,
    /// The lines of containers, and the edges of fields at rest.
    pub border: Rgb,
    /// Text on the primary color.
    pub on_primary: Rgb,
}

const fn hex(v: u32) -> Rgb {
    Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

impl Tx {
    /// `textual-dark` or `textual-light`; `level` 0 is the screen, 1 a window or a popup over it.
    pub fn new(dark: bool, level: u8) -> Tx {
        let up = level > 0;
        if dark {
            let bg = if up { hex(0x1E1E1E) } else { hex(0x121212) };
            let surface = if up { hex(0x2A2A2A) } else { hex(0x1E1E1E) };
            let panel = if up { hex(0x323840) } else { hex(0x272C33) };
            let fg = hex(0xE0E0E0);
            Tx {
                dark,
                bg,
                surface,
                panel,
                primary: hex(0x0178D4),
                secondary: hex(0x004578),
                accent: hex(0xFFA62B),
                success: hex(0x4EBF71),
                warning: hex(0xFFA62B),
                error: hex(0xBA3C5B),
                fg,
                // (42 %: the foreground reads at 4.5:1 on the surface too.)
                muted: fg.mix(bg, 0.42),
                border: bg.mix(fg, 0.24),
                on_primary: hex(0xFFFFFF),
            }
        } else {
            let bg = if up { hex(0xECECEC) } else { hex(0xE0E0E0) };
            let surface = if up { hex(0xE2E2E2) } else { hex(0xD8D8D8) };
            let panel = if up { hex(0xD2D2D2) } else { hex(0xC8C8C8) };
            let fg = hex(0x1E1E1E);
            Tx {
                dark,
                bg,
                surface,
                panel,
                primary: hex(0x004578),
                secondary: hex(0x0178D4),
                // (Darker than the warning color: key hints in it read at 4.5:1 on the panel.)
                accent: hex(0x7A4500),
                success: hex(0x2E8B4F),
                warning: hex(0xB86A00),
                error: hex(0xB0294A),
                fg,
                muted: fg.mix(bg, 0.34),
                border: bg.mix(fg, 0.30),
                on_primary: hex(0xFFFFFF),
            }
        }
    }

    /// The style palette that makes the controls paint in these colors.
    fn palette(&self) -> Palette {
        let mut p = Palette::default();
        let c = |v: Rgb| Some(Color::Rgb(v.0, v.1, v.2));
        use SystemColor as S;
        for s in [S::BtnFace, S::Form, S::AppWorkSpace, S::Background] {
            p.set(s, c(self.bg));
        }
        p.set(S::Window, c(self.surface));
        for s in [
            S::WindowText,
            S::BtnText,
            S::CaptionText,
            S::InfoText,
            S::MenuText,
        ] {
            p.set(s, c(self.fg));
        }
        for s in [S::GrayText, S::InactiveCaptionText] {
            p.set(s, c(self.muted));
        }
        for s in [
            S::Highlight,
            S::MenuHighlight,
            S::ActiveCaption,
            S::ActiveBorder,
            S::Accent,
            S::GradientActiveCaption,
        ] {
            p.set(s, c(self.primary));
        }
        p.set(S::HighlightText, c(self.on_primary));
        for s in [S::BtnShadow, S::WindowFrame, S::InactiveBorder] {
            p.set(s, c(self.border));
        }
        for s in [S::BtnHighlight, S::Light3D] {
            p.set(s, c(self.panel.mix(self.fg, 0.15)));
        }
        p.set(
            S::DkShadow3D,
            c(if self.dark {
                hex(0x000000)
            } else {
                hex(0x7A7A7A)
            }),
        );
        for s in [
            S::InfoBk,
            S::Menu,
            S::MenuBar,
            S::InactiveCaption,
            S::GradientInactiveCaption,
        ] {
            p.set(s, c(self.panel));
        }
        p.set(S::ScrollBar, c(self.bg.mix(self.fg, 0.06)));
        p.set(
            S::HotLight,
            c(if self.dark {
                hex(0x4FA8F0)
            } else {
                self.primary
            }),
        );
        p
    }

    /// The face of a button of `kind`.
    pub fn button(&self, kind: Variant) -> Rgb {
        match kind {
            Variant::Default => self.panel,
            Variant::Primary => self.primary,
            Variant::Success => {
                if self.dark {
                    hex(0x2F8F55)
                } else {
                    self.success
                }
            }
            Variant::Warning => {
                if self.dark {
                    hex(0xC7811A)
                } else {
                    self.warning
                }
            }
            Variant::Error => self.error,
        }
    }

    /// A scroll thumb: a quiet primary on `track`, the primary itself under the pointer.
    pub fn thumb(&self, track: Rgb, over: bool, focused: bool) -> Rgb {
        if over {
            self.primary
        } else {
            self.primary.mix(track, if focused { 0.40 } else { 0.58 })
        }
    }

    /// The edge of a field at rest on `outside`: quieter than a container's line.
    pub fn edge(&self, outside: Rgb) -> Rgb {
        self.border.mix(outside, 0.25)
    }

    /// `c` lightened (dark themes) or darkened (light ones) by `t`: one step up from a surface.
    pub fn lift(&self, c: Rgb, t: f32) -> Rgb {
        if self.dark {
            c.mix(Rgb(255, 255, 255), t)
        } else {
            c.mix(Rgb(0, 0, 0), t * 0.7)
        }
    }
}

/// What a button stands for: its color.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Variant {
    Default,
    Primary,
    Success,
    Warning,
    Error,
}

thread_local! {
    /// (Classic until a frame is painted: code that runs outside a frame, a test that builds a grid itself, sees no
    /// Textual colors.)
    static CURRENT: Cell<Theme> = const { Cell::new(Theme::Classic) };
    static TX: Cell<Option<Tx>> = const { Cell::new(None) };
    static PALETTES: Cell<[Option<&'static Palette>; 4]> = const { Cell::new([None; 4]) };
    /// What the terminal says about its background (`None`: it does not say).
    static TERMINAL_DARK: Cell<Option<bool>> = const { Cell::new(None) };
}

/// Records whether the terminal's background is dark (the widgetset sets it for each frame).
pub fn set_terminal_dark(dark: Option<bool>) {
    TERMINAL_DARK.with(|c| c.set(dark));
}

/// `textual-dark` or `textual-light`: a style the application chose decides; without one, the terminal's
/// background does, and Textual's own default (dark) when the terminal does not say.
pub fn is_dark() -> bool {
    if crate::styles::current_palette().is_some() {
        crate::styles::is_dark()
    } else {
        TERMINAL_DARK.with(Cell::get).unwrap_or(true)
    }
}

/// The theme of the frame being painted (the last one painted on this thread).
pub fn current() -> Theme {
    CURRENT.with(Cell::get)
}

/// Whether the Textual forms are drawn: the Textual theme, and not the Material look (which has forms of its own).
pub fn textual() -> bool {
    current() == Theme::Textual && !crate::visuals::ml::on()
}

/// The Textual colors in effect (outside [`scope`]: the screen's level, by the style).
pub fn tx() -> Tx {
    TX.with(Cell::get).unwrap_or_else(|| Tx::new(is_dark(), 0))
}

fn palette_for(dark: bool, level: u8) -> &'static Palette {
    let i = usize::from(dark) * 2 + usize::from(level > 0);
    PALETTES.with(|p| {
        let mut all = p.get();
        if let Some(made) = all[i] {
            return made;
        }
        // Made once per thread and kept: the style system holds palettes by reference.
        let made: &'static Palette = Box::leak(Box::new(Tx::new(dark, level).palette()));
        all[i] = Some(made);
        p.set(all);
        made
    })
}

/// Paints with `theme` at surface `level`: under the Textual theme the controls see Textual's palette while `f`
/// runs (and dark or light is the active style's); under the classic one nothing changes.
pub fn scope<R>(theme: Theme, level: u8, f: impl FnOnce() -> R) -> R {
    CURRENT.with(|c| c.set(theme));
    if !textual() {
        return f();
    }
    // (Inside an outer scope the palette in effect is Textual's own: its darkness is the same.)
    let dark = is_dark();
    let tx = Tx::new(dark, level);
    let prev = TX.with(|t| t.replace(Some(tx)));
    let r = crate::styles::with_palette(Some(palette_for(dark, level)), f);
    TX.with(|t| t.set(prev));
    r
}
