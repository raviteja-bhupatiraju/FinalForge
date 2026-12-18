//! VS Code color themes: the loader and the catalog.
//!
//! A VS Code theme is a JSON file (with comments and trailing commas) with
//! `colors` (workbench keys such as `editor.background`), `tokenColors`
//! (TextMate scopes with a foreground and a font style),
//! `semanticTokenColors`, an optional `include` of another theme file and
//! a `type` (`light`, `dark`, `hc`, `hcLight`).  [`VsTheme::parse`] reads
//! one; the theme then becomes
//!
//! * an [`EditorTheme`] ([`VsTheme::editor_theme`]): the editor's colors,
//!   and its token kinds from the scopes (the longest scope prefix wins,
//!   later rules win ties);
//! * a [`TerminalTheme`] (`terminal.ansi*`);
//! * a CCL [`Style`] ([`VsTheme::style`]): the chrome (menus, toolbars,
//!   tabs, trees, inputs, scroll bars, the status bar...) through the
//!   system colors, and named colors for the Git and diff decorations.
//!
//! Keys a theme does not set come from the colors it does set (the
//! editor background and foreground), never from another theme.
//!
//! The [catalog](catalog) lists the bundled themes, the `.json` files in
//! the IDE's themes folder and the themes the VS Code extensions installed
//! on this machine contribute (`contributes.themes` of their
//! `package.json`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ccl::extra::{EditorTheme, TerminalTheme, TokenKind, TokenStyle};
use ccl::styles::Style;
use ccl::types::{Color, SystemColor};
use serde_json::Value;

type Rgb = (u8, u8, u8);

// ---- reading -----------------------------------------------------------------------------------

/// `text` as plain JSON: `//` and `/* */` comments and the commas before a
/// closing `}` or `]` are dropped (strings are left alone).
pub fn strip_jsonc(text: &str) -> String {
    // Every token looked for is ASCII, so the text is walked as bytes (UTF-8
    // sequences are copied whole) instead of being copied into a `Vec<char>`.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let c = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(c.len());
    let mut i = 0;
    // The index after the whitespace and comments starting at `j`.
    let skip = |mut j: usize| -> usize {
        loop {
            while j < c.len() && (c[j].is_ascii_whitespace() || c[j] == 0x0b) {
                j += 1;
            }
            if j + 1 < c.len() && c[j] == b'/' && c[j + 1] == b'/' {
                while j < c.len() && c[j] != b'\n' {
                    j += 1;
                }
            } else if j + 1 < c.len() && c[j] == b'/' && c[j + 1] == b'*' {
                j += 2;
                while j + 1 < c.len() && !(c[j] == b'*' && c[j + 1] == b'/') {
                    j += 1;
                }
                j = (j + 2).min(c.len());
            } else {
                return j;
            }
        }
    };
    while i < c.len() {
        let ch = c[i];
        match ch {
            b'"' => {
                out.push(ch);
                i += 1;
                while i < c.len() {
                    out.push(c[i]);
                    if c[i] == b'\\' && i + 1 < c.len() {
                        out.push(c[i + 1]);
                        i += 2;
                        continue;
                    }
                    i += 1;
                    if c[i - 1] == b'"' {
                        break;
                    }
                }
            }
            b'/' if i + 1 < c.len() && (c[i + 1] == b'/' || c[i + 1] == b'*') => {
                i = skip(i);
                out.push(b' ');
            }
            b',' => {
                let j = skip(i + 1);
                if j < c.len() && (c[j] == b'}' || c[j] == b']') {
                    i += 1;
                } else {
                    out.push(ch);
                    i += 1;
                }
            }
            _ => {
                out.push(ch);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_default()
}

/// The most a theme file may hold (FEATB-18).
const MAX_THEME_BYTES: u64 = 8 * 1024 * 1024;

/// Reads a theme (or `package.json`) file: a regular file of at most 8 MiB.
fn read_theme_file(path: &Path) -> Result<String, String> {
    let meta =
        std::fs::metadata(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("{} is not a file", path.display()));
    }
    if meta.len() > MAX_THEME_BYTES {
        return Err(format!(
            "{} is larger than 8 MB: not read as a theme",
            path.display()
        ));
    }
    std::fs::read_to_string(path).map_err(|e| format!("Could not read {}: {e}", path.display()))
}

/// `rel` as a path relative to a theme's folder: `None` when it is
/// absolute, has a drive or UNC prefix, or starts with two slashes.
fn safe_relative(rel: &str) -> Option<&Path> {
    if rel.starts_with("\\\\") || rel.starts_with("//") || rel.starts_with('\\') {
        return None;
    }
    let p = Path::new(rel);
    if p.is_absolute()
        || p.components().any(|c| {
            matches!(
                c,
                std::path::Component::Prefix(_) | std::path::Component::RootDir
            )
        })
    {
        return None;
    }
    Some(p)
}

/// `rel` joined onto `base`, and required to stay inside `root`.
fn resolve_within(base: &Path, rel: &str, root: Option<&Path>) -> Result<PathBuf, String> {
    let rel = safe_relative(rel)
        .ok_or_else(|| format!("The theme includes a file outside its folder: {rel}"))?;
    let path = base.join(rel);
    if let Some(root) = root {
        let (Ok(p), Ok(r)) = (path.canonicalize(), root.canonicalize()) else {
            return Err(format!(
                "Could not read the included theme {}",
                path.display()
            ));
        };
        if !p.starts_with(&r) {
            return Err(format!(
                "The theme includes a file outside its folder: {}",
                rel.display()
            ));
        }
    }
    Ok(path)
}

/// Light, dark or high contrast.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Light,
    Dark,
    HighContrastDark,
    HighContrastLight,
}

impl Kind {
    pub fn is_dark(self) -> bool {
        matches!(self, Kind::Dark | Kind::HighContrastDark)
    }
    /// A theme's `type` or an extension's `uiTheme`.
    pub fn from_type(s: &str) -> Option<Kind> {
        match s.trim().to_ascii_lowercase().as_str() {
            "light" | "vs" => Some(Kind::Light),
            "dark" | "vs-dark" => Some(Kind::Dark),
            "hc" | "hc-black" | "hcdark" | "hc-dark" => Some(Kind::HighContrastDark),
            "hclight" | "hc-light" => Some(Kind::HighContrastLight),
            _ => None,
        }
    }
}

/// A color with alpha (`#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub fn parse(s: &str) -> Option<Rgba> {
        let h = s.trim().strip_prefix('#')?;
        if !h.is_ascii() {
            return None;
        }
        let one = |i: usize| u8::from_str_radix(&h[i..i + 1], 16).ok().map(|v| v * 17);
        let two = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
        match h.len() {
            3 | 4 => Some(Rgba {
                r: one(0)?,
                g: one(1)?,
                b: one(2)?,
                a: if h.len() == 4 { one(3)? } else { 255 },
            }),
            6 | 8 => Some(Rgba {
                r: two(0)?,
                g: two(2)?,
                b: two(4)?,
                a: if h.len() == 8 { two(6)? } else { 255 },
            }),
            _ => None,
        }
    }
    /// The color drawn over `bg`.
    pub fn over(self, bg: Rgb) -> Rgb {
        if self.a == 255 {
            return (self.r, self.g, self.b);
        }
        mix(bg, (self.r, self.g, self.b), f32::from(self.a) / 255.0)
    }
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let m = |x: u8, y: u8| {
        (f32::from(x) * (1.0 - t) + f32::from(y) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    (m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

fn lum(c: Rgb) -> f32 {
    0.299 * f32::from(c.0) + 0.587 * f32::from(c.1) + 0.114 * f32::from(c.2)
}

fn contrast_of(c: Rgb) -> Rgb {
    if lum(c) > 140.0 {
        (0, 0, 0)
    } else {
        (255, 255, 255)
    }
}

fn color(c: Rgb) -> Color {
    Color::Rgb(c.0, c.1, c.2)
}

/// A TextMate font style.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FontStyle {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
}

impl FontStyle {
    /// `"bold italic"`; the empty string clears the style.
    pub fn parse(s: &str) -> FontStyle {
        let mut f = FontStyle::default();
        for w in s.split_whitespace() {
            match w {
                "bold" => f.bold = true,
                "italic" => f.italic = true,
                "underline" => f.underline = true,
                "strikethrough" => f.strikethrough = true,
                _ => {}
            }
        }
        f
    }
}

/// One entry of `tokenColors` (or of `semanticTokenColors`).
#[derive(Clone, Debug, PartialEq)]
pub struct TokenRule {
    pub selectors: Vec<String>,
    pub foreground: Option<Rgba>,
    pub background: Option<Rgba>,
    pub font: Option<FontStyle>,
}

/// A parsed theme.
#[derive(Clone, Debug, Default)]
pub struct VsTheme {
    pub name: String,
    kind_hint: Option<Kind>,
    /// Workbench colors by key.
    pub colors: HashMap<String, Rgba>,
    pub rules: Vec<TokenRule>,
    pub semantic: Vec<TokenRule>,
    /// The colors of a `tokenColors` entry without a scope.
    pub global_foreground: Option<Rgba>,
    pub global_background: Option<Rgba>,
}

fn scopes_of(v: Option<&Value>) -> Vec<String> {
    let split = |s: &str| {
        s.split(',')
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
    };
    match v {
        Some(Value::String(s)) => split(s),
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).flat_map(split).collect(),
        _ => Vec::new(),
    }
}

fn rule_of(v: &Value) -> Option<TokenRule> {
    let o = v.as_object()?;
    let s = o.get("settings")?.as_object()?;
    let col = |k: &str| s.get(k).and_then(Value::as_str).and_then(Rgba::parse);
    Some(TokenRule {
        selectors: scopes_of(o.get("scope")),
        foreground: col("foreground"),
        background: col("background"),
        font: s
            .get("fontStyle")
            .and_then(Value::as_str)
            .map(FontStyle::parse),
    })
}

impl VsTheme {
    /// Reads a theme from its text.  `base`: the folder `include`s are
    /// relative to.
    pub fn parse(text: &str, base: Option<&Path>) -> Result<VsTheme, String> {
        Self::parse_depth(text, base, base, 0)
    }

    /// Reads the theme file `path`; what it includes must lie in its folder.
    pub fn load(path: &Path) -> Result<VsTheme, String> {
        Self::load_within(path, path.parent())
    }

    /// Reads the theme file `path`; what it includes must lie inside `root`
    /// (an extension's folder: its themes may reach up with `../`).
    pub fn load_within(path: &Path, root: Option<&Path>) -> Result<VsTheme, String> {
        let text = read_theme_file(path)?;
        let mut t = Self::parse_depth(&text, path.parent(), root, 0)?;
        if t.name.is_empty() {
            t.name = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
        }
        Ok(t)
    }

    fn parse_depth(
        text: &str,
        base: Option<&Path>,
        root: Option<&Path>,
        depth: u32,
    ) -> Result<VsTheme, String> {
        let v: Value = serde_json::from_str(&strip_jsonc(text))
            .map_err(|e| format!("Not a theme file: {e}"))?;
        let o = v
            .as_object()
            .ok_or("Not a theme file: a theme is a JSON object.")?;
        let mut t = match (o.get("include").and_then(Value::as_str), base) {
            (Some(inc), Some(base)) => {
                if depth >= 8 {
                    return Err("The theme includes too many levels of themes.".into());
                }
                let path = resolve_within(base, inc, root)?;
                let text = read_theme_file(&path)
                    .map_err(|e| format!("Could not read the included theme: {e}"))?;
                Self::parse_depth(&text, path.parent(), root, depth + 1)?
            }
            _ => VsTheme::default(),
        };
        if let Some(n) = o.get("name").and_then(Value::as_str) {
            t.name = n.to_string();
        }
        if let Some(k) = o
            .get("type")
            .and_then(Value::as_str)
            .and_then(Kind::from_type)
        {
            t.kind_hint = Some(k);
        }
        if let Some(c) = o.get("colors").and_then(Value::as_object) {
            for (k, v) in c {
                if let Some(c) = v.as_str().and_then(Rgba::parse) {
                    t.colors.insert(k.clone(), c);
                }
            }
        }
        let mut rules: Vec<&Value> = Vec::new();
        match o.get("tokenColors") {
            Some(Value::Array(a)) => rules.extend(a),
            // A file of rules of its own.
            Some(Value::String(f)) if f.ends_with(".json") => {
                if let Some(base) = base
                    && let Ok(path) = resolve_within(base, f, root)
                    && let Ok(text) = read_theme_file(&path)
                    && let Ok(v) = serde_json::from_str::<Value>(&strip_jsonc(&text))
                {
                    let list = match &v {
                        Value::Array(_) => Some(v.clone()),
                        _ => v.get("tokenColors").or_else(|| v.get("settings")).cloned(),
                    };
                    if let Some(Value::Array(a)) = list {
                        for r in &a {
                            t.add_rule(r);
                        }
                    }
                }
            }
            // The older layout: `settings` is the rule list.
            None => {
                if let Some(Value::Array(a)) = o.get("settings") {
                    rules.extend(a);
                }
            }
            _ => {}
        }
        for r in rules {
            t.add_rule(r);
        }
        if let Some(s) = o.get("semanticTokenColors").and_then(Value::as_object)
            && o.get("semanticHighlighting") != Some(&Value::Bool(false))
        {
            for (sel, v) in s {
                let rule = match v {
                    Value::String(c) => TokenRule {
                        selectors: vec![sel.clone()],
                        foreground: Rgba::parse(c),
                        background: None,
                        font: None,
                    },
                    Value::Object(m) => {
                        let mut font = m
                            .get("fontStyle")
                            .and_then(Value::as_str)
                            .map(FontStyle::parse);
                        for (flag, set) in [("bold", 0), ("italic", 1), ("underline", 2)] {
                            if let Some(on) = m.get(flag).and_then(Value::as_bool) {
                                let f = font.get_or_insert_with(FontStyle::default);
                                match set {
                                    0 => f.bold = on,
                                    1 => f.italic = on,
                                    _ => f.underline = on,
                                }
                            }
                        }
                        TokenRule {
                            selectors: vec![sel.clone()],
                            foreground: m
                                .get("foreground")
                                .and_then(Value::as_str)
                                .and_then(Rgba::parse),
                            background: None,
                            font,
                        }
                    }
                    _ => continue,
                };
                t.semantic.push(rule);
            }
        }
        Ok(t)
    }

    fn add_rule(&mut self, v: &Value) {
        let Some(r) = rule_of(v) else { return };
        if r.selectors.is_empty() {
            // The theme's defaults.
            if r.foreground.is_some() {
                self.global_foreground = r.foreground;
            }
            if r.background.is_some() {
                self.global_background = r.background;
            }
        } else {
            self.rules.push(r);
        }
    }

    /// Light, dark or high contrast: the `type`, else judged by the editor
    /// background.
    pub fn kind(&self) -> Kind {
        self.kind_hint.unwrap_or_else(|| {
            let bg = self
                .colors
                .get("editor.background")
                .or(self.global_background.as_ref())
                .map_or((0x1e, 0x1e, 0x1e), |c| (c.r, c.g, c.b));
            if lum(bg) < 128.0 {
                Kind::Dark
            } else {
                Kind::Light
            }
        })
    }

    /// The color of workbench key `key` over `bg`.
    fn c(&self, key: &str, bg: Rgb) -> Option<Rgb> {
        self.colors.get(key).map(|c| c.over(bg))
    }
    /// The first of `keys` the theme sets.
    fn any(&self, keys: &[&str], bg: Rgb) -> Option<Rgb> {
        keys.iter().find_map(|k| self.c(k, bg))
    }

    /// The editor background and foreground.
    fn editor_base(&self) -> (Rgb, Rgb) {
        let (bg_d, fg_d) = match self.kind() {
            Kind::Dark => ((0x1e, 0x1e, 0x1e), (0xd4, 0xd4, 0xd4)),
            Kind::Light | Kind::HighContrastLight => ((255, 255, 255), (0, 0, 0)),
            Kind::HighContrastDark => ((0, 0, 0), (255, 255, 255)),
        };
        let bg = self
            .colors
            .get("editor.background")
            .or(self.global_background.as_ref())
            .map_or(bg_d, |c| c.over(bg_d));
        let fg = self
            .colors
            .get("editor.foreground")
            .or(self.global_foreground.as_ref())
            .map_or(fg_d, |c| c.over(bg));
        (bg, fg)
    }

    /// The foreground and font style `scope` (`keyword.control.rust`)
    /// gets: per property the rule with the longest matching selector,
    /// the later one on a tie.
    pub fn lookup(&self, scope: &str) -> (Option<Rgba>, Option<FontStyle>) {
        let (mut fg, mut fs) = (None, None);
        let (mut fg_score, mut fs_score) = (0, 0);
        for r in &self.rules {
            let Some(s) = r
                .selectors
                .iter()
                .filter_map(|sel| selector_score(sel, scope))
                .max()
            else {
                continue;
            };
            if let Some(c) = r.foreground
                && s >= fg_score
            {
                fg = Some(c);
                fg_score = s;
            }
            if let Some(f) = r.font
                && s >= fs_score
            {
                fs = Some(f);
                fs_score = s;
            }
        }
        (fg, fs)
    }

    /// The editor's colors.
    pub fn editor_theme(&self) -> EditorTheme {
        let kind = self.kind();
        let dark = kind.is_dark();
        let mut t = if dark {
            EditorTheme::dark()
        } else {
            EditorTheme::light()
        };
        let (bg, fg) = self.editor_base();
        let c = |keys: &[&str]| self.any(keys, bg);
        let mx = |a: Rgb, b: Rgb, f: f32| mix(a, b, f);
        t.background = color(bg);
        t.foreground = color(fg);
        t.gutter_background = color(c(&["editorGutter.background"]).unwrap_or(bg));
        t.line_number = color(c(&["editorLineNumber.foreground"]).unwrap_or(mx(bg, fg, 0.4)));
        t.line_number_active = color(c(&["editorLineNumber.activeForeground"]).unwrap_or(fg));
        t.current_line = color(
            c(&[
                "editor.lineHighlightBackground",
                "editor.lineHighlightBorder",
            ])
            .unwrap_or(mx(bg, fg, 0.06)),
        );
        let selection = c(&[
            "editor.selectionBackground",
            "list.activeSelectionBackground",
        ])
        .unwrap_or(if dark {
            mx(bg, (0x26, 0x4f, 0x78), 0.9)
        } else {
            (0xad, 0xd6, 0xff)
        });
        t.selection = color(selection);
        t.selection_inactive =
            color(c(&["editor.inactiveSelectionBackground"]).unwrap_or(mx(selection, bg, 0.5)));
        t.selection_highlight =
            color(c(&["editor.selectionHighlightBackground"]).unwrap_or(mx(selection, bg, 0.6)));
        t.find_match = color(c(&["editor.findMatchHighlightBackground"]).unwrap_or(mx(
            bg,
            (0xea, 0x5c, 0x00),
            0.33,
        )));
        t.find_match_current =
            color(c(&["editor.findMatchBackground"]).unwrap_or(mx(bg, (0xa8, 0x5c, 0x00), 0.7)));
        t.word_highlight =
            color(c(&["editor.wordHighlightBackground"]).unwrap_or(mx(bg, fg, 0.15)));
        t.word_highlight_strong =
            color(c(&["editor.wordHighlightStrongBackground"]).unwrap_or(mx(bg, fg, 0.25)));
        t.bracket_match = color(c(&["editorBracketMatch.background"]).unwrap_or(mx(bg, fg, 0.1)));
        t.bracket_match_border =
            color(c(&["editorBracketMatch.border"]).unwrap_or(mx(bg, fg, 0.5)));
        let guide = c(&[
            "editorIndentGuide.background1",
            "editorIndentGuide.background",
        ])
        .unwrap_or(mx(bg, fg, 0.15));
        t.indent_guide = color(guide);
        t.indent_guide_active = color(
            c(&[
                "editorIndentGuide.activeBackground1",
                "editorIndentGuide.activeBackground",
            ])
            .unwrap_or(mx(bg, fg, 0.35)),
        );
        for (field, keys) in [
            (&mut t.error, "editorError.foreground"),
            (&mut t.warning, "editorWarning.foreground"),
            (&mut t.info, "editorInfo.foreground"),
            (&mut t.hint, "editorHint.foreground"),
        ] {
            if let Some(v) = self.c(keys, bg) {
                *field = color(v);
            }
        }
        t.inlay_foreground = color(c(&["editorInlayHint.foreground"]).unwrap_or(mx(bg, fg, 0.55)));
        t.inlay_background = color(c(&["editorInlayHint.background"]).unwrap_or(mx(bg, fg, 0.07)));
        let popup_bg = c(&["editorSuggestWidget.background", "editorWidget.background"])
            .unwrap_or(mx(bg, fg, 0.05));
        t.popup_background = color(popup_bg);
        t.popup_border = color(
            c(&[
                "editorSuggestWidget.border",
                "editorWidget.border",
                "widget.border",
            ])
            .unwrap_or(mx(bg, fg, 0.2)),
        );
        let popup_fg =
            c(&["editorSuggestWidget.foreground", "editorWidget.foreground"]).unwrap_or(fg);
        t.popup_foreground = color(popup_fg);
        let sel_bg = c(&[
            "editorSuggestWidget.selectedBackground",
            "quickInputList.focusBackground",
            "list.activeSelectionBackground",
        ])
        .unwrap_or(selection);
        t.popup_selected_background = color(sel_bg);
        t.popup_selected_foreground = color(
            c(&[
                "editorSuggestWidget.selectedForeground",
                "quickInputList.focusForeground",
                "list.activeSelectionForeground",
            ])
            .unwrap_or(contrast_if_needed(popup_fg, sel_bg)),
        );
        if let Some(v) = c(&[
            "editorSuggestWidget.highlightForeground",
            "list.highlightForeground",
        ]) {
            t.popup_match = color(v);
        }
        t.popup_detail =
            color(c(&["descriptionForeground"]).unwrap_or(mx(popup_bg, popup_fg, 0.6)));
        t.code_block_background =
            color(c(&["textCodeBlock.background"]).unwrap_or(mx(bg, fg, 0.08)));
        if let Some(v) = c(&["textLink.foreground"]) {
            t.link = color(v);
        }
        let caret = c(&["editorCursor.foreground"]).unwrap_or(fg);
        t.caret = color(caret);
        t.secondary_caret =
            color(c(&["editorMultiCursor.secondary.foreground"]).unwrap_or(mx(bg, caret, 0.6)));
        t.fold_marker =
            color(c(&["editorGutter.foldingControlForeground"]).unwrap_or(mx(bg, fg, 0.8)));
        t.folded_background =
            color(c(&["editor.foldBackground"]).unwrap_or(mx(bg, selection, 0.3)));
        t.minimap_slider = color(c(&["minimapSlider.background"]).unwrap_or(mx(bg, fg, 0.1)));
        t.overview_border = color(c(&["editorOverviewRuler.border"]).unwrap_or(mx(bg, fg, 0.1)));
        t.overview_selection = color(mx(bg, fg, 0.45));
        if let Some(v) = c(&["editorOverviewRuler.findMatchForeground"]) {
            t.overview_find = color(v);
        }
        t.whitespace = color(c(&["editorWhitespace.foreground"]).unwrap_or(mx(bg, fg, 0.25)));
        t.sticky_background = color(c(&["editorStickyScroll.background"]).unwrap_or(popup_bg));
        t.sticky_border =
            color(c(&["editorStickyScroll.border", "panel.border"]).unwrap_or(mx(bg, fg, 0.15)));
        for (i, key) in [
            "editorBracketHighlight.foreground1",
            "editorBracketHighlight.foreground2",
            "editorBracketHighlight.foreground3",
        ]
        .iter()
        .enumerate()
        {
            if let Some(v) = self.c(key, bg) {
                t.bracket_pairs[i] = color(v);
            }
        }
        // Token kinds from the scopes.
        for (kind, probes) in PROBES {
            let mut style = TokenStyle::plain(color(fg));
            for p in *probes {
                if let (Some(f), font) = self.lookup(p) {
                    style.color = color(f.over(bg));
                    if let Some(font) = font {
                        style.bold = font.bold;
                        style.italic = font.italic;
                    }
                    break;
                }
            }
            match kind {
                TokenKind::Heading | TokenKind::Strong => style.bold = true,
                TokenKind::Emphasis => style.italic = true,
                TokenKind::Data => style.color = color(mx(bg, fg, 0.5)),
                _ => {}
            }
            t.set_token_style(*kind, style);
        }
        // Semantic token colors override what the scopes gave.
        for r in &self.semantic {
            let Some(sel) = r.selectors.first() else {
                continue;
            };
            let Some((_, kinds)) = SEMANTIC.iter().find(|(s, _)| s.eq_ignore_ascii_case(sel))
            else {
                continue;
            };
            for k in *kinds {
                let mut st = t.token_style(*k);
                if let Some(f) = r.foreground {
                    st.color = color(f.over(bg));
                }
                if let Some(f) = r.font {
                    st.bold = f.bold;
                    st.italic = f.italic;
                }
                t.set_token_style(*k, st);
            }
        }
        t
    }

    /// The terminal's colors (`terminal.*`).
    pub fn terminal_theme(&self) -> TerminalTheme {
        let kind = self.kind();
        let mut t = if kind.is_dark() {
            TerminalTheme::dark()
        } else {
            TerminalTheme::light()
        };
        let (bg, fg) = self.editor_base();
        let tbg = self
            .any(&["terminal.background", "panel.background"], bg)
            .unwrap_or(bg);
        t.background = tbg;
        t.foreground = self.c("terminal.foreground", tbg).unwrap_or(fg);
        t.cursor = self
            .any(
                &["terminalCursor.foreground", "editorCursor.foreground"],
                tbg,
            )
            .unwrap_or(t.foreground);
        t.selection = self
            .any(
                &["terminal.selectionBackground", "editor.selectionBackground"],
                tbg,
            )
            .unwrap_or(t.selection);
        if let Some(v) = self.c("textLink.foreground", tbg) {
            t.link = v;
        }
        const NAMES: [&str; 8] = [
            "Black", "Red", "Green", "Yellow", "Blue", "Magenta", "Cyan", "White",
        ];
        for (i, n) in NAMES.iter().enumerate() {
            if let Some(v) = self.c(&format!("terminal.ansi{n}"), tbg) {
                t.ansi[i] = v;
            }
            if let Some(v) = self.c(&format!("terminal.ansiBright{n}"), tbg) {
                t.ansi[i + 8] = v;
            }
        }
        t
    }

    /// The chrome as a CCL style named `VS Code: <name>`.
    pub fn style(&self) -> Style {
        let kind = self.kind();
        let dark = kind.is_dark();
        let mut st = Style::new(style_name(&self.name), dark);
        st.description = format!("VS Code theme {}", self.name);
        let (bg, efg) = self.editor_base();
        let black = (0, 0, 0);
        let face = self
            .any(
                &[
                    "sideBar.background",
                    "editorGroupHeader.tabsBackground",
                    "panel.background",
                    "activityBar.background",
                ],
                bg,
            )
            .unwrap_or(mix(bg, if dark { (255, 255, 255) } else { black }, 0.05));
        let wfg = self
            .any(&["foreground", "sideBar.foreground"], face)
            .unwrap_or(efg);
        let border = self
            .any(
                &[
                    "contrastBorder",
                    "sideBar.border",
                    "panel.border",
                    "editorGroup.border",
                    "widget.border",
                ],
                face,
            )
            .unwrap_or(mix(face, wfg, 0.18));
        let title = self
            .any(&["titleBar.activeBackground"], face)
            .unwrap_or(face);
        let highlight = self
            .any(
                &[
                    "list.activeSelectionBackground",
                    "editor.selectionBackground",
                ],
                face,
            )
            .unwrap_or(if dark {
                (0x04, 0x39, 0x5e)
            } else {
                (0xd6, 0xeb, 0xff)
            });
        let highlight_text = self
            .c("list.activeSelectionForeground", highlight)
            .unwrap_or(contrast_of(highlight));
        let accent = self
            .any(
                &[
                    "focusBorder",
                    "button.background",
                    "activityBarBadge.background",
                ],
                face,
            )
            .unwrap_or(highlight);
        let gray = self
            .any(&["disabledForeground"], face)
            .unwrap_or(mix(wfg, face, 0.55));
        let menu = self
            .any(&["menu.background", "dropdown.background"], face)
            .unwrap_or(face);
        let menu_text = self.any(&["menu.foreground"], menu).unwrap_or(wfg);
        let menu_sel = self
            .any(&["menu.selectionBackground", "list.hoverBackground"], menu)
            .unwrap_or(highlight);
        let hover = self
            .any(&["list.hoverBackground"], bg)
            .unwrap_or(mix(bg, wfg, 0.08));
        let info = self
            .any(
                &["editorHoverWidget.background", "editorWidget.background"],
                face,
            )
            .unwrap_or(mix(face, wfg, 0.06));
        let info_text = self
            .any(
                &["editorHoverWidget.foreground", "editorWidget.foreground"],
                info,
            )
            .unwrap_or(wfg);
        let cap_text = self
            .any(&["titleBar.activeForeground"], title)
            .unwrap_or(wfg);
        let inactive = self
            .any(&["titleBar.inactiveBackground"], face)
            .unwrap_or(title);
        let inactive_text = self
            .any(&["titleBar.inactiveForeground"], inactive)
            .unwrap_or(gray);
        let link = self.any(&["textLink.foreground"], bg).unwrap_or(accent);
        use SystemColor as S;
        for (s, c) in [
            (S::BtnFace, face),
            (S::Form, face),
            (S::BtnText, wfg),
            (S::BtnShadow, border),
            (S::BtnHighlight, mix(face, wfg, 0.12)),
            (S::Window, bg),
            (S::WindowText, efg),
            (S::Highlight, highlight),
            (S::HighlightText, highlight_text),
            (S::GrayText, gray),
            (S::InfoBk, info),
            (S::InfoText, info_text),
            (S::Menu, menu),
            (S::MenuText, menu_text),
            (S::ScrollBar, face),
            (S::Background, bg),
            (S::ActiveCaption, title),
            (S::InactiveCaption, inactive),
            (S::WindowFrame, border),
            (S::CaptionText, cap_text),
            (S::ActiveBorder, border),
            (S::InactiveBorder, face),
            (S::AppWorkSpace, mix(face, black, 0.2)),
            (S::InactiveCaptionText, inactive_text),
            (S::DkShadow3D, mix(face, black, 0.5)),
            (S::Light3D, mix(face, wfg, 0.08)),
            (S::HotLight, link),
            (S::GradientActiveCaption, title),
            (S::GradientInactiveCaption, inactive),
            (S::MenuHighlight, menu_sel),
            (S::MenuBar, title),
            (S::Accent, accent),
        ] {
            st.set_color(s, Some(color(c)));
        }
        let selected_inactive = self
            .any(&["list.inactiveSelectionBackground"], bg)
            .unwrap_or(mix(bg, wfg, 0.14));
        let named = [
            ("Accent", accent),
            (
                "AccentText",
                self.any(&["button.foreground"], accent)
                    .unwrap_or(contrast_of(accent)),
            ),
            ("Border", border),
            ("HoverBackground", hover),
            ("SelectedInactive", selected_inactive),
            ("Link", link),
            (
                "Error",
                self.any(&["editorError.foreground", "errorForeground"], bg)
                    .unwrap_or(if dark {
                        (0xf1, 0x4c, 0x4c)
                    } else {
                        (0xe5, 0x14, 0x00)
                    }),
            ),
            (
                "Warning",
                self.any(&["editorWarning.foreground"], bg)
                    .unwrap_or(if dark {
                        (0xcc, 0xa7, 0x00)
                    } else {
                        (0xbf, 0x88, 0x03)
                    }),
            ),
            (
                "Info",
                self.any(
                    &["editorInfo.foreground", "notificationsInfoIcon.foreground"],
                    bg,
                )
                .unwrap_or(if dark {
                    (0x3b, 0x8e, 0xea)
                } else {
                    (0x1a, 0x85, 0xff)
                }),
            ),
            (
                "Hint",
                self.any(&["editorHint.foreground"], bg)
                    .unwrap_or(mix(wfg, face, 0.4)),
            ),
            (
                "Progress",
                self.any(&["progressBar.background"], bg).unwrap_or(accent),
            ),
            (
                "Success",
                self.any(
                    &[
                        "gitDecoration.addedResourceForeground",
                        "terminal.ansiGreen",
                    ],
                    bg,
                )
                .unwrap_or(if dark {
                    (0x6c, 0xcb, 0x5f)
                } else {
                    (0x2e, 0x7d, 0x32)
                }),
            ),
        ];
        for (n, c) in named {
            st.set_named_color(n, color(c));
        }
        // The active tab's indicator: the top edge or the bottom one, as the theme says.
        if let Some(c) = self.any(&["tab.activeBorderTop"], bg) {
            st.set_named_color("TabActiveBorderTop", color(c));
        } else if let Some(c) = self.any(&["tab.activeBorder"], bg) {
            st.set_named_color("TabActiveBorder", color(c));
        }
        for (n, keys) in [
            ("Git.Added", &["gitDecoration.addedResourceForeground"][..]),
            (
                "Git.Modified",
                &["gitDecoration.modifiedResourceForeground"],
            ),
            ("Git.Deleted", &["gitDecoration.deletedResourceForeground"]),
            (
                "Git.Untracked",
                &["gitDecoration.untrackedResourceForeground"],
            ),
            ("Git.Ignored", &["gitDecoration.ignoredResourceForeground"]),
            (
                "Git.Conflict",
                &["gitDecoration.conflictingResourceForeground"],
            ),
            (
                "Diff.Inserted",
                &[
                    "diffEditor.insertedTextBackground",
                    "diffEditor.insertedLineBackground",
                ],
            ),
            (
                "Diff.Removed",
                &[
                    "diffEditor.removedTextBackground",
                    "diffEditor.removedLineBackground",
                ],
            ),
        ] {
            if let Some(c) = self.any(keys, bg) {
                st.set_named_color(n, color(c));
            }
        }
        // The status bar has colors of its own in VS Code.
        let sb = self.any(&["statusBar.background"], face).unwrap_or(face);
        st.set_class_color("StatusBar", S::BtnFace, color(sb));
        st.set_class_color(
            "StatusBar",
            S::BtnText,
            color(self.any(&["statusBar.foreground"], sb).unwrap_or(wfg)),
        );
        st
    }
}

/// `fg` when it reads on `bg`, else black or white.
fn contrast_if_needed(fg: Rgb, bg: Rgb) -> Rgb {
    if (lum(fg) - lum(bg)).abs() > 80.0 {
        fg
    } else {
        contrast_of(bg)
    }
}

/// The CCL style name of theme `name`.
pub fn style_name(name: &str) -> String {
    format!("VS Code: {name}")
}

/// How well `selector` (`keyword.control`, or `a b` for `b` inside `a`;
/// everything after a lone `-` is an exclusion and ignored) matches
/// `scope`: the number of its dot-separated parts, `None` when it is not
/// a prefix of the scope.
pub fn selector_score(selector: &str, scope: &str) -> Option<usize> {
    let mut atom = None;
    for part in selector.split_whitespace() {
        if part == "-" {
            break;
        }
        if part != ">" {
            atom = Some(part);
        }
    }
    let atom = atom?;
    (scope == atom || scope.strip_prefix(atom).is_some_and(|r| r.starts_with('.')))
        .then(|| atom.split('.').count())
}

use TokenKind as K;

/// The scopes each token kind is looked up with, the first that has a
/// color in the theme wins.
const PROBES: &[(TokenKind, &[&str])] = &[
    (K::Text, &[]),
    (
        K::Keyword,
        &[
            "keyword.other",
            "storage.modifier",
            "storage.type",
            "keyword",
        ],
    ),
    (K::ControlKeyword, &["keyword.control", "keyword"]),
    (
        K::Type,
        &["entity.name.type", "support.class", "support.type"],
    ),
    (
        K::Property,
        &[
            "variable.other.property",
            "support.type.property-name",
            "variable.object.property",
            "meta.object-literal.key",
            "variable.other.member",
            "variable",
        ],
    ),
    (K::String, &["string"]),
    (K::Number, &["constant.numeric"]),
    (K::Value, &["constant.language", "constant"]),
    (K::Symbol, &["punctuation"]),
    (K::Comment, &["comment"]),
    (K::Data, &[]),
    (K::Function, &["entity.name.function", "support.function"]),
    (
        K::Method,
        &[
            "entity.name.function.member",
            "meta.function-call",
            "entity.name.function",
            "support.function",
        ],
    ),
    (
        K::Macro,
        &[
            "entity.name.function.macro",
            "support.function.macro",
            "entity.name.function",
        ],
    ),
    (
        K::Lifetime,
        &[
            "storage.modifier.lifetime",
            "entity.name.lifetime",
            "storage.type",
            "keyword",
        ],
    ),
    (
        K::Attribute,
        &[
            "meta.attribute",
            "entity.other.attribute-name",
            "entity.name.function",
        ],
    ),
    (
        K::Namespace,
        &[
            "entity.name.namespace",
            "entity.name.type.module",
            "support.module",
            "entity.name.type",
        ],
    ),
    (K::Variable, &["variable.other.readwrite", "variable"]),
    (K::Parameter, &["variable.parameter", "variable"]),
    (
        K::Field,
        &[
            "variable.other.property",
            "variable.other.member",
            "variable",
        ],
    ),
    (
        K::EnumMember,
        &[
            "variable.other.enummember",
            "constant.other.enum",
            "constant",
        ],
    ),
    (
        K::TypeParameter,
        &["entity.name.type.parameter", "entity.name.type"],
    ),
    (
        K::Interface,
        &[
            "entity.name.type.interface",
            "entity.name.type.trait",
            "entity.name.type",
        ],
    ),
    (K::Struct, &["entity.name.type.struct", "entity.name.type"]),
    (K::Enum, &["entity.name.type.enum", "entity.name.type"]),
    (
        K::Constant,
        &["variable.other.constant", "constant.other", "constant"],
    ),
    (K::Operator, &["keyword.operator"]),
    (K::Punctuation, &["punctuation"]),
    (
        K::DocComment,
        &[
            "comment.block.documentation",
            "comment.documentation",
            "comment",
        ],
    ),
    (
        K::SelfKeyword,
        &["variable.language.self", "variable.language", "keyword"],
    ),
    (K::Escape, &["constant.character.escape"]),
    (
        K::Label,
        &["entity.name.label", "punctuation.definition.label"],
    ),
    (
        K::BuiltinType,
        &[
            "support.type.primitive",
            "storage.type.primitive",
            "support.type.builtin",
            "storage.type",
            "support.type",
            "entity.name.type",
        ],
    ),
    (K::Tag, &["entity.name.tag"]),
    (K::TagAttribute, &["entity.other.attribute-name"]),
    (K::Heading, &["markup.heading", "entity.name.section"]),
    (K::Link, &["markup.underline.link", "string.other.link"]),
    (K::Emphasis, &["markup.italic"]),
    (K::Strong, &["markup.bold"]),
    (K::Inserted, &["markup.inserted"]),
    (K::Deleted, &["markup.deleted"]),
];

/// `semanticTokenColors` keys and the token kinds they color.
const SEMANTIC: &[(&str, &[TokenKind])] = &[
    ("function", &[K::Function, K::Method]),
    ("method", &[K::Method]),
    ("variable", &[K::Variable]),
    ("parameter", &[K::Parameter]),
    ("property", &[K::Property, K::Field]),
    ("type", &[K::Type, K::Struct, K::Enum]),
    ("class", &[K::Type, K::Struct]),
    ("struct", &[K::Struct]),
    ("enum", &[K::Enum]),
    ("enumMember", &[K::EnumMember]),
    ("interface", &[K::Interface]),
    ("namespace", &[K::Namespace]),
    ("typeParameter", &[K::TypeParameter]),
    ("macro", &[K::Macro]),
    ("keyword", &[K::Keyword]),
    ("string", &[K::String]),
    ("number", &[K::Number]),
    ("comment", &[K::Comment]),
    ("operator", &[K::Operator]),
    ("decorator", &[K::Attribute]),
    ("label", &[K::Label]),
];

// ---- the catalog ---------------------------------------------------------------------------------

/// Where a listed theme comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Bundled,
    /// The themes folder.
    User,
    /// A VS Code extension.
    Extension,
}

#[derive(Clone, Debug)]
pub enum Source {
    Bundled(&'static str),
    File(PathBuf),
}

/// A theme that can be chosen.
#[derive(Clone, Debug)]
pub struct Entry {
    /// Stable: `bundled:Monokai`, `user:my.json`, `ext:<folder>:<label>`.
    pub id: String,
    pub label: String,
    pub kind: Kind,
    pub group: Group,
    /// The extension's folder name (extension themes).
    pub detail: String,
    pub source: Source,
    /// The folder a theme file's includes must stay inside (extension themes).
    pub root: Option<PathBuf>,
}

impl Entry {
    /// Reads the theme.
    pub fn load(&self) -> Result<VsTheme, String> {
        let mut t = match &self.source {
            Source::Bundled(text) => VsTheme::parse(text, None)?,
            Source::File(p) => match &self.root {
                Some(r) => VsTheme::load_within(p, Some(r))?,
                None => VsTheme::load(p)?,
            },
        };
        t.name = self.label.clone();
        t.kind_hint = Some(self.kind);
        Ok(t)
    }
}

/// The themes written for Final Forge (re-creations of the well known
/// looks, with colors of their own choosing).
pub const BUNDLED: &[(&str, Kind, &str)] = &[
    ("Dark+", Kind::Dark, include_str!("themes/dark-plus.json")),
    (
        "Light+",
        Kind::Light,
        include_str!("themes/light-plus.json"),
    ),
    ("Monokai", Kind::Dark, include_str!("themes/monokai.json")),
    (
        "Solarized Dark",
        Kind::Dark,
        include_str!("themes/solarized-dark.json"),
    ),
    (
        "Solarized Light",
        Kind::Light,
        include_str!("themes/solarized-light.json"),
    ),
    ("One Dark", Kind::Dark, include_str!("themes/one-dark.json")),
];

pub fn bundled_entries() -> Vec<Entry> {
    BUNDLED
        .iter()
        .map(|(n, k, t)| Entry {
            id: format!("bundled:{n}"),
            label: (*n).to_string(),
            kind: *k,
            group: Group::Bundled,
            detail: String::new(),
            source: Source::Bundled(t),
            root: None,
        })
        .collect()
}

/// The `.json` and `.jsonc` theme files in `dir`.
pub fn folder_entries(dir: &Path) -> Vec<Entry> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension().is_some_and(|e| {
                    e.eq_ignore_ascii_case("json") || e.eq_ignore_ascii_case("jsonc")
                })
        })
        .collect();
    files.sort();
    files.into_iter().filter_map(|p| user_entry(&p)).collect()
}

/// The entry of one user theme file, read lightly: only the name, the
/// type and whether it sets colors are taken (FEATB-11).
fn user_entry(p: &Path) -> Option<Entry> {
    let text = read_theme_file(p).ok()?;
    let v: Value = serde_json::from_str(&strip_jsonc(&text)).ok()?;
    let o = v.as_object()?;
    // A file that sets neither colors nor token colors is not a theme.
    let sets_colors = o.get("colors").is_some_and(Value::is_object)
        || o.contains_key("tokenColors")
        || o.get("include").is_some_and(Value::is_string);
    if !sets_colors {
        return None;
    }
    let file = p.file_name()?.to_string_lossy().into_owned();
    let label = o
        .get("name")
        .and_then(Value::as_str)
        .filter(|n| !n.is_empty())
        .map(str::to_string)
        .or_else(|| p.file_stem().map(|s| s.to_string_lossy().into_owned()))?;
    let kind = o
        .get("type")
        .and_then(Value::as_str)
        .and_then(Kind::from_type)
        .or_else(|| {
            let bg = o
                .get("colors")?
                .get("editor.background")?
                .as_str()
                .and_then(Rgba::parse)?;
            Some(if lum((bg.r, bg.g, bg.b)) < 128.0 {
                Kind::Dark
            } else {
                Kind::Light
            })
        })
        .unwrap_or(Kind::Dark);
    Some(Entry {
        id: format!("user:{file}"),
        label,
        kind,
        group: Group::User,
        detail: String::new(),
        source: Source::File(p.to_path_buf()),
        root: None,
    })
}

/// The folders VS Code keeps its extensions in on this machine (also
/// Windows' from WSL).  `FINAL_FORGE_VSCODE_EXTENSIONS` (folders separated
/// like `PATH`) replaces the search.
pub fn extension_roots() -> Vec<PathBuf> {
    if let Some(v) = std::env::var_os("FINAL_FORGE_VSCODE_EXTENSIONS") {
        return std::env::split_paths(&v).filter(|p| p.is_dir()).collect();
    }
    let mut homes: Vec<PathBuf> = ["USERPROFILE", "HOME"]
        .iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .collect();
    if cfg!(not(windows))
        && let Ok(rd) = std::fs::read_dir("/mnt/c/Users")
    {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_ascii_lowercase();
            if !matches!(
                n.as_str(),
                "public" | "default" | "default user" | "all users"
            ) && e.path().is_dir()
            {
                homes.push(e.path());
            }
        }
    }
    let mut out: Vec<PathBuf> = Vec::new();
    for h in homes {
        for sub in [
            ".vscode",
            ".vscode-insiders",
            ".vscode-oss",
            ".vscode-server",
            ".cursor",
        ] {
            let p = h.join(sub).join("extensions");
            if p.is_dir() && !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out
}

/// The themes the extensions in `root` contribute.
pub fn extension_entries(root: &Path) -> Vec<Entry> {
    let Ok(rd) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    let mut out = Vec::new();
    for dir in dirs {
        let Ok(text) = read_theme_file(&dir.join("package.json")) else {
            continue;
        };
        let Ok(pkg) = serde_json::from_str::<Value>(&strip_jsonc(&text)) else {
            continue;
        };
        let Some(themes) = pkg.pointer("/contributes/themes").and_then(Value::as_array) else {
            continue;
        };
        let nls: Option<Value> = read_theme_file(&dir.join("package.nls.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&strip_jsonc(&t)).ok());
        let folder = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        for th in themes {
            let Some(path) = th.get("path").and_then(Value::as_str) else {
                continue;
            };
            if !path.to_ascii_lowercase().ends_with(".json")
                && !path.to_ascii_lowercase().ends_with(".jsonc")
            {
                continue; // .tmTheme (plist) themes are not read
            }
            let mut label = th
                .get("label")
                .and_then(Value::as_str)
                .or_else(|| th.get("id").and_then(Value::as_str))
                .unwrap_or(path)
                .to_string();
            if let Some(key) = label.strip_prefix('%').and_then(|l| l.strip_suffix('%'))
                && let Some(v) = nls.as_ref().and_then(|n| n.get(key))
                && let Some(s) = v
                    .as_str()
                    .or_else(|| v.get("message").and_then(Value::as_str))
            {
                label = s.to_string();
            }
            let kind = th
                .get("uiTheme")
                .and_then(Value::as_str)
                .and_then(Kind::from_type)
                .unwrap_or(Kind::Dark);
            out.push(Entry {
                id: format!("ext:{folder}:{label}"),
                label,
                kind,
                group: Group::Extension,
                detail: folder.clone(),
                source: Source::File(dir.join(path)),
                root: Some(dir.clone()),
            });
        }
    }
    out
}

/// Every theme: bundled, the themes folder's, the extensions'.
pub fn catalog(themes_dir: Option<&Path>) -> Vec<Entry> {
    let mut all = bundled_entries();
    if let Some(d) = themes_dir {
        all.extend(folder_entries(d));
    }
    for root in extension_roots() {
        all.extend(extension_entries(&root));
    }
    all
}

type CatalogCache = Option<(Option<PathBuf>, std::sync::Arc<Vec<Entry>>)>;

static CACHE: std::sync::Mutex<CatalogCache> = std::sync::Mutex::new(None);

/// [`catalog`], read once and kept until [`invalidate_catalog`] (FEATB-11).
pub fn catalog_cached(themes_dir: Option<&Path>) -> std::sync::Arc<Vec<Entry>> {
    let mut g = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((dir, list)) = g.as_ref()
        && dir.as_deref() == themes_dir
    {
        return list.clone();
    }
    let list = std::sync::Arc::new(catalog(themes_dir));
    *g = Some((themes_dir.map(Path::to_path_buf), list.clone()));
    list
}

/// The cached catalog, when there is one for `themes_dir`; never reads the disk.
pub fn catalog_if_cached(themes_dir: Option<&Path>) -> Option<std::sync::Arc<Vec<Entry>>> {
    let g = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    g.as_ref()
        .filter(|(dir, _)| dir.as_deref() == themes_dir)
        .map(|(_, l)| l.clone())
}

/// Stores a catalog read elsewhere (a worker) as the cached one.
pub fn store_catalog(themes_dir: Option<&Path>, list: Vec<Entry>) -> std::sync::Arc<Vec<Entry>> {
    let list = std::sync::Arc::new(list);
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) =
        Some((themes_dir.map(Path::to_path_buf), list.clone()));
    list
}

/// Forgets the cached catalog (Reload Themes, Import).
pub fn invalidate_catalog() {
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// The theme `id` names, without listing everything.
pub fn find(themes_dir: Option<&Path>, id: &str) -> Option<Entry> {
    if let Some(name) = id.strip_prefix("bundled:") {
        return bundled_entries()
            .into_iter()
            .find(|e| e.label.eq_ignore_ascii_case(name));
    }
    if let Some(file) = id.strip_prefix("user:") {
        let lower = file.to_ascii_lowercase();
        if file.is_empty()
            || file.contains(['/', '\\'])
            || file.contains("..")
            || !(lower.ends_with(".json") || lower.ends_with(".jsonc"))
        {
            return None;
        }
        return user_entry(&themes_dir?.join(file));
    }
    if id.starts_with("ext:") {
        return extension_roots()
            .iter()
            .flat_map(|r| extension_entries(r))
            .find(|e| e.id == id);
    }
    None
}

/// Copies the theme file `src` (and the files it `include`s from beside or
/// below it) into `dir`; the path of the copy.
pub fn import_file(src: &Path, dir: &Path) -> Result<PathBuf, String> {
    let theme = VsTheme::load(src)?;
    if theme.colors.is_empty() && theme.rules.is_empty() {
        return Err(format!(
            "{} sets no colors: it is not a VS Code color theme.",
            src.display()
        ));
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("Could not make {}: {e}", dir.display()))?;
    copy_with_includes(src, dir, 0)
}

fn copy_with_includes(src: &Path, dir: &Path, depth: u32) -> Result<PathBuf, String> {
    let name = src.file_name().ok_or("No file name.")?;
    let dest = dir.join(name);
    let text = read_theme_file(src)?;
    if depth < 8
        && let Ok(Value::Object(o)) = serde_json::from_str::<Value>(&strip_jsonc(&text))
    {
        let here = src.parent().unwrap_or(Path::new("."));
        // An `include`d theme is copied with what it includes.
        if let Some(inc) = o.get("include").and_then(Value::as_str)
            && let Some(rel) = copyable_relative(inc)
        {
            let from = here.join(rel);
            if from.is_file()
                && let Some(sub) = dir.join(rel).parent()
            {
                let _ = std::fs::create_dir_all(sub);
                copy_with_includes(&from, sub, depth + 1)?;
            }
        }
        // A `tokenColors` file name is copied the same way.
        if let Some(Value::String(f)) = o.get("tokenColors")
            && let Some(rel) = copyable_relative(f)
        {
            let from = here.join(rel);
            if from.is_file()
                && let Some(sub) = dir.join(rel).parent()
            {
                let _ = std::fs::create_dir_all(sub);
                copy_file_keeping(&from, &sub.join(rel.file_name().unwrap_or_default()))?;
            }
        }
    }
    if src != dest {
        copy_file_keeping_text(&dest, &text)?;
    }
    Ok(dest)
}

/// `rel` when it stays below the including file (no `..`, no root).
fn copyable_relative(rel: &str) -> Option<&Path> {
    let rel = safe_relative(rel)?;
    if rel
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return None;
    }
    Some(rel)
}

fn copy_file_keeping(from: &Path, to: &Path) -> Result<(), String> {
    let text = read_theme_file(from)?;
    copy_file_keeping_text(to, &text)
}

/// Writes `text` to `dest`, but never over a different file of that name.
fn copy_file_keeping_text(dest: &Path, text: &str) -> Result<(), String> {
    if let Ok(old) = std::fs::read_to_string(dest) {
        if old == text {
            return Ok(());
        }
        let name = dest
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        return Err(format!(
            "A theme file named {name} is already in the themes folder. Rename the file you are importing, or remove the old one (View > Theme > Open Themes Folder)."
        ));
    }
    std::fs::write(dest, text).map_err(|e| format!("Could not write {}: {e}", dest.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r##"
    // A theme with comments and trailing commas.
    {
        "name": "Sample", /* block */
        "type": "dark",
        "colors": {
            "editor.background": "#101820",
            "editor.foreground": "#E0E0E0",
            "editor.selectionBackground": "#FF000080",
            "terminal.ansiRed": "#FF0000",
            "sideBar.background": "#202830", // trailing comma follows
        },
        "tokenColors": [
            { "settings": { "foreground": "#DDDDDD", "background": "#101820" } },
            { "scope": "keyword", "settings": { "foreground": "#FF0001" } },
            { "scope": ["keyword.control", "storage.type"], "settings": { "foreground": "#00FF02", "fontStyle": "bold italic" } },
            { "scope": "comment, string.comment", "settings": { "foreground": "#808080", "fontStyle": "italic" } },
            { "scope": "string", "settings": { "foreground": "#ABCDEF" } },
            { "scope": "string.quoted.double", "settings": { "foreground": "#ABCDE0" } },
        ],
        "semanticTokenColors": { "function": "#112233" },
    }
    "##;

    #[test]
    fn jsonc_comments_and_trailing_commas_are_dropped_but_not_inside_strings() {
        let s =
            strip_jsonc("{ \"a\": \"x // not a comment, ]\", /* c */ \"b\": [1, 2,], // end\n }");
        let v: Value = serde_json::from_str(&s).unwrap();
        assert_eq!(v["a"], "x // not a comment, ]");
        assert_eq!(v["b"], serde_json::json!([1, 2]));
    }

    #[test]
    fn colors_parse_with_alpha_and_blend() {
        assert_eq!(
            Rgba::parse("#fff"),
            Some(Rgba {
                r: 255,
                g: 255,
                b: 255,
                a: 255
            })
        );
        assert_eq!(Rgba::parse("#11223380").map(|c| c.a), Some(0x80));
        assert_eq!(Rgba::parse("red"), None);
        assert_eq!(Rgba::parse("#12345"), None);
        assert_eq!(
            Rgba::parse("#FF000080").unwrap().over((0, 0, 0)),
            (128, 0, 0)
        );
    }

    #[test]
    fn scope_matching_prefers_the_longest_selector_and_the_later_rule() {
        assert_eq!(selector_score("keyword", "keyword.control.rust"), Some(1));
        assert_eq!(
            selector_score("keyword.control", "keyword.control.rust"),
            Some(2)
        );
        assert_eq!(selector_score("keyword.contr", "keyword.control"), None);
        assert_eq!(
            selector_score("source.rust keyword.control", "keyword.control"),
            Some(2)
        );
        let t = VsTheme::parse(SAMPLE, None).unwrap();
        let fg = |s: &str| t.lookup(s).0.map(|c| (c.r, c.g, c.b));
        assert_eq!(fg("keyword.operator"), Some((0xFF, 0x00, 0x01)));
        assert_eq!(fg("keyword.control.flow"), Some((0x00, 0xFF, 0x02)));
        assert_eq!(fg("string.quoted.double.rust"), Some((0xAB, 0xCD, 0xE0)));
        assert_eq!(fg("string.quoted.single"), Some((0xAB, 0xCD, 0xEF)));
        assert_eq!(fg("entity.name.function"), None);
        assert_eq!(
            t.lookup("keyword.control").1,
            Some(FontStyle {
                bold: true,
                italic: true,
                ..FontStyle::default()
            })
        );
    }

    #[test]
    fn a_theme_becomes_editor_terminal_and_chrome_colours() {
        let t = VsTheme::parse(SAMPLE, None).unwrap();
        assert_eq!(t.name, "Sample");
        assert_eq!(t.kind(), Kind::Dark);
        let e = t.editor_theme();
        assert_eq!(e.background, Color::Rgb(0x10, 0x18, 0x20));
        assert_eq!(e.foreground, Color::Rgb(0xE0, 0xE0, 0xE0));
        // A translucent color is blended with the background.
        assert_eq!(e.selection, Color::Rgb(0x88, 0x0C, 0x10));
        let kw = e.token_style(TokenKind::ControlKeyword);
        assert_eq!(
            (kw.color, kw.bold, kw.italic),
            (Color::Rgb(0x00, 0xFF, 0x02), true, true)
        );
        assert_eq!(
            e.token_style(TokenKind::Keyword).color,
            Color::Rgb(0xFF, 0x00, 0x01),
            "keyword.other matches `keyword`"
        );
        assert_eq!(
            e.token_style(TokenKind::Comment).color,
            Color::Rgb(0x80, 0x80, 0x80)
        );
        assert!(e.token_style(TokenKind::Comment).italic);
        // Semantic colors win over the scopes.
        assert_eq!(
            e.token_style(TokenKind::Function).color,
            Color::Rgb(0x11, 0x22, 0x33)
        );
        // No rule: the editor's foreground.
        assert_eq!(e.token_style(TokenKind::Tag).color, e.foreground);
        assert_eq!(t.terminal_theme().ansi[1], (0xFF, 0, 0));
        let st = t.style();
        assert!(st.dark);
        assert_eq!(st.name, "VS Code: Sample");
        assert_eq!(
            st.color(SystemColor::BtnFace),
            Some(Color::Rgb(0x20, 0x28, 0x30))
        );
        assert_eq!(
            st.color(SystemColor::Window),
            Some(Color::Rgb(0x10, 0x18, 0x20))
        );
    }

    #[test]
    fn a_theme_without_colours_is_judged_by_its_background_and_gets_defaults() {
        let t = VsTheme::parse(
            r##"{ "colors": { "editor.background": "#FAFAFA" } }"##,
            None,
        )
        .unwrap();
        assert_eq!(t.kind(), Kind::Light);
        let e = t.editor_theme();
        assert_eq!(e.background, Color::Rgb(0xFA, 0xFA, 0xFA));
        assert_ne!(e.line_number, e.background);
        assert!(!t.style().dark);
    }

    #[test]
    fn include_is_resolved_relative_to_the_file_and_the_child_wins() {
        let dir = std::env::temp_dir().join(format!("vsc_include_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub/base.json"), r##"{ "name": "Base", "type": "light", "colors": { "editor.background": "#FFFFFF", "editor.foreground": "#111111" }, "tokenColors": [ { "scope": "keyword", "settings": { "foreground": "#0000FF" } } ] }"##).unwrap();
        std::fs::write(dir.join("child.json"), r##"{ "include": "./sub/base.json", "name": "Child", "colors": { "editor.foreground": "#222222" }, "tokenColors": [ { "scope": "keyword", "settings": { "foreground": "#00FF00" } }, ] }"##).unwrap();
        let t = VsTheme::load(&dir.join("child.json")).unwrap();
        assert_eq!(t.name, "Child");
        assert_eq!(t.kind(), Kind::Light);
        assert_eq!(t.colors["editor.background"].r, 255);
        assert_eq!(t.colors["editor.foreground"].r, 0x22);
        assert_eq!(t.lookup("keyword.other").0.map(|c| c.g), Some(0xFF));
        // Importing brings the included file along.
        let target = dir.join("themes");
        let copy = import_file(&dir.join("child.json"), &target).unwrap();
        assert!(copy.exists() && target.join("sub/base.json").exists());
        assert_eq!(VsTheme::load(&copy).unwrap().name, "Child");
        let listed = folder_entries(&target);
        assert_eq!(
            listed.iter().map(|e| e.label.as_str()).collect::<Vec<_>>(),
            ["Child"]
        );
        assert!(import_file(&dir.join("sub/nonexistent.json"), &target).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn extension_themes_are_listed_from_package_json() {
        let dir = std::env::temp_dir().join(format!("vsc_ext_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ext = dir.join("pub.cool-theme-1.0.0");
        std::fs::create_dir_all(ext.join("themes")).unwrap();
        std::fs::write(
            ext.join("package.json"),
            r##"{ "name": "cool", "contributes": { "themes": [
                { "label": "Cool Night", "uiTheme": "vs-dark", "path": "./themes/night.json" },
                { "label": "%light%", "uiTheme": "vs", "path": "./themes/day.json" },
                { "label": "Old", "uiTheme": "vs", "path": "./themes/old.tmTheme" }, ] } }"##,
        )
        .unwrap();
        std::fs::write(ext.join("package.nls.json"), r##"{ "light": "Cool Day" }"##).unwrap();
        std::fs::write(
            ext.join("themes/night.json"),
            r##"{ "colors": { "editor.background": "#000011" } }"##,
        )
        .unwrap();
        let list = extension_entries(&dir);
        assert_eq!(
            list.iter()
                .map(|e| (e.label.as_str(), e.kind))
                .collect::<Vec<_>>(),
            [("Cool Night", Kind::Dark), ("Cool Day", Kind::Light)]
        );
        assert_eq!(
            list[0].load().unwrap().editor_theme().background,
            Color::Rgb(0, 0, 0x11)
        );
        assert_eq!(list[0].id, "ext:pub.cool-theme-1.0.0:Cool Night");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_bundled_theme_loads_and_looks_like_its_kind() {
        for e in bundled_entries() {
            let t = e.load().unwrap_or_else(|err| panic!("{}: {err}", e.label));
            let ed = t.editor_theme();
            let Color::Rgb(r, g, b) = ed.background else {
                panic!()
            };
            assert_eq!(lum((r, g, b)) < 128.0, e.kind.is_dark(), "{}", e.label);
            assert_ne!(
                ed.token_style(TokenKind::Keyword).color,
                ed.foreground,
                "{} colors keywords",
                e.label
            );
            assert_ne!(
                ed.token_style(TokenKind::String).color,
                ed.token_style(TokenKind::Comment).color,
                "{}",
                e.label
            );
            let st = t.style();
            assert_eq!(st.dark, e.kind.is_dark());
            assert!(st.color(SystemColor::BtnFace).is_some());
        }
        assert_eq!(BUNDLED.len(), 6);
    }

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vsc_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn an_absolute_include_is_refused() {
        let dir = temp("abs");
        std::fs::write(
            dir.join("a.json"),
            r##"{ "include": "/etc/hostname", "colors": {} }"##,
        )
        .unwrap();
        assert!(VsTheme::load(&dir.join("a.json")).is_err());
        std::fs::write(
            dir.join("b.json"),
            r##"{ "include": "\\\\host\\share\\x.json" }"##,
        )
        .unwrap();
        assert!(VsTheme::load(&dir.join("b.json")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_include_outside_the_folder_is_refused() {
        let dir = temp("out");
        std::fs::create_dir_all(dir.join("themes")).unwrap();
        std::fs::write(
            dir.join("outside.json"),
            r##"{ "colors": { "editor.background": "#000000" } }"##,
        )
        .unwrap();
        std::fs::write(
            dir.join("themes/t.json"),
            r##"{ "include": "../outside.json" }"##,
        )
        .unwrap();
        let e = VsTheme::load(&dir.join("themes/t.json")).unwrap_err();
        assert!(e.contains("outside its folder"), "{e}");
        // An extension theme may reach up inside its own folder.
        assert!(VsTheme::load_within(&dir.join("themes/t.json"), Some(&dir)).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_huge_file_is_not_read() {
        let dir = temp("huge");
        let f = dir.join("big.json");
        std::fs::write(&f, " ".repeat(9 * 1024 * 1024)).unwrap();
        let e = VsTheme::load(&f).unwrap_err();
        assert!(e.contains("larger than 8 MB"), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn import_does_not_overwrite_another_theme() {
        let dir = temp("imp");
        let themes = dir.join("themes");
        std::fs::create_dir_all(&themes).unwrap();
        std::fs::write(
            themes.join("x.json"),
            r##"{ "colors": { "editor.background": "#000000" } }"##,
        )
        .unwrap();
        let src = dir.join("x.json");
        std::fs::write(
            &src,
            r##"{ "colors": { "editor.background": "#FFFFFF" } }"##,
        )
        .unwrap();
        let e = import_file(&src, &themes).unwrap_err();
        assert!(e.contains("already in the themes folder"), "{e}");
        assert!(
            std::fs::read_to_string(themes.join("x.json"))
                .unwrap()
                .contains("#000000")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn import_copies_the_token_color_file() {
        let dir = temp("tok");
        let themes = dir.join("themes");
        std::fs::write(
            dir.join("rules.json"),
            r##"[ { "scope": "keyword", "settings": { "foreground": "#FF0000" } } ]"##,
        )
        .unwrap();
        std::fs::write(
            dir.join("t.json"),
            r##"{ "colors": { "editor.background": "#000000" }, "tokenColors": "rules.json" }"##,
        )
        .unwrap();
        let copy = import_file(&dir.join("t.json"), &themes).unwrap();
        assert!(themes.join("rules.json").is_file());
        assert!(VsTheme::load(&copy).unwrap().lookup("keyword").0.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn find_user_reads_one_file() {
        let dir = temp("find");
        std::fs::write(
            dir.join("good.json"),
            r##"{ "colors": { "editor.background": "#000000" } }"##,
        )
        .unwrap();
        std::fs::write(dir.join("bad.json"), "not json").unwrap();
        assert!(find(Some(&dir), "user:good.json").is_some());
        assert!(find(Some(&dir), "user:bad.json").is_none());
        assert!(find(Some(&dir), "user:../x.json").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_cached_catalog_is_reused() {
        invalidate_catalog();
        let a = catalog_cached(None);
        let b = catalog_cached(None);
        assert!(std::sync::Arc::ptr_eq(&a, &b));
        invalidate_catalog();
        let c = catalog_cached(None);
        assert!(!std::sync::Arc::ptr_eq(&a, &c));
    }
}
