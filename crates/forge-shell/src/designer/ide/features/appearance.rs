//! Appearance: the density of the chrome (View > Appearance > Density, Tools >
//! Options > Appearance), animations and the design tokens they feed
//! (`ccl::styles::tokens`).
//!
//! * **Density**: `Compact` (the default: tight, information dense) or
//!   `Comfortable`.  It sets the height of the tool bars' buttons, the
//!   status bar, the tab strips (editor strips and the slightly smaller
//!   panel strips), the pane headers and the tool trees' rows, live, without
//!   restart and without touching the docking layout.  Settings:
//!   `appearance.density`, `appearance.animations`,
//!   `appearance.reduce_motion_follows_system`.
//! * The pane headers (Structure, Object Inspector, Projects, Tool Palette)
//!   are one flat style: the panel color, bold title, a hairline below.
//!
//! Not part of it: the editor font and size (Tools > Options > Editor), the
//! classic look of the program being designed (Project > Application Style).

use std::cell::RefCell;

use super::*;
use ccl::comctrls::{PageControl, StatusBar, TabLook, ToolBar};
use ccl::styles::tokens::{self, Appearance, Density};

pub const COMPACT: &str = "View.Density.Compact";
pub const COMFORTABLE: &str = "View.Density.Comfortable";

pub const SET_DENSITY: &str = "appearance.density";
pub const SET_ANIMATIONS: &str = "appearance.animations";
/// The application style new projects start with (empty: Classic (native), the platform's colors).
pub const SET_DEFAULT_STYLE: &str = "appearance.default_style";
pub const SET_FOLLOW_MOTION: &str = "appearance.reduce_motion_follows_system";
/// The UI font size in px (10..=16); empty: the default (12).
pub const SET_UI_FONT: &str = "appearance.ui_font";
/// The icon size in px (16, 18 or 20); empty: the density's.
pub const SET_ICON_SIZE: &str = "appearance.icon_size";
/// `overlay` (default) or `classic`.
pub const SET_SCROLLBARS: &str = "appearance.scrollbars";
pub const SET_TOOLTIPS: &str = "appearance.tooltips";
pub const SET_REDUCE_EFFECTS: &str = "appearance.reduce_effects";

/// `false` hides the toolbar (View > Toolbar).
pub const SET_TOOLBAR: &str = "appearance.toolbar";
pub const TOOLBAR: &str = "View.Toolbar";

pub const CMD_COMPACT: &str = "Appearance.Compact";
pub const CMD_COMFORTABLE: &str = "Appearance.Comfortable";
pub const CMD_ANIMATIONS: &str = "Appearance.ToggleAnimations";

const COMMANDS: &[CommandSpec] = &[
    CommandSpec::new(COMPACT, "&Compact")
        .menu("&View/&Appearance/Densit&y")
        .group(10)
        .check(),
    CommandSpec::new(COMFORTABLE, "Co&mfortable")
        .menu("&View/&Appearance/Densit&y")
        .group(10)
        .check(),
    CommandSpec::new(TOOLBAR, "&Toolbar")
        .menu("&View")
        .group(10)
        .check(),
    CommandSpec::new(CMD_COMPACT, "Appearance: Compact density"),
    CommandSpec::new(CMD_COMFORTABLE, "Appearance: Comfortable density"),
    CommandSpec::new(CMD_ANIMATIONS, "Appearance: Toggle animations"),
];

thread_local! {
    /// The pane headers (`ide.rs` `header`): restyled with the density.
    static HEADERS: RefCell<Vec<(ComponentId, ComponentId)>> = const { RefCell::new(Vec::new()) };
}

/// Registers a pane header (the panel and its hairline child) so density and theme changes restyle it.
pub fn register_pane_header(header: ComponentId, hairline: ComponentId) {
    HEADERS.with(|h| h.borrow_mut().push((header, hairline)));
}

/// The appearance a settings lookup describes.
pub fn appearance_from<'a>(get: impl Fn(&str) -> Option<&'a str>) -> Appearance {
    let mut a = Appearance::default();
    if let Some(d) = get(SET_DENSITY).and_then(Density::parse) {
        a.density = d;
    }
    a.animations = get(SET_ANIMATIONS).is_none_or(|v| v != "false");
    a.follow_system_motion = get(SET_FOLLOW_MOTION).is_none_or(|v| v != "false");
    a.ui_font_px = get(SET_UI_FONT)
        .and_then(|v| v.trim().parse::<i32>().ok())
        .filter(|v| (10..=16).contains(v) && *v != 12);
    a.icon_size = get(SET_ICON_SIZE)
        .and_then(|v| v.trim().parse::<i32>().ok())
        .filter(|v| [16, 18, 20].contains(v));
    a.overlay_scrollbars = get(SET_SCROLLBARS).is_none_or(|v| v != "classic");
    a.tooltips = get(SET_TOOLTIPS).is_none_or(|v| v != "false");
    a.reduce_effects = get(SET_REDUCE_EFFECTS).is_some_and(|v| v == "true");
    a
}

/// The label of the platform's own look in pick lists (stored as no style block / `Native`).
pub const CLASSIC: &str = "Classic (native)";

/// New Project: gives the Rust project in `dir` the default application style
/// (Tools > Options > Appearance) unless its `main.rs` already has one.
pub fn apply_default_style(ide: &Ide, dir: &std::path::Path) {
    let Some(style) = ide
        .feature_setting(SET_DEFAULT_STYLE)
        .filter(|s| crate::designer::style_text::STYLES.contains(s))
    else {
        return;
    };
    let main = dir.join("src").join("main.rs");
    let Ok(text) = std::fs::read_to_string(&main) else {
        return;
    };
    if crate::designer::style_text::has_style(&text) {
        return;
    }
    if let Some(new) = crate::designer::style_text::with_style(&text, Some(style))
        && let Err(e) = ccl::fsutil::write_atomic(&main, new)
    {
        crate::workflow::report_problem(
            "Appearance",
            format!(
                "Could not apply the default style to {}: {e}",
                main.display()
            ),
        );
    }
}

/// Before the window is made (from `main`): the settings file's appearance becomes the tokens'.
pub fn apply_startup(settings_file: Option<&std::path::Path>) {
    tokens::set_chrome(true);
    let Some(f) = settings_file.filter(|f| f.exists()) else {
        return;
    };
    let s = super::super::Settings::load(f);
    tokens::set_appearance_quiet(appearance_from(|k| s.features.get(k)));
}

/// The row height tool trees get: the density's, but never more than the toolkit's classic 18 px
/// minimum would give in Compact (the tight default must not be taller than before).
pub fn tree_row(t: &tokens::DesignTokens) -> i32 {
    match t.density {
        Density::Compact => 18,
        Density::Comfortable => t.metrics.row_height,
    }
}

pub fn bars_of(ide: &Ide, app: &App) -> Vec<ComponentId> {
    let mut bars: Vec<ComponentId> = ide.toolbar.map(|b| b.id()).into_iter().collect();
    for ch in ide.form.ctl.children().to_vec() {
        for id in std::iter::once(ch).chain(app.descendants(ch)) {
            if let Some(tb) = app.get::<ToolBar>(id)
                && tb.ctl.base.name().ends_with("_bar")
            {
                bars.push(id);
            }
        }
    }
    bars
}

/// Applies the tokens to the IDE's chrome (idempotent; cheap).
pub fn apply_all(ide: &mut Ide, app: &mut App) {
    let t = tokens::current();
    let m = t.metrics;
    // Tool bars: the main one and the panels' icon bars (`<prefix>_bar`).
    let bars = bars_of(ide, app);
    let button = m.toolbar_button.max(m.icon_size + 6);
    // The main bar never wraps onto a second row: what does not fit goes behind its chevron.
    if let Some(tb) = ide.toolbar.and_then(|b| app.get_mut::<ToolBar>(b.id())) {
        tb.set_wrapable(false);
    }
    for id in bars {
        if let Some(tb) = app.get_mut::<ToolBar>(id) {
            tb.button_width = button;
            tb.button_height = button;
            tb.ctl.set_height(button + 4);
        }
    }
    // The status bar's strip (it also holds the build configuration box).
    if let Some(parent) = ide
        .status
        .and_then(|s| app.get::<StatusBar>(s.id()).and_then(|s| s.ctl.parent()))
    {
        if let Some(c) = app.control_mut(parent) {
            c.ctl_mut().set_height(m.status_bar_height);
        }
        if let Some(cb) = ide.build_config {
            app[cb].ctl.set_height(m.status_bar_height);
        }
    }
    // Tooltips: the token delay (400 ms), the short pause between neighbors follows it.
    app.screen.hint_pause = std::time::Duration::from_millis(u64::from(t.motion.tooltip_delay));
    app.screen.hint_short_pause =
        std::time::Duration::from_millis(u64::from(t.motion.tooltip_delay / 4));
    apply_tab_looks(ide, app, true);
    // Tool trees (and their thin overlay scroll bars).
    for tree in [ide.structure, ide.explorer].into_iter().flatten() {
        app[tree].set_item_height(tree_row(&t));
        app[tree].set_overlay_scrollbar(t.appearance.overlay_scrollbars);
    }
    // The bars' icons follow the icon size (the density's, or the setting).
    for id in bars_of(ide, app) {
        let kids: Vec<ComponentId> = app
            .get::<ToolBar>(id)
            .map(|tb| tb.ctl.children().to_vec())
            .unwrap_or_default();
        for b in kids {
            if let Some(b) = app.get_mut::<ccl::comctrls::ToolButton>(b)
                && b.icon_size() != m.icon_size
            {
                b.set_icon_size(m.icon_size);
            }
        }
    }
    // Pane headers.
    let headers = HEADERS.with(|h| h.borrow().clone());
    for (h, _line) in headers {
        if app.exists(h)
            && let Some(c) = app.control_mut(h)
        {
            c.ctl_mut().set_height(m.panel_header_height);
        }
    }
    app.request_paint();
}

/// Gives the IDE's tab strips their flat look (new editor groups included).
pub fn apply_tab_looks(ide: &mut Ide, app: &mut App, force: bool) {
    let editor: Vec<ComponentId> = ide
        .groups_in_order()
        .iter()
        .map(|g| g.id())
        .chain(ide.editor_pages.map(|p| p.id()))
        .collect();
    let panels: Vec<ComponentId> = [
        ide.bottom_pages,
        ide.inspector_pages,
        ide.features.left_dock,
        ide.features.right_dock,
        ide.features.left_low,
        ide.features.right_low,
    ]
    .into_iter()
    .flatten()
    .map(|p| p.id())
    .collect();
    for (ids, look) in [(editor, TabLook::Editor), (panels, TabLook::Panel)] {
        for id in ids {
            if let Some(pc) = app.get_mut::<PageControl>(id)
                && (force || pc.tab_look() != look || Some(pc.tab_height()) != look.height())
            {
                pc.set_tab_look(look);
            }
        }
    }
}

/// The tokens' appearance from the settings, applied and shown (a changed density re-lays out the IDE).
pub fn sync(ide: &mut Ide, app: &mut App) {
    let a = appearance_from(|k| ide.feature_setting(k));
    let density = a.density;
    tokens::set_chrome(true);
    tokens::set_appearance(app, a);
    // The native widgets' style sheet (accent, shape, density, scroll bars) and the fonts.
    ccl::styles::StyleManager::reapply_native(app);
    for (cmd, d) in [
        (COMPACT, Density::Compact),
        (COMFORTABLE, Density::Comfortable),
    ] {
        ide.set_command_checked(app, IdeCommand::Ext(ExtCommand(cmd)), density == d);
    }
    let toolbar = ide.feature_setting(SET_TOOLBAR) != Some("false");
    ide.set_command_checked(app, IdeCommand::Ext(ExtCommand(TOOLBAR)), toolbar);
    ide.set_toolbar_visible(app, toolbar);
    apply_all(ide, app);
    ide.relayout_after_zen(app);
}

#[derive(Default)]
pub struct AppearanceFeature {
    seen: usize,
}

impl IdeFeature for AppearanceFeature {
    fn id(&self) -> &'static str {
        "appearance"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn options_pages(&self) -> Vec<Box<dyn OptionsPage>> {
        vec![Box::<AppearanceOptions>::default()]
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        sync(ide, app);
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        let n = app.registry.len();
        if n != self.seen {
            self.seen = n;
            apply_tab_looks(ide, app, false);
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        if matches!(
            ev,
            IdeEvent::SettingsChanged | IdeEvent::SettingsFileAttached
        ) {
            sync(ide, app);
        }
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        let d = match cmd {
            TOOLBAR => {
                let on = ide.feature_setting(SET_TOOLBAR) == Some("false");
                ide.set_feature_setting(app, SET_TOOLBAR, if on { "" } else { "false" });
                sync(ide, app);
                return;
            }
            COMPACT | CMD_COMPACT => Density::Compact,
            COMFORTABLE | CMD_COMFORTABLE => Density::Comfortable,
            CMD_ANIMATIONS => {
                let on = tokens::appearance().animations;
                ide.set_feature_setting(app, SET_ANIMATIONS, if on { "false" } else { "" });
                sync(ide, app);
                ide.set_status(
                    app,
                    format!("Animations {}.", if on { "off" } else { "on" }),
                );
                return;
            }
            _ => return,
        };
        ide.set_feature_setting(app, SET_DENSITY, d.name());
        sync(ide, app);
        // The editors' line height follows the density.
        ide.feature_event(app, &IdeEvent::SettingsChanged);
        ide.set_status(app, format!("{} density.", d.name()));
    }
}

#[derive(Default)]
struct AppearanceOptions {
    density: Option<Handle<ComboBox>>,
    animations: Option<Handle<ccl::stdctrls::CheckBox>>,
    follow: Option<Handle<ccl::stdctrls::CheckBox>>,
    style: Option<Handle<ComboBox>>,
    font: Option<Handle<ComboBox>>,
    icons: Option<Handle<ComboBox>>,
    scrollbars: Option<Handle<ComboBox>>,
    tooltips: Option<Handle<ccl::stdctrls::CheckBox>>,
    effects: Option<Handle<ccl::stdctrls::CheckBox>>,
}

const FONT_CHOICES: &[&str] = &["Default (12)", "10", "11", "13", "14", "15", "16"];
const ICON_CHOICES: &[&str] = &["Density default", "16", "18", "20"];

impl OptionsPage for AppearanceOptions {
    fn caption(&self) -> &str {
        "Appearance"
    }

    fn build(&mut self, app: &mut App, page: &mut OptionsPageBuilder, values: &FeatureSettings) {
        let a = appearance_from(|k| values.get(k));
        page.group(app, "Density and size");
        self.density = Some(
            page.combo(
                app,
                "Density:",
                Density::ALL.iter().map(|d| d.name().to_string()).collect(),
                Density::ALL
                    .iter()
                    .position(|d| *d == a.density)
                    .unwrap_or(0) as i32,
                Width::Fixed(200),
            ),
        );
        page.note(
            app,
            "Compact is tight and information dense (the default). Also in View > Density.",
        );
        let font_at = a
            .ui_font_px
            .and_then(|f| {
                FONT_CHOICES
                    .iter()
                    .position(|c| c.parse::<i32>().ok() == Some(f))
            })
            .unwrap_or(0);
        self.font = Some(page.combo(
            app,
            "UI font size (px):",
            FONT_CHOICES.iter().map(|s| s.to_string()).collect(),
            font_at as i32,
            Width::Fixed(200),
        ));
        let icon_at = a
            .icon_size
            .and_then(|f| {
                ICON_CHOICES
                    .iter()
                    .position(|c| c.parse::<i32>().ok() == Some(f))
            })
            .unwrap_or(0);
        self.icons = Some(page.combo(
            app,
            "Icon size (px):",
            ICON_CHOICES.iter().map(|s| s.to_string()).collect(),
            icon_at as i32,
            Width::Fixed(200),
        ));
        page.note(app, "Editor font settings are in Options > Editor.");
        page.group(app, "Application style of new projects");
        let styles: Vec<String> = std::iter::once(CLASSIC.to_string())
            .chain(
                crate::designer::style_text::STYLES
                    .iter()
                    .map(|s| s.to_string()),
            )
            .collect();
        let at = values
            .get(SET_DEFAULT_STYLE)
            .and_then(|v| {
                crate::designer::style_text::STYLES
                    .iter()
                    .position(|s| *s == v)
            })
            .map_or(0, |i| i + 1);
        self.style = Some(page.combo(app, "Default style:", styles, at as i32, Width::Fixed(200)));
        page.note(app, "Classic (native) keeps the platform's look; the designed form always shows the project's own style.");
        page.group(app, "Scroll bars, tool tips, motion");
        self.scrollbars = Some(page.combo(
            app,
            "Scroll bars:",
            vec![
                "Overlay (thin, on hover)".into(),
                "Classic (always visible)".into(),
            ],
            i32::from(!a.overlay_scrollbars),
            Width::Fixed(200),
        ));
        page.columns(2);
        self.tooltips = Some(page.check(app, "Tool tips", a.tooltips));
        self.effects = Some(page.check(app, "Reduce transparency and shadows", a.reduce_effects));
        self.animations = Some(page.check(app, "Animations", a.animations));
        self.follow = Some(page.check(
            app,
            "None if the system reduces motion",
            a.follow_system_motion,
        ));
        page.group(app, "Preview");
        let edit = page.create::<ccl::stdctrls::Edit>(app);
        app[edit].set_text("Edit box");
        page.field(app, None, edit.id(), Width::Fixed(160));
        let _button = page.button_beside(app, "Button");
        let reset = page.button_beside(app, "Reset appearance");
        app[reset].ctl.set_hint(
            "Compact, default font and icon size, overlay scroll bars, animations, tool tips",
        );
        app[reset].ctl.set_show_hint(true);
        let (d, f, i, sc, st, an, fo, tt, ef) = (
            self.density,
            self.font,
            self.icons,
            self.scrollbars,
            self.style,
            self.animations,
            self.follow,
            self.tooltips,
            self.effects,
        );
        app[reset].ctl.on_click.set(move |app, _, _| {
            for c in [d, f, i, sc, st].into_iter().flatten() {
                app[c].set_item_index(0);
            }
            for (c, on) in [(an, true), (fo, true), (tt, true), (ef, false)] {
                if let Some(c) = c {
                    app[c].set_checked(on);
                }
            }
        });
        page.columns(3);
        let _check = page.check(app, "Check box", true);
    }

    fn apply(&mut self, app: &App, values: &mut FeatureSettings) {
        if let Some(c) = self.density {
            let d = usize::try_from(app[c].item_index())
                .ok()
                .and_then(|i| Density::ALL.get(i))
                .copied()
                .unwrap_or_default();
            values.set(SET_DENSITY, d.name());
        }
        if let Some(c) = self.style {
            let v = usize::try_from(app[c].item_index())
                .ok()
                .and_then(|i| i.checked_sub(1))
                .and_then(|i| crate::designer::style_text::STYLES.get(i))
                .copied()
                .unwrap_or("");
            values.set(SET_DEFAULT_STYLE, v);
        }
        for (c, key, choices) in [
            (self.font, SET_UI_FONT, FONT_CHOICES),
            (self.icons, SET_ICON_SIZE, ICON_CHOICES),
        ] {
            if let Some(c) = c {
                let v = usize::try_from(app[c].item_index())
                    .ok()
                    .and_then(|i| choices.get(i))
                    .filter(|s| s.parse::<i32>().is_ok())
                    .copied()
                    .unwrap_or("");
                values.set(key, v);
            }
        }
        if let Some(c) = self.scrollbars {
            values.set(
                SET_SCROLLBARS,
                if app[c].item_index() == 1 {
                    "classic"
                } else {
                    ""
                },
            );
        }
        if let Some(c) = self.tooltips {
            values.set(SET_TOOLTIPS, if app[c].checked() { "" } else { "false" });
        }
        if let Some(c) = self.effects {
            values.set(
                SET_REDUCE_EFFECTS,
                if app[c].checked() { "true" } else { "" },
            );
        }
        if let Some(c) = self.animations {
            values.set(SET_ANIMATIONS, if app[c].checked() { "" } else { "false" });
        }
        if let Some(c) = self.follow {
            values.set(
                SET_FOLLOW_MOTION,
                if app[c].checked() { "" } else { "false" },
            );
        }
    }
}
