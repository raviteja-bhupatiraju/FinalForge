//! View > Theme: the IDE's light or dark look (Light, Dark, Follow
//! System), on CCL styles (`ccl::styles`).  The choice persists in the
//! settings (`feature.theme.mode`); `FINAL_FORGE_THEME=light|dark|system`
//! overrides it for one run.  The desktop's high contrast mode wins while
//! it is on (CCL's style manager follows it).
//!
//! The style is set before the IDE window is made ([`apply_startup_theme`],
//! from `main`), so native controls get the dark look from the start.  The
//! code editors switch to the Dark+ colors with a dark theme (or with
//! Tools > Options > Editor > Dark colors), the terminal follows, and
//! every feature hears `IdeEvent::SettingsChanged` to repaint what it
//! colors itself (decorations, trees).
//!
//! VS Code themes (`crate::vsctheme`) are a fourth kind of choice: the
//! bundled ones, the `.json` files in the `themes` folder beside the
//! settings file, and the themes of the VS Code extensions installed on
//! the machine.  A chosen one sets a CCL style made from its workbench
//! colors (the chrome), the editors' colors and the terminal's palette;
//! the setting `theme.mode` then reads `vsc:<id>`.  The tool bar's color
//! theme box, View > Theme and the setting are one state: `ThemeChoice`.
//!
//! The form being designed keeps its project's style, not the IDE's (the
//! design host carries `StyleName`): see [`project_style_of`].

use std::path::{Path, PathBuf};
use std::rc::Rc;

use super::*;
use crate::vsctheme::{self, Entry, Group};
use ccl::comctrls::{ToolButton, ToolButtonStyle};
use ccl::extra::{EditorTheme, TerminalTheme};
use ccl::styles::StyleManager;

pub const LIGHT: &str = "View.Theme.Light";
pub const DARK: &str = "View.Theme.Dark";
pub const SYSTEM: &str = "View.Theme.System";
pub const HC_LIGHT: &str = "View.Theme.HighContrastLight";
pub const HC_DARK: &str = "View.Theme.HighContrastDark";
pub const CHOOSE: &str = "View.Theme.Choose";
pub const IMPORT: &str = "View.Theme.Import";
pub const FOLDER: &str = "View.Theme.OpenFolder";
pub const RELOAD: &str = "View.Theme.Reload";
/// Prefix of a VS Code theme's id in the `theme.mode` setting.
pub const CUSTOM_PREFIX: &str = "vsc:";

/// The settings key.
pub const SETTING: &str = "theme.mode";

const COMMANDS: &[CommandSpec] = &[
    CommandSpec::new(LIGHT, "&Light")
        .menu("&View/T&heme")
        .group(10)
        .check(),
    CommandSpec::new(DARK, "&Dark")
        .menu("&View/T&heme")
        .group(10)
        .check(),
    CommandSpec::new(SYSTEM, "Follow &System")
        .menu("&View/T&heme")
        .group(20)
        .check(),
    CommandSpec::new(HC_LIGHT, "High &Contrast Light")
        .menu("&View/T&heme")
        .group(30)
        .check(),
    CommandSpec::new(HC_DARK, "High Contrast Dar&k")
        .menu("&View/T&heme")
        .group(30)
        .check(),
    CommandSpec::new(CHOOSE, "&Choose Theme...")
        .menu("&View/T&heme")
        .group(5),
    CommandSpec::new(IMPORT, "&Import VS Code Theme...")
        .menu("&View/T&heme")
        .group(40),
    CommandSpec::new(FOLDER, "Open Themes &Folder")
        .menu("&View/T&heme")
        .group(40),
    CommandSpec::new(RELOAD, "&Reload Themes")
        .menu("&View/T&heme")
        .group(40),
    CommandSpec::new(PROJECT_STYLE, "Application &Style...")
        .menu("&Project")
        .group(30),
];

/// The IDE theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    Light,
    Dark,
    /// The desktop's light/dark setting.
    System,
    /// The IDE's own high contrast themes (`crate::a11y::themes`).
    HighContrastLight,
    HighContrastDark,
}

impl ThemeMode {
    pub fn parse(s: &str) -> Option<ThemeMode> {
        match s.trim().to_ascii_lowercase().as_str() {
            "light" => Some(ThemeMode::Light),
            "dark" => Some(ThemeMode::Dark),
            "system" | "auto" => Some(ThemeMode::System),
            "hc-light" => Some(ThemeMode::HighContrastLight),
            "hc-dark" => Some(ThemeMode::HighContrastDark),
            _ => None,
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            ThemeMode::Light => "light",
            ThemeMode::Dark => "dark",
            ThemeMode::System => "system",
            ThemeMode::HighContrastLight => "hc-light",
            ThemeMode::HighContrastDark => "hc-dark",
        }
    }
    /// The CCL style it sets.
    pub fn style(self) -> &'static str {
        match self {
            ThemeMode::Light => ccl::styles::NATIVE,
            ThemeMode::Dark => dark_style(),
            ThemeMode::System => ccl::styles::SYSTEM,
            ThemeMode::HighContrastLight => crate::a11y::themes::LIGHT_NAME,
            ThemeMode::HighContrastDark => crate::a11y::themes::DARK_NAME,
        }
    }
    fn command(self) -> &'static str {
        match self {
            ThemeMode::Light => LIGHT,
            ThemeMode::Dark => DARK,
            ThemeMode::System => SYSTEM,
            ThemeMode::HighContrastLight => HC_LIGHT,
            ThemeMode::HighContrastDark => HC_DARK,
        }
    }
}

/// The dark style of the platform the IDE runs on.
pub fn dark_style() -> &'static str {
    if cfg!(windows) {
        "Windows11 Dark"
    } else {
        "Adwaita Dark"
    }
}

/// Registers the bundled styles (once per thread).
pub fn register_styles() {
    if !StyleManager::is_registered("Windows11 Dark") {
        ccl::styles::bundled::register_all();
    }
    crate::a11y::themes::register();
}

/// What the theme setting names: one of the IDE's own looks or a VS Code
/// theme (by its catalog id).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThemeChoice {
    Mode(ThemeMode),
    Custom(String),
}

impl ThemeChoice {
    /// The setting's value (`dark`, `vsc:bundled:Monokai`).
    pub fn parse(s: &str) -> Option<ThemeChoice> {
        match s.trim().strip_prefix(CUSTOM_PREFIX) {
            Some(id) if !id.is_empty() => Some(ThemeChoice::Custom(id.to_string())),
            Some(_) => None,
            None => ThemeMode::parse(s).map(ThemeChoice::Mode),
        }
    }
    pub fn key(&self) -> String {
        match self {
            ThemeChoice::Mode(m) => m.key().to_string(),
            ThemeChoice::Custom(id) => format!("{CUSTOM_PREFIX}{id}"),
        }
    }
}

/// The folder the user drops theme files into: `themes` beside the settings file.
pub fn themes_dir_of(settings_file: Option<&Path>) -> Option<PathBuf> {
    settings_file?.parent().map(|p| p.join("themes"))
}

/// A VS Code theme in effect.
pub struct Custom {
    pub id: String,
    pub name: String,
    pub dark: bool,
    pub editor: EditorTheme,
    pub terminal: TerminalTheme,
}

thread_local! {
    static CUSTOM: std::cell::RefCell<Option<Rc<Custom>>> = const { std::cell::RefCell::new(None) };
    /// A switch is running and restyles itself once.
    static SWITCHING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The VS Code theme in effect (`None`: one of the IDE's own looks).
pub fn custom() -> Option<Rc<Custom>> {
    CUSTOM.with(|c| c.borrow().clone())
}

/// The editors' colors of the VS Code theme in effect.
pub fn custom_editor_theme() -> Option<EditorTheme> {
    custom().map(|c| c.editor.clone())
}

/// Makes `entry` the look of the IDE (nothing changes when it cannot be read).
pub fn apply_entry(app: &mut App, entry: &Entry) -> Result<(), String> {
    let theme = entry
        .load()
        .map_err(|e| format!("Could not load the theme {}: {e}", entry.label))?;
    let style = theme.style();
    let name = style.name.clone();
    let custom = Custom {
        id: entry.id.clone(),
        name: entry.label.clone(),
        dark: style.dark,
        editor: theme.editor_theme(),
        terminal: theme.terminal_theme(),
    };
    StyleManager::register_style(style);
    CUSTOM.with(|c| *c.borrow_mut() = Some(Rc::new(custom)));
    if app.set_style(&name) {
        Ok(())
    } else {
        Err(format!("The style {name} is not known."))
    }
}

/// Applies `choice`; `themes_dir`: where the user's theme files are.
pub fn apply_choice(
    app: &mut App,
    themes_dir: Option<&Path>,
    choice: &ThemeChoice,
) -> Result<(), String> {
    match choice {
        ThemeChoice::Mode(m) => {
            CUSTOM.with(|c| *c.borrow_mut() = None);
            apply_mode(app, *m);
            Ok(())
        }
        ThemeChoice::Custom(id) => {
            let entry = vsctheme::find(themes_dir, id)
                .ok_or_else(|| format!("The theme {id} was not found."))?;
            apply_entry(app, &entry)
        }
    }
}

/// The theme `FINAL_FORGE_THEME` asks for (a mode, `vsc:<id>` or a
/// theme's name), else the settings file's.
pub fn startup_choice(settings_file: Option<&Path>) -> ThemeChoice {
    if let Ok(v) = std::env::var("FINAL_FORGE_THEME") {
        if let Some(c) = ThemeChoice::parse(&v) {
            return c;
        }
        let dir = themes_dir_of(settings_file);
        if let Some(e) = vsctheme::catalog(dir.as_deref())
            .into_iter()
            .find(|e| e.label.eq_ignore_ascii_case(v.trim()))
        {
            return ThemeChoice::Custom(e.id);
        }
    }
    settings_file
        .filter(|f| f.exists())
        .map(super::super::Settings::load)
        .and_then(|s| s.features.get(SETTING).and_then(ThemeChoice::parse))
        .unwrap_or(ThemeChoice::Mode(ThemeMode::Light))
}

/// The theme `FINAL_FORGE_THEME` asks for, else the settings file's (a
/// VS Code theme counts as light).
pub fn startup_mode(settings_file: Option<&Path>) -> ThemeMode {
    match startup_choice(settings_file) {
        ThemeChoice::Mode(m) => m,
        ThemeChoice::Custom(_) => ThemeMode::Light,
    }
}

/// Notes whether the terminal widgetset is in use with dark colors (call before the window is made).
pub fn follow_terminal(app: &App) {
    let terminal = app.widgetset_name() == "tui" && app.dark_mode();
    TERMINAL_DARK.with(|t| t.set(terminal));
}

/// Whether the IDE paints dark: a dark CCL style, or a terminal with dark colors.
pub fn ide_dark() -> bool {
    StyleManager::is_dark() || TERMINAL_DARK.with(|t| t.get())
}

/// Sets the IDE's style before its window is made (from `main`).
pub fn apply_startup_theme(app: &mut App, settings_file: Option<&Path>) -> ThemeMode {
    follow_terminal(app);
    let choice = startup_choice(settings_file);
    let dir = themes_dir_of(settings_file);
    if apply_choice(app, dir.as_deref(), &choice).is_err() {
        apply_mode(app, ThemeMode::Light);
        return ThemeMode::Light;
    }
    match (choice, custom()) {
        (ThemeChoice::Mode(m), _) => m,
        (_, Some(c)) if c.dark => ThemeMode::Dark,
        _ => ThemeMode::Light,
    }
}

/// Sets the style of `mode`.
pub fn apply_mode(app: &mut App, mode: ThemeMode) -> bool {
    register_styles();
    app.set_style(mode.style())
}

/// The style the form being designed paints with: the project's
/// application style (Project > Application Style, kept in its
/// `main.rs`), else the platform's colors.
pub fn project_style_of(ide: &Ide) -> String {
    ide.project_root
        .as_ref()
        .and_then(|d| std::fs::read_to_string(d.join("src").join("main.rs")).ok())
        .and_then(|m| crate::designer::style_text::style_of(&m))
        .unwrap_or_else(|| ccl::styles::NATIVE.to_string())
}

thread_local! {
    /// The terminal widgetset is in use and its colors are dark: the IDE's own panel colors go dark with it
    /// although no CCL style is set (the terminal paints the system colors itself).
    static TERMINAL_DARK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The light color each IDE control with an explicit color of its
    /// own (header strips, the start page) was made with.
    static LIGHT_COLORS: std::cell::RefCell<std::collections::HashMap<ComponentId, Color>> = std::cell::RefCell::new(std::collections::HashMap::new());
    /// Likewise their font colors.
    static LIGHT_FONTS: std::cell::RefCell<std::collections::HashMap<ComponentId, Color>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

/// Gives the IDE's controls with an RGB color of their own (header
/// strips, panels of the start page and the tool windows) the dark
/// variant of it in a dark theme and their own color back in a light one.
/// The form being designed is left alone.
pub fn adapt_panel_colors(ide: &Ide, app: &mut App) {
    // A set: the designed form can hold thousands of controls.
    let mut skip: std::collections::HashSet<ComponentId> = ide
        .host
        .map(|h| app.descendants(h.id()).into_iter().collect())
        .unwrap_or_default();
    // Colors the assistant takes from its own palette (the mode badge).
    skip.extend(ide.assistant_own_colors());
    let dark = ide_dark();
    for id in ide_controls(ide, app) {
        if skip.contains(&id) || ide.host.is_some_and(|h| h.id() == id) {
            continue;
        }
        let Some(c) = app.control(id) else { continue };
        let (color, parent) = (c.ctl().color(), c.ctl().parent_color);
        let (font_color, parent_font) = (c.ctl().font().color, c.ctl().parent_font());
        if !parent && matches!(color, Color::Rgb(..)) {
            let light = LIGHT_COLORS.with(|m| *m.borrow_mut().entry(id).or_insert(color));
            let want = if dark {
                ccl::styles::adapt_dark(light)
            } else {
                light
            };
            if want != color
                && let Some(c) = app.control_mut(id)
            {
                c.ctl_mut().set_color(want);
            }
        }
        // Text in a color of its own (the start page's links and notes).
        if !parent_font && matches!(font_color, Color::Rgb(..)) {
            let light = LIGHT_FONTS.with(|m| *m.borrow_mut().entry(id).or_insert(font_color));
            let want = if dark {
                ccl::styles::adapt_dark(light)
            } else {
                light
            };
            if want != font_color
                && let Some(c) = app.control_mut(id)
            {
                let f = Font {
                    color: want,
                    ..c.ctl().font().clone()
                };
                c.ctl_mut().set_font(f);
            }
        }
    }
}

impl Ide {
    /// Whether the code editors (and the terminal, the debugger's line
    /// colors) use dark colors: Tools > Options > Editor > Dark colors,
    /// or a dark IDE theme.
    pub fn dark_editors(&self) -> bool {
        self.settings.editor.dark || ide_dark()
    }

    /// The design host carries the project's style (`StyleName`): the form
    /// being designed paints as the program will, whatever the IDE's theme.
    pub fn apply_design_style(&mut self, app: &mut App) {
        let Some(host) = self.host else { return };
        register_project_style_file(self);
        let style = project_style_of(self);
        if app
            .control(host)
            .is_some_and(|c| c.ctl().style_name() == style)
        {
            return;
        }
        if let Some(c) = app.control_mut(host) {
            c.ctl_mut().set_style_name(style);
        }
        for id in app.descendants(host.id()) {
            app.invalidate(id);
        }
        StyleManager::reapply_native(app);
    }

    /// Project > Application Style: sets (`Some`) or removes the style
    /// block of the open Rust project's `main.rs` and the cargo feature it
    /// needs; the designer repaints in it.  `Err`: why nothing changed.
    pub fn set_project_style(&mut self, app: &mut App, style: Option<&str>) -> Result<(), String> {
        let dir = self
            .current_project(app)
            .ok_or("The application style is a project's: open one first.")?;
        let main = dir.join("src").join("main.rs");
        let manifest = dir.join("Cargo.toml");
        if !manifest.exists() || !main.exists() {
            return Err(
                "The application style is a Rust project's (its src/main.rs sets it).".into(),
            );
        }
        self.flush_doc(app, &main).then_some(()).ok_or_else(|| {
            format!(
                "{} has unsaved changes that could not be saved; nothing was changed in it.",
                main.display()
            )
        })?;
        let text = std::fs::read_to_string(&main).map_err(|e| e.to_string())?;
        if !crate::designer::project::is_managed(&text) {
            return Err("src/main.rs has no Final Forge markers: set the style there yourself (app.set_style).".into());
        }
        if let Some(new) = crate::designer::style_text::with_style(&text, style) {
            ccl::fsutil::write_atomic(&main, new)
                .map_err(|e| format!("Could not change {}: {e}", main.display()))?;
            self.reload_doc(app, &main);
        }
        self.flush_doc(app, &manifest)
            .then_some(())
            .ok_or_else(|| {
                format!(
                    "{} has unsaved changes that could not be saved; nothing was changed in it.",
                    manifest.display()
                )
            })?;
        if let Ok(m) = std::fs::read_to_string(&manifest) {
            let features = crate::designer::codegen::project_features(&dir, &main, &m);
            if let Some(m) = crate::designer::codegen::lean_ccl_dependency(&m, &features) {
                ccl::fsutil::write_atomic(&manifest, m)
                    .map_err(|e| format!("Could not change {}: {e}", manifest.display()))?;
                self.reload_doc(app, &manifest);
            }
        }
        self.apply_design_style(app);
        Ok(())
    }
}

/// Registers the style file the open project compiles in (made with the
/// Style Designer), so that the designer can paint the form in it.
pub fn register_project_style_file(ide: &Ide) {
    let Some(file) = ide
        .project_root
        .as_deref()
        .and_then(crate::designer::style_designer::project_style_file)
    else {
        return;
    };
    if let Ok(st) = ccl::styles::Style::load(&file) {
        let changed = StyleManager::style(&st.name).is_none_or(|old| *old != st);
        if changed {
            StyleManager::register_style(st);
        }
    }
}

impl Ide {
    /// Tools > Style Designer > Use in Project: writes `style` to the
    /// open Rust project's `styles/` folder and makes it the application
    /// style (`src/main.rs` compiles it in and sets it); the designer
    /// repaints in it.  `Ok`: the style file.
    pub fn use_style_in_project(
        &mut self,
        app: &mut App,
        style: &ccl::styles::Style,
    ) -> Result<std::path::PathBuf, String> {
        let dir = self
            .current_project(app)
            .ok_or("Open a Rust project first: the application style is a project's.")?;
        let main = dir.join("src").join("main.rs");
        let manifest = dir.join("Cargo.toml");
        if !manifest.exists() || !main.exists() {
            return Err(
                "The application style is a Rust project's (its src/main.rs sets it).".into(),
            );
        }
        self.flush_doc(app, &main).then_some(()).ok_or_else(|| {
            format!(
                "{} has unsaved changes that could not be saved; nothing was changed in it.",
                main.display()
            )
        })?;
        let file = crate::designer::style_designer::write_into_project(&dir, style)?;
        self.reload_doc(app, &main);
        self.reload_doc(app, &file);
        self.flush_doc(app, &manifest)
            .then_some(())
            .ok_or_else(|| {
                format!(
                    "{} has unsaved changes that could not be saved; nothing was changed in it.",
                    manifest.display()
                )
            })?;
        if let Ok(m) = std::fs::read_to_string(&manifest) {
            let features = crate::designer::codegen::project_features(&dir, &main, &m);
            if let Some(m) = crate::designer::codegen::lean_ccl_dependency(&m, &features) {
                ccl::fsutil::write_atomic(&manifest, m)
                    .map_err(|e| format!("Could not change {}: {e}", manifest.display()))?;
                self.reload_doc(app, &manifest);
            }
        }
        // Registering forgets the palettes picked for the old one.
        StyleManager::register_style(style.clone());
        self.apply_design_style(app);
        if let Some(host) = self.host {
            for id in app.descendants(host.id()) {
                app.invalidate(id);
            }
        }
        Ok(file)
    }
}

pub const PROJECT_STYLE: &str = "Project.ApplicationStyle";

#[derive(Default)]
pub struct ThemeFeature {
    /// The handler of style changes is installed.
    hooked: bool,
    /// The number of components when the panels were last adapted: pages
    /// made later (the start page, an editor's breadcrumbs) are adapted
    /// on the next idle tick.
    seen: usize,
    /// The tool bar's palette button, which opens the theme list with a swatch per theme.
    button: Option<Handle<ToolButton>>,
    /// The tool bar's theme drop-down: the same list, the current theme shown.
    combo: Option<Handle<ccl::stdctrls::ComboBox>>,
    entries: Vec<Entry>,
    rows: Vec<Row>,
    /// The text of each row (a heading reads `-- Built-in --`).
    labels: Vec<String>,
    /// The row of the current choice.
    shown: Option<usize>,
    /// Swatch colors (background, accent) per theme id.
    swatches: std::collections::HashMap<String, ([u8; 3], [u8; 3])>,
}

/// A row of the color theme box.
#[derive(Clone, Debug, PartialEq)]
enum Row {
    Header,
    Mode(ThemeMode),
    /// An index into `entries`.
    Theme(usize),
}

const MODES: [(ThemeMode, &str); 5] = [
    (ThemeMode::Light, "Light"),
    (ThemeMode::Dark, "Dark"),
    (ThemeMode::System, "Follow System"),
    (ThemeMode::HighContrastLight, "High Contrast Light"),
    (ThemeMode::HighContrastDark, "High Contrast Dark"),
];

impl ThemeFeature {
    /// The choice in the settings (`Light` when none).
    fn choice(ide: &Ide) -> ThemeChoice {
        ide.feature_setting(SETTING)
            .and_then(ThemeChoice::parse)
            .unwrap_or(ThemeChoice::Mode(ThemeMode::Light))
    }

    fn themes_dir(ide: &Ide) -> Option<PathBuf> {
        themes_dir_of(ide.settings_file.as_deref())
    }

    fn sync_checks(ide: &mut Ide, app: &mut App, choice: &ThemeChoice) {
        for (m, _) in MODES {
            ide.set_command_checked(
                app,
                IdeCommand::Ext(ExtCommand(m.command())),
                *choice == ThemeChoice::Mode(m),
            );
        }
    }

    /// Lists the themes again (bundled, the themes folder, the extensions)
    /// and fills the box.
    ///
    /// FEATB-11: the catalog is read on a worker (it parses the themes folder and every
    /// VS Code extension's `package.json`); the box shows the bundled themes meanwhile.
    fn rebuild(&mut self, ide: &mut Ide, app: &mut App) {
        let dir = Self::themes_dir(ide);
        vsctheme::invalidate_catalog();
        self.entries = vsctheme::bundled_entries();
        self.fill(ide, app);
        let me = ide.component_id();
        let work_dir = dir.clone();
        ccl::par::spawn_ui(
            app,
            "themes",
            move || vsctheme::catalog(work_dir.as_deref()),
            move |app, entries| {
                features::with_feature::<ThemeFeature, _>(app, me, |f, ide, app| {
                    // The themes folder may have changed meanwhile: only the answer to the
                    // current question is kept.
                    if Self::themes_dir(ide) == dir {
                        vsctheme::store_catalog(dir.as_deref(), entries.clone());
                        f.entries = entries;
                        f.fill(ide, app);
                    }
                });
            },
        );
    }

    /// [`Self::rebuild`] on the calling thread, for Reload and Import (the caller needs the
    /// list at once).
    fn rebuild_now(&mut self, ide: &mut Ide, app: &mut App) {
        let dir = Self::themes_dir(ide);
        vsctheme::invalidate_catalog();
        let list = vsctheme::catalog(dir.as_deref());
        self.entries = vsctheme::store_catalog(dir.as_deref(), list).to_vec();
        self.fill(ide, app);
    }

    /// Fills the box from `entries`.
    fn fill(&mut self, ide: &mut Ide, app: &mut App) {
        self.rows.clear();
        let mut texts: Vec<String> = Vec::new();
        let header = |rows: &mut Vec<Row>, texts: &mut Vec<String>, t: &str| {
            rows.push(Row::Header);
            texts.push(format!("-- {t} --"));
        };
        header(&mut self.rows, &mut texts, "Built-in");
        for (m, t) in MODES {
            self.rows.push(Row::Mode(m));
            texts.push(t.to_string());
        }
        type ThemeGroup = (&'static str, fn(&Entry) -> bool);
        let groups: [ThemeGroup; 3] = [
            ("Light themes", |e| {
                e.group == Group::Bundled && !e.kind.is_dark()
            }),
            ("Dark themes", |e| {
                e.group == Group::Bundled && e.kind.is_dark()
            }),
            ("Imported", |e| e.group != Group::Bundled),
        ];
        let mut label_count: std::collections::HashMap<&str, usize> =
            std::collections::HashMap::new();
        for e in &self.entries {
            *label_count.entry(e.label.as_str()).or_default() += 1;
        }
        for (title, pick) in groups {
            let idx: Vec<usize> = (0..self.entries.len())
                .filter(|i| pick(&self.entries[*i]))
                .collect();
            if idx.is_empty() {
                continue;
            }
            header(&mut self.rows, &mut texts, title);
            for i in idx {
                let e = &self.entries[i];
                let dup = label_count.get(e.label.as_str()).copied().unwrap_or(0) > 1;
                let mark = if e.group == Group::Bundled {
                    ""
                } else if e.kind.is_dark() {
                    "  (dark)"
                } else {
                    "  (light)"
                };
                let text = if dup && !e.detail.is_empty() {
                    format!("{}  [{}]", e.label, e.detail)
                } else {
                    format!("{}{}", e.label, if dup { mark } else { "" })
                };
                self.rows.push(Row::Theme(i));
                texts.push(text);
            }
        }
        self.labels = texts;
        if let Some(c) = self
            .combo
            .filter(|c| app.get::<ccl::stdctrls::ComboBox>(c.id()).is_some())
        {
            app[c].items_mut().set_from_vec(self.labels.clone());
        }
        self.sync_combo(ide, app);
    }

    /// The tool bar's theme button names the choice in the settings.
    fn sync_combo(&mut self, ide: &Ide, app: &mut App) {
        let choice = Self::choice(ide);
        let at = self.rows.iter().position(|r| match (r, &choice) {
            (Row::Mode(m), ThemeChoice::Mode(c)) => m == c,
            (Row::Theme(i), ThemeChoice::Custom(id)) => self.entries[*i].id == *id,
            _ => false,
        });
        self.shown = at;
        if let Some(c) = self
            .combo
            .filter(|c| app.get::<ccl::stdctrls::ComboBox>(c.id()).is_some())
        {
            let index = at.map_or(-1, |i| i as i32);
            if app[c].item_index() != index {
                app[c].set_item_index(index);
            }
        }
        if let Some(b) = self
            .button
            .filter(|b| app.get::<ToolButton>(b.id()).is_some())
        {
            let name = at
                .and_then(|i| self.labels.get(i))
                .cloned()
                .unwrap_or_default();
            app[b].ctl.set_hint(if name.is_empty() {
                "Color theme: pick a theme (View > Theme)".to_string()
            } else {
                format!("Color theme: {name}. Click to pick another (View > Theme)")
            });
        }
    }

    /// The text of the rows of the theme list and the row of the current choice.
    pub fn theme_rows(&self) -> (&[String], Option<&str>) {
        (
            &self.labels,
            self.shown
                .and_then(|i| self.labels.get(i))
                .map(String::as_str),
        )
    }

    /// The box's row `i` was picked.
    fn picked(&mut self, ide: &mut Ide, app: &mut App, i: i32) {
        match usize::try_from(i)
            .ok()
            .and_then(|i| self.rows.get(i))
            .cloned()
        {
            Some(Row::Mode(m)) => self.select(ide, app, ThemeChoice::Mode(m)),
            Some(Row::Theme(k)) => {
                let id = self.entries[k].id.clone();
                self.select(ide, app, ThemeChoice::Custom(id));
            }
            // A heading: back to the current choice.
            _ => self.sync_combo(ide, app),
        }
    }

    /// Switches to `choice`: applied, remembered, shown everywhere.
    pub fn select(&mut self, ide: &mut Ide, app: &mut App, choice: ThemeChoice) {
        let dir = Self::themes_dir(ide);
        SWITCHING.with(|s| s.set(true));
        let r = apply_choice(app, dir.as_deref(), &choice);
        SWITCHING.with(|s| s.set(false));
        if let Err(e) = r {
            ide.set_status(app, e);
            self.sync_combo(ide, app);
            return;
        }
        ide.set_feature_setting(app, SETTING, choice.key());
        Self::sync_checks(ide, app, &choice);
        restyle(ide, app);
        self.sync_combo(ide, app);
        let what = match &choice {
            ThemeChoice::Mode(ThemeMode::Light) => "Light theme.".to_string(),
            ThemeChoice::Mode(ThemeMode::Dark) => "Dark theme.".to_string(),
            ThemeChoice::Mode(ThemeMode::System) => {
                "The theme follows the system's light or dark setting.".to_string()
            }
            ThemeChoice::Mode(ThemeMode::HighContrastLight) => {
                "High contrast light theme.".to_string()
            }
            ThemeChoice::Mode(ThemeMode::HighContrastDark) => {
                "High contrast dark theme.".to_string()
            }
            ThemeChoice::Custom(_) => format!(
                "Theme {}.",
                custom().map(|c| c.name.clone()).unwrap_or_default()
            ),
        };
        ide.set_status(app, what);
    }

    /// Applies the theme the settings name (an import or a profile switch replaced them).
    pub fn apply_settings_choice(&mut self, ide: &mut Ide, app: &mut App) {
        let choice = Self::choice(ide);
        self.select(ide, app, choice);
    }

    /// View > Theme > Choose Theme...: a pick list of everything.
    fn choose(&mut self, ide: &mut Ide, app: &mut App) {
        let current = Self::choice(ide);
        let texts: Vec<(usize, String)> = {
            let items: Vec<String> = self.labels.clone();
            self.rows
                .iter()
                .enumerate()
                .filter(|(_, r)| **r != Row::Header)
                .map(|(i, _)| (i, items.get(i).cloned().unwrap_or_default()))
                .collect()
        };
        let cur_row = texts
            .iter()
            .position(|(i, _)| match (&self.rows[*i], &current) {
                (Row::Mode(m), ThemeChoice::Mode(c)) => m == c,
                (Row::Theme(k), ThemeChoice::Custom(id)) => self.entries[*k].id == *id,
                _ => false,
            });
        let list: Vec<String> = texts
            .iter()
            .enumerate()
            .map(|(n, (_, t))| {
                if Some(n) == cur_row {
                    format!("{t}  (current)")
                } else {
                    t.clone()
                }
            })
            .collect();
        let Some(n) = quick_pick_dialog(
            app,
            "Color Theme",
            "Pick a theme (the choice is remembered)",
            list,
            false,
        ) else {
            return;
        };
        let row = texts[n].0;
        self.picked(ide, app, row as i32);
    }

    /// View > Theme > Import VS Code Theme...: copies a theme file into the themes folder and uses it.
    fn import(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(dir) = Self::themes_dir(ide) else {
            ide.set_status(app, "There is no settings folder to keep the theme in.");
            return;
        };
        let Some(file) = crate::designer::data_editors::pick_file(
            app,
            "Import VS Code Theme",
            "Theme files (*.json;*.jsonc)|*.json;*.jsonc|All files (*.*)|*.*",
            "",
        ) else {
            return;
        };
        match vsctheme::import_file(Path::new(&file), &dir) {
            Ok(copy) => {
                self.rebuild_now(ide, app);
                let name = copy
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.select(ide, app, ThemeChoice::Custom(format!("user:{name}")));
            }
            Err(e) => ide.set_status(app, e),
        }
    }

    /// View > Theme > Open Themes Folder.
    fn open_folder(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(dir) = Self::themes_dir(ide) else {
            ide.set_status(app, "There is no settings folder.");
            return;
        };
        let _ = std::fs::create_dir_all(&dir);
        let mut cmd = if cfg!(windows) {
            std::process::Command::new("explorer")
        } else if cfg!(target_os = "macos") {
            std::process::Command::new("open")
        } else {
            std::process::Command::new("xdg-open")
        };
        match cmd.arg(&dir).spawn() {
            Ok(_) => ide.set_status(
                app,
                format!(
                    "Drop VS Code theme .json files into {}, then View > Theme > Reload Themes.",
                    dir.display()
                ),
            ),
            Err(e) => ide.set_status(app, format!("Could not open {}: {e}", dir.display())),
        }
    }

    /// The tool bar's theme button (once): a palette icon that opens the
    /// grouped theme list with a color swatch per theme.
    fn build_toolbar(&mut self, ide: &mut Ide, app: &mut App) {
        let (Some(tb), None) = (ide.toolbar, self.button) else {
            return;
        };
        let me = ide.component_id();
        let div = app.create_control::<ToolButton>(Some(me), tb.id());
        app[div].style = ToolButtonStyle::Divider;
        let combo = app.create_control::<ccl::stdctrls::ComboBox>(Some(me), tb.id());
        {
            let c = &mut app[combo];
            c.set_style(ccl::stdctrls::ComboBoxStyle::DropDownList);
            c.ctl.set_size(200, 22);
            c.ctl
                .set_hint("Color theme: pick a theme from the list (View > Theme)");
            c.ctl.set_show_hint(true);
            c.ctl.set_accessible_name("Color theme");
            c.on_select.set(move |app, sender, _| {
                let i = sender
                    .downcast_ref::<ccl::stdctrls::ComboBox>()
                    .map_or(-1, |c| c.item_index());
                // After the drop-down closed: picking applies a style, which restyles this very box.
                app.defer_until_back(sender.base().id(), move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        ide.with_feature::<ThemeFeature, _>(app, |f, ide, app| {
                            f.picked(ide, app, i)
                        });
                    });
                });
            });
        }
        self.combo = Some(combo);
        if !self.labels.is_empty() {
            app[combo].items_mut().set_from_vec(self.labels.clone());
            self.sync_combo(ide, app);
        }
        let b = app.create_control::<ToolButton>(Some(me), tb.id());
        ccl::icons::register_all();
        {
            let x = &mut app[b];
            x.image_index = -1;
            x.set_icon_name("palette");
            x.ctl
                .set_hint("Color theme: pick a theme from a list (View > Theme)");
            x.ctl.set_show_hint(true);
            let bid = b.id();
            x.ctl.on_click.set(move |app, _, _| {
                app.with_taken_as::<Ide, _>(me, |app, ide| {
                    ide.with_feature::<ThemeFeature, _>(app, |f, ide, app| f.popup(ide, app, bid));
                });
            });
        }
        self.button = Some(b);
    }

    /// The swatch colors of row `row`: the window background and an accent.
    fn swatch_of(&mut self, row: &Row) -> ([u8; 3], [u8; 3]) {
        match row {
            Row::Header => ([128; 3], [128; 3]),
            Row::Mode(m) => match m {
                ThemeMode::Light => ([255, 255, 255], [0, 95, 184]),
                ThemeMode::Dark => ([32, 32, 32], [96, 165, 250]),
                ThemeMode::System => ([144, 144, 144], [0, 120, 212]),
                ThemeMode::HighContrastLight => ([255, 255, 255], [0, 0, 0]),
                ThemeMode::HighContrastDark => ([0, 0, 0], [255, 255, 0]),
            },
            Row::Theme(k) => {
                let e = self.entries[*k].clone();
                if let Some(c) = self.swatches.get(&e.id) {
                    return *c;
                }
                let dark = e.kind.is_dark();
                let mut bg = if dark { [30, 30, 30] } else { [255, 255, 255] };
                let mut accent = if dark { [14, 99, 156] } else { [0, 95, 184] };
                if let Ok(t) = e.load() {
                    let pick = |keys: &[&str]| {
                        keys.iter()
                            .find_map(|k| t.colors.get(*k))
                            .map(|c| [c.r, c.g, c.b])
                    };
                    if let Some(c) = pick(&["editor.background", "sideBar.background"]) {
                        bg = c;
                    }
                    if let Some(c) = pick(&[
                        "button.background",
                        "focusBorder",
                        "activityBarBadge.background",
                        "textLink.foreground",
                    ]) {
                        accent = c;
                    }
                }
                self.swatches.insert(e.id, (bg, accent));
                (bg, accent)
            }
        }
    }

    /// Opens the theme list under the toolbar button `at`: Built-in, Light
    /// themes, Dark themes, Imported; a swatch and a check mark for the
    /// current one.  The pick is `picked`, as the box's was.
    fn popup(&mut self, ide: &mut Ide, app: &mut App, at: ComponentId) {
        use ccl::imglist::ImageList;
        use ccl::menus::PopupMenu;
        let me = ide.component_id();
        let popup = app.create::<PopupMenu>(Some(me));
        let images = app.create::<ImageList>(Some(me));
        app[images].width = 16;
        app[images].height = 16;
        let mut ids: Vec<(ComponentId, usize)> = Vec::new();
        let rows = self.rows.clone();
        for (i, row) in rows.iter().enumerate() {
            let label = self.labels.get(i).cloned().unwrap_or_default();
            let header = *row == Row::Header;
            let text = if header {
                label.trim_matches(|c| c == '-' || c == ' ').to_string()
            } else {
                label
            };
            let item = app.create_menu_item(Some(me), popup.id(), &text.replace('&', "&&"));
            if header {
                // A heading: dim, not pickable (the first one needs no rule above it).
                app[item].set_enabled(false);
                continue;
            }
            let (bg, accent) = self.swatch_of(row);
            let mut img = ccl::graphics::Image::new(16, 16);
            for y in 0..16 {
                for x in 0..16 {
                    let edge = x == 0 || y == 0 || x == 15 || y == 15;
                    let rgb = if edge {
                        [128, 128, 128]
                    } else if x + y >= 20 && x > 6 {
                        accent
                    } else {
                        bg
                    };
                    img.set_pixel(
                        x,
                        y,
                        0xFF00_0000
                            | u32::from(rgb[0]) << 16
                            | u32::from(rgb[1]) << 8
                            | u32::from(rgb[2]),
                    );
                }
            }
            let idx = app[images].add(img);
            app[item].set_image_index(idx);
            app[item].set_checked(self.shown == Some(i));
            ids.push((item.id(), i));
        }
        app[popup].set_images(Some(images.id()));
        let h = app.control(at).map_or(26, |c| c.ctl().height());
        let pos = app.client_to_form(at, Point::new(0, h));
        let chosen = app.popup(popup.id(), me, pos, None);
        app.destroy(popup.id());
        app.destroy(images.id());
        if let Some((_, row)) = chosen
            .and_then(|c| ids.iter().find(|(id, _)| *id == c))
            .copied()
        {
            self.picked(ide, app, row as i32);
        }
    }
}

/// Repaints what the IDE colors itself after a style change: the code
/// editors' and terminal's color themes, the colors of its panels, the
/// features' decorations.
pub fn restyle(ide: &mut Ide, app: &mut App) {
    super::appearance::apply_all(ide, app);
    adapt_panel_colors(ide, app);
    ide.decorate_project_tree(app);
    ide.apply_editor_options(app);
    ide.apply_design_style(app);
    ide.feature_event(app, &IdeEvent::SettingsChanged);
    for id in ide_controls(ide, app) {
        app.invalidate(id);
    }
}

/// Every control of the IDE window (the IDE itself is taken out while its
/// commands run, so `App::descendants` cannot start from it).
pub fn ide_controls(ide: &Ide, app: &App) -> Vec<ComponentId> {
    let mut out = Vec::new();
    for ch in ide.form.ctl.children() {
        out.push(*ch);
        out.extend(app.descendants(*ch));
    }
    out
}

impl IdeFeature for ThemeFeature {
    fn id(&self) -> &'static str {
        "theme"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        let choice = Self::choice(ide);
        Self::sync_checks(ide, app, &choice);
        crate::startup::phase("      theme: sync_checks");
        ide.apply_design_style(app);
        crate::startup::phase("      theme: apply_design_style");
        self.build_toolbar(ide, app);
        crate::startup::phase("      theme: build_toolbar");
        self.rebuild(ide, app);
        crate::startup::phase("      theme: rebuild (catalog)");
        // Once the window is complete (its controls are listed as its
        // children when it is back from being built).
        if ide_dark() || custom().is_some() {
            let me = ide.component_id();
            app.defer_until_back(me, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| restyle(ide, app));
            });
        }
        if !self.hooked {
            self.hooked = true;
            // The desktop turned dark or light (Follow System), or high
            // contrast came or went: the editors and decorations follow.
            let me = ide.component_id();
            StyleManager::on_style_changed(move |app, _| {
                if SWITCHING.with(|s| s.get()) {
                    return;
                }
                app.with_taken_as::<Ide, _>(me, |app, ide| restyle(ide, app));
            });
        }
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        let n = app.registry.len();
        if n != self.seen {
            self.seen = n;
            if ide_dark() {
                adapt_panel_colors(ide, app);
            }
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            // The settings file was read (or Tools > Options applied): its theme.
            IdeEvent::SettingsChanged => {
                let choice = Self::choice(ide);
                Self::sync_checks(ide, app, &choice);
                self.sync_combo(ide, app);
            }
            // The themes folder is beside the settings file.
            IdeEvent::SettingsFileAttached => self.rebuild(ide, app),
            // The designer shows the project's style.
            IdeEvent::ProjectOpened(_)
            | IdeEvent::ActiveRootChanged(_)
            | IdeEvent::ProjectClosed(_) => ide.apply_design_style(app),
            _ => {}
        }
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            PROJECT_STYLE => return choose_project_style(ide, app),
            CHOOSE => return self.choose(ide, app),
            IMPORT => return self.import(ide, app),
            FOLDER => return self.open_folder(ide, app),
            RELOAD => {
                self.rebuild_now(ide, app);
                let n = self.entries.len();
                ide.set_status(app, format!("{n} themes."));
                return;
            }
            _ => {}
        }
        let mode = match cmd {
            LIGHT => ThemeMode::Light,
            DARK => ThemeMode::Dark,
            SYSTEM => ThemeMode::System,
            HC_LIGHT => ThemeMode::HighContrastLight,
            HC_DARK => ThemeMode::HighContrastDark,
            _ => return,
        };
        self.select(ide, app, ThemeChoice::Mode(mode));
    }
}

/// Project > Application Style...: a pick list of the styles.
pub fn choose_project_style(ide: &mut Ide, app: &mut App) {
    if ide.current_project(app).is_none() {
        ide.set_status(app, "The application style is a project's: open one first.");
        return;
    }
    let current = project_style_of(ide);
    let names: Vec<Option<&str>> = std::iter::once(None)
        .chain(crate::designer::style_text::STYLES.iter().map(|s| Some(*s)))
        .collect();
    let items: Vec<String> = names
        .iter()
        .map(|n| {
            let t = match n {
                None => format!(
                    "{}: the platform's own look (the default)",
                    super::appearance::CLASSIC
                ),
                Some("System") => "System: follows the desktop's light or dark setting".to_string(),
                Some(s) => s.to_string(),
            };
            if n.unwrap_or(ccl::styles::NATIVE) == current {
                format!("{t}  (current)")
            } else {
                t
            }
        })
        .collect();
    let Some(i) = quick_pick_dialog(
        app,
        "Application Style",
        "The style the program starts with (and the designer shows)",
        items,
        false,
    ) else {
        return;
    };
    let style = names[i];
    match ide.set_project_style(app, style) {
        Ok(()) => {
            let msg = match style {
                Some(s) => format!(
                    "The program starts with the {s} style (src/main.rs; feature styles-bundled)."
                ),
                None => {
                    "The program uses the Classic (native) look: the platform's colors.".to_string()
                }
            };
            ide.set_status(app, msg);
        }
        Err(e) => ide.set_status(app, e),
    }
}
