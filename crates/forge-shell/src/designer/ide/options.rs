//! Tools > Options (where Lazarus and Delphi keep the IDE's settings):
//! Environment, Editor, Form Designer, Python, Languages (each language's
//! build tool and language server), AI Assistant and Key Mappings pages.  OK applies
//! the options at once (open editors, the designer, the menus) and saves
//! them with the other settings.
//!
//! The dialog opens without waiting for anything: what a path finds is
//! looked for on a worker (options_layout.rs), and a page gets its native
//! windows when it is first shown.  `FINAL_FORGE_TRACE_OPTIONS=1` prints
//! how long each page took to make.

use std::cell::RefCell;
use std::rc::Rc;

use super::features::{InstallHook, OptionsPageBuilder, PageLayout, Status, Width};
use super::keymap::CommandInfo;
use super::settings::{DesignerOptions, EditorOptions};
use super::*;
use crate::designer::assistant::{self, AssistantConfig, PROVIDERS};
use crate::lang::install::Part;
use ccl::extra::{CodeEdit, EditorTheme};
use ccl::stdctrls::{CheckBox, Label};

impl Ide {
    /// The editor options on one code editor.
    pub fn apply_editor_options_to(&self, app: &mut App, editor: ComponentId) {
        let o = &self.settings.editor;
        // Form text keeps its two-space indents.
        let rfm = self.rfm_memo.is_some_and(|m| m.id() == editor);
        let font = super::settings::resolve_font(app, &o.font_name);
        let Some(e) = app.get_mut::<CodeEdit>(editor) else {
            return;
        };
        e.ctl.set_font(Font {
            name: font,
            size: o.font_size,
            ..Font::default()
        });
        if !rfm {
            e.set_tab_width(o.tab_width);
        }
        e.set_show_line_numbers(o.line_numbers);
        e.set_highlight_current_line(o.current_line);
        e.set_show_indent_guides(o.indent_guides);
        e.set_show_folding(o.folding);
        e.set_show_minimap(o.minimap);
        e.set_hover_delay(o.hover_delay);
        e.set_show_inlay_hints(!self.settings.no_inlay_hints);
        let indent = self
            .docs
            .iter()
            .find(|d| d.editor.id() == editor)
            .map(|d| d.indent);
        // Dark+ with Dark colors, or with a dark IDE theme (View > Theme).
        // A VS Code theme brings its own colors.
        let dark = self.dark_editors();
        let hc = ccl::styles::StyleManager::active_style().is_some_and(|s| {
            s.name == crate::a11y::themes::DARK_NAME
                || s.name == crate::a11y::themes::LIGHT_NAME
                || s.name == ccl::styles::HIGH_CONTRAST
        });
        let want = super::features::theme::custom_editor_theme().unwrap_or_else(|| {
            if hc {
                EditorTheme::high_contrast(dark)
            } else if dark {
                EditorTheme::dark()
            } else {
                EditorTheme::light()
            }
        });
        if *e.theme() != want {
            e.set_theme(want);
        }
        // A file's own indentation wins over the option.
        if let Some(indent) = indent {
            self.apply_indent_to(app, editor, indent);
        }
    }

    /// The editor options on every code editor (and the form's text).
    pub fn apply_editor_options(&mut self, app: &mut App) {
        let editors: Vec<ComponentId> = self
            .docs
            .iter()
            .map(|d| d.editor.id())
            .chain(self.rfm_memo.map(|m| m.id()))
            .collect();
        for e in editors {
            self.apply_editor_options_to(app, e);
        }
        self.apply_transcript_theme(app);
    }

    /// The designer options on the form being designed, and the View
    /// menu's and tool bar's toggles.
    pub fn apply_designer_options(&mut self, app: &mut App) {
        let o = self.settings.designer.clone();
        self.with_surface(app, |_, s| {
            let d = &mut s.designer;
            d.grid = Size::new(o.grid_x, o.grid_y);
            d.show_grid = o.show_grid;
            d.grid_major = o.grid_major;
            d.snap_to_grid = o.snap_to_grid;
            d.use_guides = o.guides;
            d.guide_options = o.guide_options();
            d.show_anchors = o.anchors;
            s.ctl.invalidate();
        });
        for (cmd, on) in [
            (IdeCommand::ToggleGrid, o.show_grid),
            (IdeCommand::ToggleSnap, o.snap_to_grid),
            (IdeCommand::ToggleGuides, o.guides),
            (IdeCommand::ToggleAnchors, o.anchors),
        ] {
            self.set_toggle(app, cmd, on);
        }
        self.apply_live_data(app);
    }

    /// Everything the settings decide, after they were read or changed.
    pub fn apply_options(&mut self, app: &mut App) {
        super::super::codegen::set_editor_command(&self.settings.external_editor);
        crate::startup::phase("    set_editor_command");
        self.apply_editor_options(app);
        crate::startup::phase("    apply_editor_options");
        self.apply_designer_options(app);
        crate::startup::phase("    apply_designer_options");
        self.show_inlay_hints(app);
        crate::startup::phase("    show_inlay_hints");
        self.show_borrow_toggles(app);
        self.apply_shortcuts(app);
        crate::startup::phase("    apply_shortcuts");
    }

    /// Tools > Options.
    pub fn options(&mut self, app: &mut App) {
        let mut trace = Trace::start();
        let profiles = self.key_profiles().clone();
        let mut pages = self.feature_options_pages();
        trace.mark("the features' pages made");
        let mut values = self.settings.features.clone();
        // The Install buttons beside missing programs (none in tests).
        let hooks: Vec<(&'static str, Part, InstallHook)> = crate::lang::all()
            .iter()
            .flat_map(|l| [(l.id(), Part::Toolchain), (l.id(), Part::Server)])
            .filter_map(|(id, part)| {
                super::features::setup::options_hook(self, id, part).map(|h| (id, part, h))
            })
            .collect();
        let guard = super::mcp_tools::OptionsGuard::new();
        let result = options_dialog(
            app,
            &self.settings,
            &self.assistant.config,
            &self.commands,
            profiles,
            &mut pages,
            &mut values,
            &hooks,
        );
        drop(guard);
        // What installations printed while the dialog was open.
        super::features::setup::deliver(self, app);
        let Some(result) = result else { return };
        self.settings.features = values;
        let port_changed = result.assistant.mcp_port != self.assistant.config.mcp_port;
        self.assistant.config = result.assistant;
        self.save_assistant_config(app);
        // A new port (or 0: off) takes effect now; an unchanged one is left alone (open
        // connections would drop).
        if port_changed {
            self.stop_mcp_server(app);
            self.start_mcp_server(app);
        }
        self.settings.editor = result.editor;
        self.settings.designer = result.designer;
        self.settings.external_editor = result.external_editor;
        self.settings.no_inlay_hints = !result.inlay_hints;
        let mut changed = Vec::new();
        for (id, paths) in result.languages {
            if self.settings.tool_paths(&id) != paths {
                self.settings.set_tool_paths(&id, paths);
                changed.push(id);
            }
        }
        self.set_key_profiles(app, result.key_profiles);
        self.apply_options(app);
        self.save_settings(app);
        for id in changed {
            self.language_options_changed(app, &id);
        }
        self.feature_event(app, &IdeEvent::SettingsChanged);
        self.set_status(app, "Saved the options.");
    }
}

impl Ide {
    /// Tools > Options > Languages' paths of language `id`, set from code
    /// (tests, the command line): its server starts again with them.
    pub fn set_language_paths(&mut self, app: &mut App, id: &str, paths: crate::lang::ToolPaths) {
        if self.settings.tool_paths(id) != paths {
            self.settings.set_tool_paths(id, paths);
            self.language_options_changed(app, id);
        }
    }
}

thread_local! {
    static START_PAGE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    /// The dialog's size and page when it last closed (this session).
    static LAST: std::cell::RefCell<Option<(i32, i32, String)>> = const { std::cell::RefCell::new(None) };
}

/// With `FINAL_FORGE_TRACE_OPTIONS` set: how long each part of the
/// dialog took to make, on standard error.
struct Trace {
    on: bool,
    start: std::time::Instant,
    last: std::time::Instant,
}

impl Trace {
    fn start() -> Self {
        let now = std::time::Instant::now();
        Trace {
            on: std::env::var_os("FINAL_FORGE_TRACE_OPTIONS").is_some(),
            start: now,
            last: now,
        }
    }
    fn mark(&mut self, what: &str) {
        if self.on {
            eprintln!(
                "options: {what}: {:.1} ms",
                self.last.elapsed().as_secs_f64() * 1000.0
            );
        }
        self.last = std::time::Instant::now();
    }
    fn total(&self) {
        if self.on {
            eprintln!(
                "options: total: {:.1} ms",
                self.start.elapsed().as_secs_f64() * 1000.0
            );
        }
    }
}

/// The page the next Tools > Options opens at (its caption).
pub fn set_start_page(page: Option<String>) {
    START_PAGE.with(|s| *s.borrow_mut() = page);
}

/// What the dialog's OK gives.
pub struct OptionsResult {
    pub editor: EditorOptions,
    pub designer: DesignerOptions,
    pub external_editor: String,
    pub inlay_hints: bool,
    /// Tools > Options > Keyboard: the key profiles as edited.
    pub key_profiles: crate::keys::KeyProfiles,
    pub assistant: AssistantConfig,
    /// Tools > Options > Python: uv and pixi.
    /// Tools > Options > Languages: the paths set for each language.
    pub languages: Vec<(String, crate::lang::ToolPaths)>,
}

/// The key a key press in the key box stands for (`None`: a modifier
/// alone).
pub fn pressed_shortcut(key: VirtualKey, shift: ShiftState) -> Option<ShortCut> {
    // Shift, Ctrl, Alt and the Windows keys.
    if matches!(key.0, 0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0..=0xA5) {
        return None;
    }
    let mods = [
        ShiftKey::Ctrl,
        ShiftKey::Shift,
        ShiftKey::Alt,
        ShiftKey::Meta,
    ];
    let kept: Vec<ShiftKey> = mods.into_iter().filter(|m| shift.contains(*m)).collect();
    Some(ShortCut::new(key, ShiftState::of(&kept)))
}

/// The category tree: each page's caption, the page it goes under and
/// its name there, in order (a feature's page not named here goes at the
/// top level, before the AI pages).
const TREE: [(&str, Option<&str>, &str); 15] = [
    ("Environment", None, "Environment"),
    ("Terminal", Some("Environment"), "Terminal"),
    ("WSL", Some("Environment"), "WSL"),
    ("Editor", None, "Editor"),
    ("Editor Display", Some("Editor"), "Display"),
    ("TODO Tags", Some("Editor"), "TODO tags"),
    ("Key Mappings", None, "Keyboard"),
    ("Form Designer", None, "Form Designer"),
    ("Languages", None, "Languages"),
    ("Rust", Some("Languages"), "Rust"),
    ("Python", Some("Languages"), "Python"),
    ("Debugger", None, "Debugger"),
    ("Testing", Some("Debugger"), "Testing"),
    ("AI Assistant", None, "AI Assistant"),
    ("AI Completions", Some("AI Assistant"), "Completions"),
];

pub fn page_rank(caption: &str) -> usize {
    TREE.iter()
        .position(|t| t.0 == caption)
        .unwrap_or(TREE.len() - 2)
}

/// A thin line (`color`: the theme's shadow).
pub fn rule(app: &mut App, owner: ComponentId, parent: ComponentId, align: Align) -> Handle<Panel> {
    let r = app.create_control::<Panel>(Some(owner), parent);
    app[r].bevel_outer = BevelKind::None;
    app[r].ctl.set_caption("");
    app[r].ctl.set_color(Color::System(SystemColor::BtnShadow));
    app[r].ctl.set_align(align);
    app[r].ctl.set_height(1);
    r
}

/// A borderless panel for the dialog's frame.
pub fn frame_panel(
    app: &mut App,
    owner: ComponentId,
    parent: ComponentId,
    align: Align,
) -> Handle<Panel> {
    let p = app.create_control::<Panel>(Some(owner), parent);
    app[p].bevel_outer = BevelKind::None;
    app[p].ctl.set_caption("");
    app[p].ctl.set_align(align);
    p
}

/// The pages and which of them the category tree shows.
pub struct Nav {
    pages: Vec<(String, PageLayout)>,
    /// Each page's parent in the tree (an index into `pages`) and its name
    /// there.
    places: Vec<(Option<usize>, String)>,
    /// The pages the search leaves, in tree order.
    listed: Vec<usize>,
    current: usize,
}

impl Nav {
    /// The page's title: "Parent > Name" under a parent.
    fn title(&self, i: usize) -> String {
        match &self.places[i] {
            (Some(p), name) => format!("{}  \u{203a}  {name}", self.places[*p].1),
            (None, name) => name.clone(),
        }
    }
}

/// The listed pages into the tree (under their parent when it is listed).
pub fn fill_tree(app: &mut App, tree: Handle<ccl::comctrls::TreeView>, nav: &Nav) {
    let t = &mut app[tree];
    let items = t.items_mut();
    items.clear();
    let mut nodes: Vec<(usize, ccl::comctrls::NodeId)> = Vec::new();
    for &i in &nav.listed {
        let parent = nav.places[i]
            .0
            .and_then(|p| nodes.iter().find(|(j, _)| *j == p).map(|(_, n)| *n));
        let n = items.add(parent, nav.places[i].1.clone());
        if let Some(node) = items.get_mut(n) {
            node.data = i as u64;
        }
        nodes.push((i, n));
    }
    t.full_expand();
    t.ctl.invalidate();
}

/// The dialog itself: the options as edited, or `None` when canceled.
/// The features' pages come before Key Mappings; OK applies them to
/// `feature_values`.
///
/// A category list (with a search box over it) picks the page; the page
/// shows on the right under its title.  Ctrl+Tab / Ctrl+Shift+Tab and
/// Ctrl+PgDn / Ctrl+PgUp go to the next or previous page, Ctrl+E (or
/// Ctrl+F) to the search box, Enter is OK and Esc Cancel.
#[allow(clippy::too_many_arguments)]
pub fn options_dialog(
    app: &mut App,
    settings: &super::Settings,
    ai: &AssistantConfig,
    commands: &[CommandInfo],
    profiles: crate::keys::KeyProfiles,
    feature_pages: &mut [Box<dyn super::features::OptionsPage>],
    feature_values: &mut super::features::FeatureSettings,
    install_hooks: &[(&'static str, Part, InstallHook)],
) -> Option<OptionsResult> {
    let hook = |lang: &str, part: Part| {
        install_hooks
            .iter()
            .find(|(l, p, _)| *l == lang && *p == part)
            .map(|(_, _, h)| h.clone())
    };
    let f = app.create_form::<Form>();
    let (width, height, last_page) = LAST
        .with(|l| l.borrow().clone())
        // First time: a page that shows no folders of the user's.
        .unwrap_or((820, 580, "Editor".to_string()));
    {
        let form = &mut app[f];
        form.form.set_caption("Options");
        form.form.ctl.set_size(width, height);
        form.form
            .ctl
            .set_constraints(ccl::controls::SizeConstraints {
                min_width: 680,
                min_height: 440,
                ..Default::default()
            });
        form.form.set_position(Position::MainFormCenter);
        form.form.set_border_style(FormBorderStyle::Sizeable);
        form.form.set_border_icons(ccl::forms::BorderIcons::of(&[
            ccl::forms::BorderIcon::SystemMenu,
            ccl::forms::BorderIcon::Maximize,
        ]));
        form.form.set_key_preview(true);
    }
    let me = f.id();
    let mut trace = Trace::start();

    // The category list, with the search box over it.
    let side = frame_panel(app, me, me, Align::Left);
    app[side].ctl.set_width(200);
    let search =
        crate::designer::filterbox::filter_box(app, me, side.id(), "Search options (Ctrl+E)");
    app[search].ctl.set_align(Align::Top);
    app[search]
        .ctl
        .set_border_spacing(ccl::controls::BorderSpacing {
            left: 12,
            top: 12,
            right: 0,
            bottom: 0,
            around: 0,
        });
    let list = app.create_control::<ccl::comctrls::TreeView>(Some(me), side.id());
    app[list].ctl.set_align(Align::Client);
    app[list]
        .ctl
        .set_border_spacing(ccl::controls::BorderSpacing {
            left: 12,
            top: 8,
            right: 0,
            bottom: 12,
            around: 0,
        });
    app[list].set_show_lines(false);
    app[list].set_show_buttons(false);
    app[list].set_show_root(false);
    app[list].set_row_select(true);
    app[list].set_indent(16);
    app[list].set_item_height(24);

    // The page under its title.
    let main = frame_panel(app, me, me, Align::Client);
    // On a cell grid the dialog's bars are whole cells: a title row, and the buttons a row under the rule.
    let cell = app.widgetset().cell_size();
    let header = frame_panel(app, me, main.id(), Align::Top);
    app[header].ctl.set_height(cell.map_or(42, |c| c.cy));
    let title = app.create_control::<Label>(Some(me), header.id());
    app[title].set_show_accel_char(false);
    let big = {
        let f = app[title].ctl.font().clone();
        let size = if f.size > 0 { f.size } else { 9 };
        Font {
            size: size + 3,
            ..f
        }
        .with_style(FontStyle::Bold)
    };
    app[title].ctl.set_font(big);
    app[title]
        .ctl
        .set_position(12, if cell.is_some() { 0 } else { 10 });
    let host = frame_panel(app, me, main.id(), Align::Client);

    // OK and Cancel, under a line across the dialog.
    let bottom = frame_panel(app, me, me, Align::Bottom);
    app[bottom].ctl.set_height(cell.map_or(52, |c| 2 * c.cy));
    rule(app, me, bottom.id(), Align::Top);
    let buttons = frame_panel(app, me, bottom.id(), Align::Right);
    app[buttons].ctl.set_width(204);
    if let Some(c) = cell {
        app[buttons]
            .ctl
            .set_border_spacing(ccl::controls::BorderSpacing {
                top: c.cy - 1,
                ..Default::default()
            });
    }
    let ok = app.create_control::<Button>(Some(me), buttons.id());
    app[ok].ctl.set_caption("OK");
    let row = cell.map_or((12, 28), |c| (0, c.cy));
    app[ok].ctl.set_bounds(0, row.0, 88, row.1);
    let cancel = app.create_control::<Button>(Some(me), buttons.id());
    app[cancel].ctl.set_caption("Cancel");
    app[cancel].ctl.set_bounds(96, row.0, 88, row.1);
    app[ok].modal_result = ModalResult::Ok;
    app[ok].default = true;
    app[cancel].modal_result = ModalResult::Cancel;
    app[cancel].cancel = true;

    let mut built: Vec<(String, PageLayout)> = Vec::new();
    let new_page = |app: &mut App| {
        let sb = app.create_control::<ScrollBox>(Some(me), host.id());
        app[sb].ctl.set_align(Align::Client);
        app[sb].ctl.set_border_style(BorderStyle::None);
        app[sb].ctl.set_visible(false);
        app[sb].horz_scroll_bar.visible = false;
        app[sb].set_increment(16);
        // Out of the dialog until it is first shown: making the native
        // windows of every control of every page is most of the time the
        // dialog takes to open (its controls are there for the search
        // and OK all the same).
        app.set_parent(sb.id(), None);
        OptionsPageBuilder::new(me, sb.id())
    };

    // Environment.
    let mut p = new_page(app);
    p.group(app, "External editor");
    let external = p.edit(app, "Co&mmand:", &settings.external_editor, Width::Fill);
    app[external].set_text_hint(super::super::codegen::editor_command());
    p.note(app, "F12 on a form opens its code there. Empty: VS Code.");
    p.group(app, "Paths");
    // Finding rust-analyzer can mean asking rustup: on a worker.
    let tool = |p: Option<std::path::PathBuf>| {
        p.map_or_else(
            || "Not found".to_string(),
            |p| crate::lang::display_path(&p),
        )
    };
    p.info_later(
        app,
        "cargo:",
        move || tool(super::super::toolchain::cargo()),
    );
    p.info_later(app, "rust-analyzer:", move || {
        tool(crate::lsp::rust_analyzer_path())
    });
    if let Some(file) = default_settings_file() {
        p.info(app, "Settings file:", &crate::lang::display_path(&file));
    }
    p.gap(2);
    p.note(
        app,
        "Compile and Run offer to install Rust when cargo is not found.",
    );
    // Where projects take CCL from: CCL_PATH (this CCL when it is not set).
    {
        use super::super::codegen;
        let ccl = codegen::ccl_path();
        let saved = codegen::saved_ccl_path();
        p.group(app, "CCL");
        let ccl_line = p.info(app, "CCL_PATH:", &crate::lang::shorten_home(&ccl));
        let note = if saved
            .as_deref()
            .is_some_and(|s| codegen::same_ccl_path(s, &ccl))
        {
            "Projects take CCL from CCL_PATH; it is set for your account, so command-line builds find CCL too.".to_string()
        } else if cfg!(windows) {
            "Projects take CCL from CCL_PATH. Set it for your account so that cargo on the command line finds CCL.".to_string()
        } else {
            format!(
                "Projects take CCL from CCL_PATH. For command-line builds, add to your shell profile: export CCL_PATH=\"{ccl}\""
            )
        };
        let note = p.note(app, &note);
        if cfg!(windows)
            && !saved
                .as_deref()
                .is_some_and(|s| codegen::same_ccl_path(s, &ccl))
        {
            let set = p.buttons(app, &["Set CCL_PATH"])[0];
            let layout = p.layout();
            app[set].ctl.on_click.set(move |app, _, _| {
                let ccl = codegen::ccl_path();
                let text = match codegen::save_ccl_path(&ccl) {
                    Ok(()) => {
                        "CCL_PATH is set for your account (new command prompts see it).".to_string()
                    }
                    Err(e) => format!("Could not set CCL_PATH: {e}"),
                };
                app[note].set_caption(text);
                app[ccl_line].set_caption(ccl);
                layout.relayout(app);
            });
        }
    }
    built.push(("Environment".into(), p.finish(app)));
    trace.mark("Environment");

    // Editor.
    let e = &settings.editor;
    let mut p = new_page(app);
    p.group(app, "Font and behavior");
    let mut families = vec!["Automatic (best available)".to_string()];
    families.extend(super::settings::monospace_families(app));
    let auto_font = e.font_name.contains(',') || e.font_name.trim().is_empty();
    let mut family_at = 0;
    if !auto_font {
        family_at = families
            .iter()
            .position(|f| f.eq_ignore_ascii_case(e.font_name.trim()))
            .unwrap_or_else(|| {
                families.push(e.font_name.trim().to_string());
                families.len() - 1
            });
    }
    let font = p.combo(app, "&Font:", families, family_at as i32, Width::Fixed(240));
    let sizes: Vec<String> = (8..=32).map(|n| n.to_string()).collect();
    let font_size = p.combo(
        app,
        "&Size (pt):",
        sizes,
        e.font_size.clamp(8, 32) - 8,
        Width::Fixed(72),
    );
    let reset_look = p.button_beside(app, "Reset editor appearance");
    let preview = p.info(app, "Preview:", "The quick brown fox -> != == 0O 1lI {}[]");
    let preview_font = move |app: &mut App| {
        let name = if app[font].item_index() <= 0 {
            super::settings::resolve_font(app, super::settings::MONO_STACK)
        } else {
            app[font].selected_text().unwrap_or("Monospace").to_string()
        };
        let size = 8 + app[font_size].item_index().max(0);
        app[preview].ctl.set_font(Font {
            name,
            size,
            ..Font::default()
        });
    };
    preview_font(app);
    for combo in [font, font_size] {
        app[combo].on_select.set(move |app, sender, _| {
            app.defer_until_back(sender.base().id(), preview_font);
        });
    }
    // Reset puts the controls of this page back; the Editor Display options clear when OK applies.
    let reset_pending = std::rc::Rc::new(std::cell::Cell::new(false));
    let reset_flag = reset_pending.clone();
    let tab_width = p.edit(
        app,
        "&Tab width:",
        &e.tab_width.to_string(),
        Width::Fixed(56),
    );
    let hover = p.edit_beside(app, "&Hover delay (ms):", &e.hover_delay.to_string(), 72);
    p.group(app, "Display");
    p.columns(2);
    let line_numbers = p.check(app, "&Line numbers", e.line_numbers);
    let current_line = p.check(app, "Highlight the &current line", e.current_line);
    let guides = p.check(app, "&Indent guides", e.indent_guides);
    let folding = p.check(app, "Code f&olding", e.folding);
    let minimap = p.check(app, "&Minimap", e.minimap);
    let inlay = p.check(
        app,
        "I&nlay type hints (rust-analyzer)",
        !settings.no_inlay_hints,
    );
    let dark = p.check(app, "&Dark colors", e.dark);
    app[reset_look].ctl.on_click.set(move |app, _, _| {
        reset_flag.set(true);
        app[font].set_item_index(0);
        app[font_size].set_item_index(2);
        preview_font(app);
        for c in [line_numbers, current_line, guides, folding, minimap] {
            app[c].set_checked(true);
        }
    });
    p.group(app, "Tabs");
    p.columns(1);
    let tab_max = p.check(
        app,
        "Double-click a tab to ma&ximize the editor",
        feature_values.get(super::layout::SET_DBLCLICK) != Some("false"),
    );
    // Saving: the settings of File > Save Behavior > Auto Save and File > Save Behavior > Tidy on Save (the same keys).
    use super::features::files::{
        SET_AUTO_SAVE, SET_AUTO_SAVE_DELAY, SET_FINAL, SET_TRIM, SET_TRIM_FINAL,
    };
    p.group(app, "Saving");
    let mode = match feature_values.get(SET_AUTO_SAVE) {
        Some("afterDelay") => 1,
        Some("onFocusChange") => 2,
        _ => 0,
    };
    let auto_save = p.combo(
        app,
        "&Auto save:",
        vec![
            "Off".into(),
            "After a delay".into(),
            "When the editor loses focus".into(),
        ],
        mode,
        Width::Fixed(200),
    );
    let auto_delay = p.edit_beside(
        app,
        "Dela&y (ms):",
        feature_values.get(SET_AUTO_SAVE_DELAY).unwrap_or("1000"),
        72,
    );
    // The delay only means something while auto save is "After a delay".
    app[auto_delay].ctl.set_enabled(mode == 1);
    app[auto_save].on_select.set(move |app, sender, _| {
        let after_delay = sender
            .downcast_mut::<ComboBox>()
            .is_some_and(|c| c.item_index() == 1);
        app[auto_delay].ctl.set_enabled(after_delay);
    });
    let trim = p.check(
        app,
        "Trim t&railing whitespace on save",
        feature_values.get_bool(SET_TRIM, false),
    );
    let final_newline = p.check(
        app,
        "Insert a final ne&wline on save",
        feature_values.get_bool(SET_FINAL, false),
    );
    let trim_final = p.check(
        app,
        "Trim final newlines on sa&ve",
        feature_values.get_bool(SET_TRIM_FINAL, false),
    );
    // .editorconfig files set the indentation, line ends, encoding and tidying per file.
    let editorconfig = p.check(
        app,
        "Use .editor&config files (indentation, line ends, encoding, tidying)",
        feature_values.get(super::editorconfig_ui::SET_ENABLED) != Some("false"),
    );
    built.push(("Editor".into(), p.finish(app)));
    trace.mark("Editor");

    // Form Designer.
    let d = &settings.designer;
    let mut p = new_page(app);
    p.group(app, "Grid");
    let grid_x = p.edit(
        app,
        "Grid size &X:",
        &d.grid_x.to_string(),
        Width::Fixed(56),
    );
    let grid_y = p.edit_beside(app, "&Y:", &d.grid_y.to_string(), 56);
    p.columns(2);
    let show_grid = p.check(app, "Show the &grid", d.show_grid);
    let snap = p.check(app, "S&nap to the grid", d.snap_to_grid);
    p.columns(1);
    let grid_major = p.combo(
        app,
        "Ma&jor dots:",
        vec![
            "None".into(),
            "Every 5th dot".into(),
            "Every 10th dot".into(),
        ],
        match d.grid_major {
            10 => 2,
            5 => 1,
            _ => 0,
        },
        Width::Fixed(160),
    );
    p.group(app, "Guides");
    p.columns(2);
    let use_guides = p.check(app, "&Alignment guides", d.guides);
    let baselines = p.check(app, "Snap to text &baselines", d.baselines);
    let distances = p.check(app, "Show &distances while dragging", d.distances);
    let anchors = p.check(app, "Show anc&hors", d.anchors);
    p.gap(2);
    p.note(app, "Guides snap to edges, centers and spacing; distances show the position or size while dragging. Hold Alt while dragging to place freely (no guides, no grid).");
    let snap_distance = p.edit(
        app,
        "Snap dis&tance:",
        &d.snap_distance.to_string(),
        Width::Fixed(56),
    );
    let scheme = crate::designer::guides::GuideColors::SCHEMES
        .iter()
        .position(|s| s.eq_ignore_ascii_case(&d.guide_colors))
        .unwrap_or(0);
    let guide_colors = p.combo(
        app,
        "Guide &colors:",
        crate::designer::guides::GuideColors::SCHEMES
            .iter()
            .map(|s| s.to_string())
            .collect(),
        scheme as i32,
        Width::Fixed(160),
    );
    p.group(app, "Spacing");
    let spacing = p.edit(
        app,
        "Control &spacing:",
        &d.spacing.to_string(),
        Width::Fixed(56),
    );
    let padding = p.edit_beside(app, "Container &padding:", &d.padding.to_string(), 56);
    built.push(("Form Designer".into(), p.finish(app)));
    trace.mark("Form Designer");

    // Languages: each one's build tool and language server, as set or
    // found.
    let mut p = new_page(app);
    p.text(app, "Each language's build tool and language server. An empty box uses the one found; a language without a language server has its files highlighted only.");
    // (language, build tool box, language server box).
    type LanguageBoxes = (&'static str, Option<Handle<Edit>>, Option<Handle<Edit>>);
    let mut language_boxes: Vec<LanguageBoxes> = Vec::new();
    // Each language's toolchain in WSL too (Windows with WSL), filled in
    // from a worker: starting a distribution takes seconds.
    let in_wsl = !cfg!(test) && crate::remote::wsl::wsl_exe().is_some();
    let mut wsl_rows: Vec<(&'static str, Handle<Label>)> = Vec::new();
    for l in crate::lang::all()
        .iter()
        .copied()
        .filter(|l| !l.has_options_page())
    {
        let paths = settings.tool_paths(l.id());
        let exts: Vec<String> = l.extensions().iter().map(|e| format!(".{e}")).collect();
        p.group(app, &format!("{}  ({})", l.name(), exts.join(" ")));
        let toolchain = l.toolchain().map(|tc| {
            let id = l.id();
            let status = move |text: &str| {
                let tc = crate::lang::by_id(id)
                    .and_then(|l| l.toolchain())
                    .expect("the language's toolchain");
                Status::of(tc.locate(text).as_deref(), tc.install_hint())
            };
            p.path_with_install(
                app,
                &format!("{}:", tc.program()),
                &paths.toolchain,
                "Automatic",
                status,
                hook(id, Part::Toolchain),
            )
        });
        let server = l.server().map(|s| {
            let id = l.id();
            let toolchain_text = paths.toolchain.clone();
            let status = move |text: &str| {
                let s = crate::lang::by_id(id)
                    .and_then(|l| l.server())
                    .expect("the language's server");
                let paths = crate::lang::ToolPaths {
                    toolchain: toolchain_text.clone(),
                    server: text.to_string(),
                };
                match s.command(&paths) {
                    Some((exe, _)) => match s.check(&exe, &paths) {
                        Ok(()) => Status::found(format!("Found: {}", exe.display())),
                        Err(e) => Status::missing(e),
                    },
                    None if text.is_empty() => {
                        Status::missing("Not found: syntax highlighting only.")
                    }
                    None => Status::missing("Not found: this file or command does not exist."),
                }
            };
            p.path_with_install(
                app,
                &format!("{}:", s.name()),
                &paths.server,
                "Automatic",
                status,
                hook(id, Part::Server),
            )
        });
        if in_wsl && !crate::remote::wsl::language_tools(l.id()).is_empty() {
            let row = p.note(app, "In WSL: checking...");
            wsl_rows.push((l.id(), row));
        }
        language_boxes.push((l.id(), toolchain, server));
    }
    p.end_group();
    p.text(
        app,
        "Languages with a page of their own (Rust, Python...) set their programs there.",
    );
    let lp_page = p.page();
    built.push(("Languages".into(), p.finish(app)));
    trace.mark("Languages");
    if !wsl_rows.is_empty() {
        // Each distribution on its own worker (a stopped one takes seconds
        // to start); the rows show each as it answers.
        use crate::remote::wsl;
        type Found = std::sync::Arc<std::sync::Mutex<Vec<(String, Option<Vec<wsl::WslTool>>)>>>;
        let found: Found = Default::default();
        let show = move |found: &Found,
                         sender: &ccl::app::AppSender,
                         rows: Vec<(&'static str, Handle<Label>)>| {
            let now = found
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone();
            sender.queue(move |app| {
                for (id, row) in rows {
                    if let Some(l) = app.get_mut::<Label>(row.id()) {
                        l.set_caption(wsl::language_line(id, &now));
                    }
                }
                super::options_layout::relayout_page(app, lp_page);
            });
        };
        let sender = app.sender();
        std::thread::spawn(move || {
            let distros = wsl::distros();
            *found
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = distros
                .iter()
                .map(|d| (d.clone(), wsl::tools_known(d)))
                .collect();
            show(&found, &sender, wsl_rows.clone());
            for d in distros
                .into_iter()
                .filter(|d| wsl::tools_known(d).is_none())
            {
                let (found, sender, rows) = (found.clone(), sender.clone(), wsl_rows.clone());
                std::thread::spawn(move || {
                    let tools = wsl::tools_cached(&d);
                    if let Some(e) = found
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .iter_mut()
                        .find(|e| e.0 == d)
                    {
                        e.1 = Some(tools);
                    }
                    show(&found, &sender, rows);
                });
            }
        });
    }

    // AI Assistant.
    let mut p = new_page(app);
    p.group(app, "Provider");
    let at = PROVIDERS
        .iter()
        .position(|p| p.id == ai.provider)
        .unwrap_or(PROVIDERS.len() - 1) as i32;
    let provider = p.combo(
        app,
        "&Provider:",
        PROVIDERS.iter().map(|p| p.name.to_string()).collect(),
        at,
        Width::Fixed(280),
    );
    let base_url = p.edit(app, "Server (base &URL):", &ai.base_url, Width::Fill);
    let model = p.combo(
        app,
        "&Model:",
        assistant::provider(&ai.provider)
            .map(|p| p.models.iter().map(|m| m.to_string()).collect())
            .unwrap_or_default(),
        -1,
        Width::Fill,
    );
    app[model].set_style(ComboBoxStyle::DropDown);
    app[model].set_text(ai.model.clone());
    let fetch = p.button_beside(app, "F&etch Models");
    p.group(app, "API key");
    let key_env = p.edit(app, "Key &variable:", &ai.key_env, Width::Fixed(240));
    app[key_env].set_text_hint("e.g. GEMINI_API_KEY");
    let key_state = p.note(app, "");
    p.note(
        app,
        "The environment variable that holds the API key: best, the key stays out of every file.",
    );
    let api_key = p.edit(app, "Or the &key:", &ai.api_key, Width::Fill);
    app[api_key].set_password_char(Some('*'));
    app[api_key].set_text_hint("This session only (not saved)");
    p.note(app, "Not saved: name a variable to keep it.");
    p.group(app, "Approval");
    let auto = p.check(
        app,
        "Let the assistant build, test and design &without asking",
        ai.auto_approve,
    );
    p.note(
        app,
        "Deleting, committing and commands still ask, unless the approval mode is YOLO.",
    );
    let review = p.combo(
        app,
        "&Approval mode:",
        crate::ai::permissions::ApprovalMode::ALL
            .iter()
            .map(|m| m.label().to_string())
            .collect(),
        ai.mode.index() as i32,
        Width::Fixed(280),
    );
    p.note(app, "Ask: each edit waits for review as a diff. Auto-accept edits: edits apply at once (undoable). YOLO: nothing asks, commands included.");
    p.group(app, "MCP server");
    let mcp_port = p.edit(
        app,
        "MCP p&ort:",
        &ai.mcp_port.to_string(),
        Width::Fixed(80),
    );
    p.note(app, "0: off. Other agents use the IDE's tools over MCP.");
    let exe = std::env::current_exe()
        .map(|e| e.display().to_string())
        .unwrap_or_else(|_| "final-forge".into());
    p.read_only(
        app,
        "Server URL:",
        &format!("http://127.0.0.1:{}/mcp", ai.mcp_port),
    );
    // The stdio form: the bridge reads the token and the port by itself.
    p.read_only(
        app,
        "Claude Code:",
        &format!("claude mcp add final-forge -- \"{exe}\" --mcp-stdio"),
    );
    let copy_http = p.button_beside(app, "Copy HTTP Command with Token");
    app[copy_http]
        .ctl
        .set_hint("Copies the command for Claude Code over HTTP, with the token in it");
    app[copy_http].ctl.set_show_hint(true);
    p.read_only(app, "stdio agents:", &format!("\"{exe}\" --mcp-stdio"));
    p.group(app, "What agents may do");
    let mcp_read_only = p.check(
        app,
        "Read-&only mode: agents can look, not change anything",
        ai.mcp.read_only,
    );
    let mcp_mode = p.combo(
        app,
        "Approval mode for &agents:",
        crate::ai::permissions::ApprovalMode::ALL
            .iter()
            .map(|m| m.label().to_string())
            .collect(),
        ai.mcp.mode.index() as i32,
        Width::Fixed(280),
    );
    p.note(
        app,
        "Applies to agents that connect over MCP, not to the chat pane (its mode box above).",
    );
    let mcp_token = p.check(app, "Require a bearer &token", ai.mcp.require_token);
    p.read_only(
        app,
        "Token file:",
        &assistant::McpSettings::token_file()
            .map(|f| f.display().to_string())
            .unwrap_or_default(),
    );
    p.note(app, "With the token on, agents send Authorization: Bearer <the file's text>; the stdio bridge reads it by itself. The file is made when you press OK. Switched off, any program on this computer can drive the IDE.");
    let mcp_origins = p.edit(app, "Web origins:", &ai.mcp.origins, Width::Fill);
    app[mcp_origins].set_text_hint("Empty: no web page may connect. E.g. http://localhost:3000");
    let mcp_allow = p.edit(app, "Allowed t&ools:", &ai.mcp.allow, Width::Fill);
    app[mcp_allow].set_text_hint("Empty: all tools. Names separated by commas.");
    let mcp_deny = p.edit(app, "&Refused tools:", &ai.mcp.deny, Width::Fill);
    app[mcp_deny].set_text_hint("e.g. terminal_run, delete_path");
    let mcp_destructive = p.check(
        app,
        "Destructive tools (delete, rename, commit, new project) run without &asking",
        ai.mcp.auto_destructive,
    );
    let mcp_external = p.check(
        app,
        "External tools (shell commands, installers) run without askin&g",
        ai.mcp.auto_external,
    );
    let mcp_ui = p.check(
        app,
        "Commands and UI input (run_command, ui_click...) run without ask&ing",
        ai.mcp.auto_ui,
    );
    p.note(app, "Off: each of these asks you in the IDE first (Allow, Allow for This Session, Deny). YOLO mode allows everything.");
    let mcp_rate = p.edit(
        app,
        "Calls per &minute:",
        &ai.mcp.per_minute.to_string(),
        Width::Fixed(80),
    );
    let mcp_audit = p.check(
        app,
        "Log every call: mcp-audit.log and the Messages pane",
        ai.mcp.audit_log,
    );
    p.end_group();
    p.end_group();
    p.text(
        app,
        "Settings: assistant.txt beside settings.txt (outside your projects).",
    );
    let ai_layout = p.layout();
    let show_key_state = Rc::new(move |app: &mut App| {
        let var = app[key_env].text().trim().to_string();
        let text = if var.is_empty() {
            String::new()
        } else if std::env::var_os(&var).is_some() {
            format!("{var} is set.")
        } else {
            format!("{var} is not set.")
        };
        app[key_state].set_caption(text);
        ai_layout.relayout(app);
    });
    {
        let show_key_state = show_key_state.clone();
        app[key_env].on_change.set(move |app, sender, _| {
            let show = show_key_state.clone();
            app.defer_until_back(sender.base().id(), move |app| show(app));
        });
    }
    app[provider].on_select.set(move |app, sender, _| {
        let i = sender
            .downcast_ref::<ComboBox>()
            .map_or(-1, |c| c.item_index());
        let Some(p) = usize::try_from(i).ok().and_then(|i| PROVIDERS.get(i)) else {
            return;
        };
        if p.id == "custom" {
            return;
        }
        app[base_url].set_text(p.base_url);
        app[model]
            .items_mut()
            .set_from_vec(p.models.iter().map(|m| m.to_string()).collect());
        app[model].set_text(p.model);
        app[key_env].set_text(p.key_env);
    });
    let current_ai = {
        let ai = ai.clone();
        Rc::new(move |app: &App| -> AssistantConfig {
            let i = usize::try_from(app[provider].item_index()).ok();
            let p = i.and_then(|i| PROVIDERS.get(i));
            AssistantConfig {
                provider: p.map_or_else(|| "custom".to_string(), |p| p.id.to_string()),
                api: p.map_or("openai", |p| p.api).to_string(),
                max_tokens: ai.max_tokens,
                mode: usize::try_from(app[review].item_index())
                    .ok()
                    .and_then(|i| crate::ai::permissions::ApprovalMode::ALL.get(i).copied())
                    .unwrap_or(ai.mode),
                base_url: app[base_url].text().trim().to_string(),
                model: app[model].text().trim().to_string(),
                key_env: app[key_env].text().trim().to_string(),
                api_key: app[api_key].text().trim().to_string(),
                auto_approve: app[auto].checked(),
                mcp_port: app[mcp_port].text().trim().parse().unwrap_or(ai.mcp_port),
                mcp: assistant::McpSettings {
                    read_only: app[mcp_read_only].checked(),
                    require_token: app[mcp_token].checked(),
                    mode: usize::try_from(app[mcp_mode].item_index())
                        .ok()
                        .and_then(|i| crate::ai::permissions::ApprovalMode::ALL.get(i).copied())
                        .unwrap_or(ai.mcp.mode),
                    allow: app[mcp_allow].text().trim().to_string(),
                    deny: app[mcp_deny].text().trim().to_string(),
                    auto_destructive: app[mcp_destructive].checked(),
                    auto_external: app[mcp_external].checked(),
                    auto_ui: app[mcp_ui].checked(),
                    per_minute: app[mcp_rate]
                        .text()
                        .trim()
                        .parse()
                        .unwrap_or(ai.mcp.per_minute),
                    audit_log: app[mcp_audit].checked(),
                    origins: app[mcp_origins].text().trim().to_string(),
                },
                plain_http_host: ai.plain_http_host.clone(),
            }
        })
    };
    app[copy_http].ctl.on_click.set(move |app, button, _| {
        let port = app[mcp_port].text().trim().to_string();
        let with_token = app[mcp_token].checked();
        let token = with_token.then(assistant::McpSettings::token).flatten();
        if with_token && token.is_none() {
            app.message_dlg(
                "AI Assistant",
                "The token file could not be read or made.",
                MsgDlgType::Warning,
                MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
            );
            return;
        }
        app.set_clipboard_text(&claude_http_command(&port, token.as_deref()));
        if let Some(b) = button.downcast_mut::<Button>() {
            b.ctl.set_caption("Copied");
        }
    });
    {
        // The request (up to 20 s) runs on a worker; the answer comes back
        // to the dialog if it is still open.
        let current_ai = current_ai.clone();
        app[fetch].ctl.on_click.set(move |app, button, _| {
            let c = current_ai(app);
            if let Some(b) = button.downcast_mut::<Button>() {
                b.ctl.set_enabled(false);
                b.ctl.set_caption("Fetching...");
            }
            let sender = app.sender();
            std::thread::spawn(move || {
                let answer = assistant::list_models(&c);
                sender.queue(move |app| {
                    let Some(b) = app.get_mut::<Button>(fetch.id()) else {
                        return;
                    };
                    b.ctl.set_enabled(true);
                    b.ctl.set_caption("F&etch Models");
                    let note = match answer {
                        Ok(models) if !models.is_empty() => {
                            if let Some(m) = app.get_mut::<ComboBox>(model.id()) {
                                let keep = m.text().to_string();
                                m.items_mut().set_from_vec(models.clone());
                                m.set_text(keep);
                            }
                            (
                                format!("{} models: pick one from the Model box.", models.len()),
                                MsgDlgType::Information,
                            )
                        }
                        Ok(_) => (
                            "The server lists no models.".to_string(),
                            MsgDlgType::Information,
                        ),
                        Err(e) => (
                            format!("Could not list the models: {e}"),
                            MsgDlgType::Warning,
                        ),
                    };
                    app.message_dlg(
                        "AI Assistant",
                        &note.0,
                        note.1,
                        MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
                    );
                });
            });
        });
    }
    built.push(("AI Assistant".into(), p.finish(app)));
    trace.mark("AI Assistant");
    show_key_state(app);

    // The features' pages.
    for fp in feature_pages.iter_mut() {
        let mut p = new_page(app);
        p.set_install_hooks(
            install_hooks
                .iter()
                .map(|(l, part, h)| (l.to_string(), *part, h.clone()))
                .collect(),
        );
        fp.build(app, &mut p, feature_values);
        built.push((fp.caption().to_string(), p.finish(app)));
        trace.mark(fp.caption());
    }

    // Key Mappings (the Keyboard node).
    let mut p = new_page(app);
    let keyboard = super::keymap_page::keyboard_page(app, &mut p, commands, profiles);
    built.push(("Key Mappings".into(), p.finish(app)));
    trace.mark("Key Mappings");

    // The category tree.
    built.sort_by_key(|(c, _)| page_rank(c));
    let places: Vec<(Option<usize>, String)> = built
        .iter()
        .map(|(c, _)| match TREE.iter().find(|t| t.0 == c) {
            Some((_, parent, name)) => (
                parent.and_then(|p| built.iter().position(|(b, _)| b == p)),
                name.to_string(),
            ),
            None => (None, c.clone()),
        })
        .collect();
    let nav = Rc::new(RefCell::new(Nav {
        listed: (0..built.len()).collect(),
        places,
        pages: built,
        current: 0,
    }));
    fill_tree(app, list, &nav.borrow());
    // Shows page `i` (an index into the pages) and selects it in the tree.
    let show_page = {
        let nav = nav.clone();
        Rc::new(move |app: &mut App, i: usize| {
            let mut n = nav.borrow_mut();
            n.current = i;
            let page = n.pages[i].1.page();
            if app
                .control(page)
                .is_some_and(|c| c.ctl().parent().is_none())
            {
                app.set_parent(page, Some(host.id()));
            }
            for (j, (_, l)) in n.pages.iter().enumerate() {
                if let Some(c) = app.control_mut(l.page()) {
                    c.ctl_mut().set_visible(j == i);
                }
            }
            app[title].set_caption(n.title(i));
            let node = app[list].items().find_data(i as u64);
            if app[list].selected() != node {
                app[list].set_selected(node);
                app[list].ctl.invalidate();
            }
            let layout = n.pages[i].1.clone();
            drop(n);
            layout.relayout(app);
        })
    };
    {
        let (nav, show_page) = (nav.clone(), show_page.clone());
        app[list].on_change.set(move |app, sender, args| {
            let data = args.node.and_then(|n| {
                sender
                    .downcast_ref::<ccl::comctrls::TreeView>()
                    .and_then(|t| t.items().get(n))
                    .map(|n| n.data)
            });
            let Some(i) = data.map(|d| d as usize) else {
                return;
            };
            if i != nav.borrow().current {
                let show_page = show_page.clone();
                app.defer_until_back(sender.base().id(), move |app| show_page(app, i));
            }
        });
    }
    // The search: the pages whose title or any text on them has the words.
    {
        let (nav, show_page) = (nav.clone(), show_page.clone());
        let texts: Vec<String> = nav
            .borrow()
            .pages
            .iter()
            .map(|(caption, l)| {
                let mut all = caption.to_lowercase();
                for id in app.descendants(l.page()) {
                    if let Some(c) = app.control(id) {
                        all.push('\n');
                        all.push_str(&c.ctl().caption().replace('&', "").to_lowercase());
                    }
                }
                all
            })
            .collect();
        let refilter = move |app: &mut App| {
            let q = app[search].text().trim().to_lowercase();
            let words: Vec<&str> = q.split_whitespace().collect();
            let listed: Vec<usize> = (0..texts.len())
                .filter(|i| words.iter().all(|w| texts[*i].contains(w)))
                .collect();
            // The best match shows: a page whose title has the words, else
            // the first (the page shown stays when the box is cleared).
            let best = listed
                .iter()
                .copied()
                .find(|i| {
                    words
                        .iter()
                        .all(|w| nav.borrow().pages[*i].0.to_lowercase().contains(w))
                })
                .or(listed.first().copied());
            let current = nav.borrow().current;
            let next = if words.is_empty() {
                Some(current)
            } else {
                best
            };
            nav.borrow_mut().listed = listed;
            fill_tree(app, list, &nav.borrow());
            if let Some(i) = next {
                show_page(app, i);
            }
        };
        app[search].on_change.set(move |app, sender, _| {
            let refilter = refilter.clone();
            app.defer_until_back(sender.base().id(), move |app| refilter(app));
        });
        // Down or Enter in the search box: on to the list.
        app[search].ctl.on_key_down.set(move |app, sender, args| {
            if matches!(args.key, Some(VirtualKey::DOWN | VirtualKey::RETURN))
                && args.shift.is_empty()
            {
                args.key = None;
                app.defer_until_back(sender.base().id(), move |app| {
                    app.set_focus(list.id());
                });
            }
        });
    }
    // Ctrl+Tab and Ctrl+PgDn / PgUp: the next or previous page, its first
    // control focused unless the list or the search box has the focus.
    {
        let (nav, show_page) = (nav.clone(), show_page.clone());
        app[f].form.ctl.on_key_down.set(move |app, sender, args| {
            let Some(k) = args.key else { return };
            let ctrl = args.shift.contains(ShiftKey::Ctrl) && !args.shift.contains(ShiftKey::Alt);
            let shift = args.shift.contains(ShiftKey::Shift);
            if ctrl
                && !shift
                && (k == VirtualKey::from_char('e') || k == VirtualKey::from_char('f'))
            {
                args.key = None;
                app.defer_until_back(sender.base().id(), move |app| {
                    app.set_focus(search.id());
                    app[search].select_all();
                });
                return;
            }
            let forward = match k {
                VirtualKey::TAB if ctrl => !shift,
                VirtualKey::NEXT if ctrl && !shift => true,
                VirtualKey::PRIOR if ctrl && !shift => false,
                _ => return,
            };
            args.key = None;
            let (listed, current) = {
                let n = nav.borrow();
                (n.listed.clone(), n.current)
            };
            if listed.is_empty() {
                return;
            }
            let at = listed.iter().position(|x| *x == current);
            let next = match (at, forward) {
                (Some(a), true) => listed[(a + 1) % listed.len()],
                (Some(a), false) => listed[(a + listed.len() - 1) % listed.len()],
                (None, _) => listed[0],
            };
            let (show_page, nav) = (show_page.clone(), nav.clone());
            app.defer_until_back(sender.base().id(), move |app| {
                let keep = app
                    .focused()
                    .is_some_and(|f| f == list.id() || f == search.id());
                show_page(app, next);
                if !keep {
                    let page = nav.borrow().pages[next].1.page();
                    app.sync();
                    if let Some(first) = app.tab_order_list(page).first().copied() {
                        app.set_focus(first);
                    } else {
                        app.set_focus(list.id());
                    }
                }
            });
        });
    }

    // Opened at a page (Ide::show_options), else where it was last closed.
    let bare = |s: &str| s.replace('&', "").trim().to_ascii_lowercase();
    let start = START_PAGE.with(|s| s.borrow().clone());
    let want = start.clone().unwrap_or(last_page);
    let at = nav
        .borrow()
        .pages
        .iter()
        .position(|(c, _)| bare(c) == bare(&want))
        .unwrap_or(0);
    show_page(app, at);
    app.sync();
    // Focus once the dialog shows: the page's first control when opened at
    // a page, else the category list.
    let first = if start.is_some() {
        app.tab_order_list(nav.borrow().pages[at].1.page())
            .first()
            .copied()
    } else {
        None
    };
    let target = first.unwrap_or(list.id());
    app.sender().queue(move |app| {
        app.set_focus(target);
    });
    trace.mark("the tree, the search and the page shown");
    trace.total();
    let r = app.show_modal(me);
    if let Some(form) = app.control(me) {
        let page = nav.borrow().pages[nav.borrow().current].0.clone();
        let size = form.ctl().size();
        LAST.with(|l| *l.borrow_mut() = Some((size.cx, size.cy, page)));
    }
    let num = |app: &App, e: Handle<Edit>, lo: i64, hi: i64, fallback: i64| {
        app[e]
            .text()
            .trim()
            .parse::<i64>()
            .map_or(fallback, |n| n.clamp(lo, hi))
    };
    let on = |app: &App, c: Handle<CheckBox>| app[c].checked();
    let mut assistant = current_ai(app);
    if r == ModalResult::Ok {
        confirm_plain_http(app, &mut assistant);
        for fp in feature_pages.iter_mut() {
            fp.apply(app, feature_values);
        }
        feature_values.set(
            SET_AUTO_SAVE,
            ["", "afterDelay", "onFocusChange"][usize::try_from(app[auto_save].item_index())
                .unwrap_or(0)
                .min(2)],
        );
        let delay = app[auto_delay]
            .text()
            .trim()
            .parse::<u64>()
            .map_or(1000, |n| n.clamp(200, 60_000));
        feature_values.set(
            SET_AUTO_SAVE_DELAY,
            if delay == 1000 {
                String::new()
            } else {
                delay.to_string()
            },
        );
        if reset_pending.get() {
            for k in super::features::editor::APPEARANCE_KEYS {
                feature_values.set(k, "");
            }
        }
        feature_values.set(
            super::layout::SET_DBLCLICK,
            if on(app, tab_max) { "" } else { "false" },
        );
        for (key, check) in [
            (SET_TRIM, trim),
            (SET_FINAL, final_newline),
            (SET_TRIM_FINAL, trim_final),
        ] {
            feature_values.set(key, if on(app, check) { "true" } else { "" });
        }
        feature_values.set(
            super::editorconfig_ui::SET_ENABLED,
            if on(app, editorconfig) { "" } else { "false" },
        );
    }
    let result = (r == ModalResult::Ok).then(|| OptionsResult {
        editor: EditorOptions {
            font_name: if app[font].item_index() <= 0 {
                super::settings::MONO_STACK.to_string()
            } else {
                app[font]
                    .selected_text()
                    .map_or_else(|| e.font_name.clone(), str::to_string)
            },
            font_size: 8 + app[font_size].item_index().clamp(0, 24),
            tab_width: num(app, tab_width, 1, 16, e.tab_width as i64) as usize,
            line_numbers: on(app, line_numbers),
            current_line: on(app, current_line),
            indent_guides: on(app, guides),
            folding: on(app, folding),
            minimap: on(app, minimap),
            dark: on(app, dark),
            hover_delay: num(app, hover, 0, 5000, e.hover_delay as i64) as u32,
        },
        designer: DesignerOptions {
            grid_x: num(app, grid_x, 2, 64, d.grid_x as i64) as i32,
            grid_y: num(app, grid_y, 2, 64, d.grid_y as i64) as i32,
            show_grid: on(app, show_grid),
            grid_major: [0, 5, 10][app[grid_major].item_index().clamp(0, 2) as usize],
            snap_to_grid: on(app, snap),
            guides: on(app, use_guides),
            anchors: on(app, anchors),
            baselines: on(app, baselines),
            distances: on(app, distances),
            spacing: num(app, spacing, 0, 64, d.spacing as i64) as i32,
            padding: num(app, padding, 0, 64, d.padding as i64) as i32,
            snap_distance: num(app, snap_distance, 0, 32, d.snap_distance as i64) as i32,
            guide_colors: {
                let i = app[guide_colors].item_index();
                crate::designer::guides::GuideColors::SCHEMES
                    .get(usize::try_from(i).unwrap_or(0))
                    .unwrap_or(&"Standard")
                    .to_string()
            },
        },
        external_editor: app[external].text().trim().to_string(),
        inlay_hints: on(app, inlay),
        key_profiles: keyboard.borrow().profiles.clone(),
        assistant,
        languages: language_boxes
            .iter()
            .map(|(id, toolchain, server)| {
                let text = |e: &Option<Handle<Edit>>| {
                    e.map(|e| app[e].text().trim().to_string())
                        .unwrap_or_default()
                };
                (
                    id.to_string(),
                    crate::lang::ToolPaths {
                        toolchain: text(toolchain),
                        server: text(server),
                    },
                )
            })
            .collect(),
    });
    // The pages never shown are not in the dialog.
    for (_, l) in &nav.borrow().pages {
        if app
            .control(l.page())
            .is_some_and(|c| c.ctl().parent().is_none())
        {
            app.destroy(l.page());
        }
    }
    app.destroy(f);
    result
}

/// The command that connects Claude Code to the server on `port` over HTTP.
fn claude_http_command(port: &str, token: Option<&str>) -> String {
    let header = token.map_or(String::new(), |t| {
        format!(" --header \"Authorization: Bearer {t}\"")
    });
    format!("claude mcp add --transport http final-forge http://127.0.0.1:{port}/mcp{header}")
}

/// Asks before the key goes to another computer unencrypted; refused, requests to that server
/// fail and say why.
fn confirm_plain_http(app: &mut App, config: &mut AssistantConfig) {
    let Some(host) = config
        .key_exposed_to()
        .filter(|h| *h != config.plain_http_host)
    else {
        return;
    };
    let r = ccl::dialogs::message_dlg_def(
        app,
        "AI Assistant",
        &format!(
            "The server address is plain HTTP: the API key and everything you send can be read on the way to {host}.\n\nSend the key to {host} anyway?"
        ),
        MsgDlgType::Warning,
        MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
        MsgDlgBtn::No,
    );
    if r == ModalResult::Yes {
        config.plain_http_host = host;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pressed_key_becomes_a_shortcut_but_a_modifier_alone_does_not() {
        let ctrl_shift = ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Shift]);
        assert_eq!(
            pressed_shortcut(VirtualKey::from_char('k'), ctrl_shift)
                .map(|s| s.to_string())
                .as_deref(),
            Some("Ctrl+Shift+K")
        );
        assert_eq!(
            pressed_shortcut(VirtualKey::CONTROL, ShiftState::of(&[ShiftKey::Ctrl])),
            None
        );
    }

    /// Drives the dialog from idle: `keys` once it shows, in order.
    fn run_dialog(
        settings: &super::super::Settings,
        ai: &AssistantConfig,
        keys: Vec<&'static str>,
    ) -> (Option<OptionsResult>, Vec<String>) {
        run_dialog_with(
            settings,
            ai,
            keys,
            &mut super::super::features::FeatureSettings::default(),
        )
    }

    fn run_dialog_with(
        settings: &super::super::Settings,
        ai: &AssistantConfig,
        keys: Vec<&'static str>,
        values: &mut super::super::features::FeatureSettings,
    ) -> (Option<OptionsResult>, Vec<String>) {
        let mut app = App::headless();
        let main = app.create_form::<Form>();
        app.show_form(main);
        let seen: Rc<RefCell<Vec<String>>> = Rc::default();
        let (log, mut queue) = (seen.clone(), keys.into_iter());
        app.on_idle.set(move |app, _| {
            let Some(f) = app.screen.active_form().filter(|f| *f != main.id()) else {
                return;
            };
            // The page shown: the category tree's choice.
            let tree = app
                .descendants(f)
                .into_iter()
                .find_map(|id| app.get::<ccl::comctrls::TreeView>(id));
            let page = tree
                .and_then(|t| {
                    t.selected()
                        .and_then(|n| t.items().get(n))
                        .map(|n| n.text.clone())
                })
                .unwrap_or_default();
            log.borrow_mut().push(page);
            if let Some(k) = queue.next() {
                let sc = ShortCut::parse(k).unwrap();
                app.key_down(sc.key.unwrap(), sc.shift);
            }
        });
        let mut pages = Vec::new();
        let r = options_dialog(
            &mut app,
            settings,
            ai,
            &[],
            crate::keys::KeyProfiles::default(),
            &mut pages,
            values,
            &[],
        );
        let seen = seen.borrow().clone();
        (r, seen)
    }

    /// Opens the dialog at `page`, runs `act` on it once it shows, and closes it.
    fn on_page(
        page: &str,
        settings: &super::super::Settings,
        ai: &AssistantConfig,
        act: impl Fn(&mut App, &[ComponentId]) + 'static,
    ) {
        let mut app = App::headless();
        let main = app.create_form::<Form>();
        app.show_form(main);
        let ran = Rc::new(std::cell::Cell::new(false));
        let once = ran.clone();
        app.on_idle.set(move |app, _| {
            let Some(f) = app.screen.active_form().filter(|f| *f != main.id()) else {
                return;
            };
            if !once.replace(true) {
                let all = app.descendants(f);
                act(app, &all);
            }
            app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
        });
        set_start_page(Some(page.into()));
        let command = |name: &str, cmd, key| CommandInfo {
            name: name.into(),
            cmd,
            item: None,
            default: ShortCut::parse(key).unwrap(),
            caption: name.into(),
        };
        options_dialog(
            &mut app,
            settings,
            ai,
            &[
                command("Save", super::super::IdeCommand::Save, "Ctrl+S"),
                command("Delete", super::super::IdeCommand::Delete, "Ctrl+Del"),
            ],
            crate::keys::KeyProfiles::default(),
            &mut Vec::new(),
            &mut super::super::features::FeatureSettings::default(),
            &[],
        );
        set_start_page(None);
        assert!(ran.get(), "the dialog did not show");
    }

    #[test]
    fn fetch_models_shows_that_it_is_fetching() {
        let mut ai = AssistantConfig::for_provider(&PROVIDERS[0]);
        // Nobody answers there, and no key is at hand.
        ai.base_url = "http://127.0.0.1:9/v1".into();
        ai.key_env = String::new();
        on_page("AI Assistant", &Default::default(), &ai, |app, all| {
            let fetch = *all
                .iter()
                .find(|id| {
                    app.get::<Button>(**id)
                        .is_some_and(|b| b.ctl.caption().replace('&', "") == "Fetch Models")
                })
                .expect("the Fetch Models button");
            app.click(fetch);
            let b = app.get::<Button>(fetch).unwrap();
            assert_eq!((b.ctl.caption(), b.ctl.enabled()), ("Fetching...", false));
        });
    }

    #[test]
    fn the_font_boxes_change_the_preview() {
        let mut settings = super::super::Settings::default();
        settings.editor.font_name = "Courier New".into();
        settings.editor.font_size = 10;
        let ai = AssistantConfig::for_provider(&PROVIDERS[0]);
        on_page("Editor", &settings, &ai, |app, all| {
            let combo = |app: &App, text: &str| {
                *all.iter()
                    .find(|id| {
                        app.get::<ComboBox>(**id)
                            .is_some_and(|c| c.selected_text() == Some(text))
                    })
                    .unwrap_or_else(|| panic!("no box shows {text}"))
            };
            let preview = |app: &App| {
                all.iter()
                    .filter_map(|id| app.get::<Label>(*id))
                    .find(|l| l.caption().starts_with("The quick brown fox"))
                    .map(|l| (l.ctl.font().name.clone(), l.ctl.font().size))
                    .expect("the preview")
            };
            let (font, size) = (combo(app, "Courier New"), combo(app, "10"));
            assert_eq!(preview(app), ("Courier New".to_string(), 10));
            app.set_focus(size);
            app.key_down(VirtualKey::DOWN, ShiftState::empty());
            assert_eq!(preview(app), ("Courier New".to_string(), 11));
            app.set_focus(font);
            app.key_down(VirtualKey::UP, ShiftState::empty());
            assert_ne!(preview(app).0, "Courier New");
        });
    }

    #[test]
    fn a_command_chosen_in_the_key_list_shows_its_key() {
        let ai = AssistantConfig::for_provider(&PROVIDERS[0]);
        on_page("Key Mappings", &Default::default(), &ai, |app, all| {
            let list = *all
                .iter()
                .find(|id| app.get::<ListBox>(**id).is_some())
                .expect("the list of commands");
            app.set_focus(list);
            app.key_down(VirtualKey::DOWN, ShiftState::empty());
            assert_eq!(app.get::<ListBox>(list).unwrap().item_index(), 1);
            assert!(
                all.iter()
                    .filter_map(|id| app.get::<Label>(*id))
                    .any(|l| l.caption().contains(" key, from the ")),
                "the note does not name the profile"
            );
        });
    }

    #[test]
    fn the_shown_mcp_command_is_the_stdio_one_and_holds_no_token() {
        let mut ai = AssistantConfig::for_provider(&PROVIDERS[0]);
        // Without a token the copied command is the plain one; with it the file of the user
        // running the test would be read.
        ai.mcp.require_token = false;
        let mut app = App::headless();
        let main = app.create_form::<Form>();
        app.show_form(main);
        let texts: Rc<RefCell<Vec<String>>> = Rc::default();
        let log = texts.clone();
        app.on_idle.set(move |app, _| {
            let Some(f) = app.screen.active_form().filter(|f| *f != main.id()) else {
                return;
            };
            let all = app.descendants(f);
            *log.borrow_mut() = all
                .iter()
                .filter_map(|id| app.get::<Edit>(*id))
                .map(|e| e.text().to_string())
                .collect();
            // Pressed, its caption says so.
            let copy = all.into_iter().find(|id| {
                app.get::<Button>(*id)
                    .is_some_and(|b| b.ctl.caption().contains("with Token"))
            });
            if let Some(b) = copy {
                app.click(b);
            }
            app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
        });
        set_start_page(Some("AI Assistant".into()));
        options_dialog(
            &mut app,
            &super::super::Settings::default(),
            &ai,
            &[],
            crate::keys::KeyProfiles::default(),
            &mut Vec::new(),
            &mut super::super::features::FeatureSettings::default(),
            &[],
        );
        set_start_page(None);
        let texts = texts.borrow();
        let shown: Vec<&String> = texts
            .iter()
            .filter(|t| t.contains("claude mcp add"))
            .collect();
        assert_eq!(shown.len(), 1, "{texts:?}");
        assert!(
            shown[0].starts_with("claude mcp add final-forge -- \"")
                && shown[0].ends_with("\" --mcp-stdio"),
            "{shown:?}"
        );
        assert!(!texts.iter().any(|t| t.contains("Bearer")), "{texts:?}");
        assert_eq!(
            app.clipboard_text(),
            format!(
                "claude mcp add --transport http final-forge http://127.0.0.1:{}/mcp",
                ai.mcp_port
            )
        );
        assert_eq!(
            claude_http_command("8765", Some("secret")),
            "claude mcp add --transport http final-forge http://127.0.0.1:8765/mcp --header \"Authorization: Bearer secret\""
        );
    }

    #[test]
    fn a_key_for_a_plain_http_server_is_confirmed_once() {
        use ccl::widgetset::NoGui;
        let mut ai = AssistantConfig::for_provider(&PROVIDERS[0]);
        ai.api_key = "k".into();
        let ask = |ai: &mut AssistantConfig, answer: Option<ModalResult>| {
            let mut ws = NoGui::new();
            ws.prompt_answer = answer;
            let mut app = App::new(Box::new(ws));
            confirm_plain_http(&mut app, ai);
            app.widgetset_as::<NoGui>().unwrap().prompts.len()
        };
        assert_eq!(ask(&mut ai, None), 0, "{}", ai.base_url);
        ai.base_url = "http://localhost:8080/v1".into();
        assert_eq!(ask(&mut ai, None), 0);
        ai.base_url = "http://ai.example.com/v1".into();
        // No is the default.
        assert_eq!(ask(&mut ai, None), 1);
        assert_eq!(ai.plain_http_host, "");
        assert_eq!(ask(&mut ai, Some(ModalResult::Yes)), 1);
        assert_eq!(ai.plain_http_host, "ai.example.com");
        assert_eq!(ask(&mut ai, None), 0);
        ai.base_url = "http://other.example.com/v1".into();
        assert_eq!(ask(&mut ai, None), 1);
    }

    /// The Editor page's Saving group shows the File menu's settings (auto save, tidy on save) and OK
    /// writes them back as they were.
    #[test]
    fn the_editor_page_keeps_the_saving_settings() {
        use super::super::features::FeatureSettings;
        let ai = AssistantConfig::for_provider(&PROVIDERS[0]);
        let settings = super::super::Settings::default();
        set_start_page(Some("Editor".into()));
        let mut values = FeatureSettings::default();
        values.set("files.auto_save", "afterDelay");
        values.set("files.auto_save_delay", "2500");
        values.set("files.trim_trailing_whitespace", "true");
        let (r, _) = run_dialog_with(&settings, &ai, vec!["Enter"], &mut values);
        assert!(r.is_some());
        assert_eq!(values.get("files.auto_save"), Some("afterDelay"));
        assert_eq!(values.get("files.auto_save_delay"), Some("2500"));
        assert!(values.get_bool("files.trim_trailing_whitespace", false));
        assert!(
            !values.get_bool("files.insert_final_newline", false)
                && values.get("files.trim_final_newlines").is_none()
        );
        // Nothing set: nothing written.
        let mut none = FeatureSettings::default();
        let (r, _) = run_dialog_with(&settings, &ai, vec!["Enter"], &mut none);
        set_start_page(None);
        assert!(r.is_some());
        assert_eq!(none, FeatureSettings::default());
    }

    #[test]
    fn ok_keeps_every_setting_and_the_keys_move_between_pages() {
        let mut settings = super::super::Settings {
            external_editor: "notepad".into(),
            ..Default::default()
        };
        settings.editor.minimap = true;
        settings.designer.grid_x = 10;
        settings.set_tool_paths(
            "craw",
            crate::lang::ToolPaths {
                toolchain: "C:/craw/craw.exe".into(),
                server: String::new(),
            },
        );
        let ai = AssistantConfig::for_provider(&PROVIDERS[0]);
        set_start_page(Some("Environment".into()));
        let (r, seen) = run_dialog(
            &settings,
            &ai,
            vec![
                "Ctrl+Tab",
                "Ctrl+Tab",
                "Shift+Ctrl+Tab",
                "Ctrl+PgDn",
                "Ctrl+PgUp",
                "Enter",
            ],
        );
        set_start_page(None);
        let r = r.expect("Enter is OK");
        let pages: Vec<&str> = seen.iter().map(String::as_str).take(6).collect();
        assert_eq!(
            pages,
            [
                "Environment",
                "Editor",
                "Keyboard",
                "Editor",
                "Keyboard",
                "Editor"
            ]
        );
        assert_eq!(r.editor, settings.editor);
        assert_eq!(r.designer, settings.designer);
        assert_eq!(
            (r.external_editor.as_str(), r.inlay_hints),
            ("notepad", true)
        );
        assert_eq!(r.assistant, ai);
        for (id, paths) in &r.languages {
            assert_eq!(*paths, settings.tool_paths(id), "{id}");
        }
        // Esc is Cancel.
        let (r, _) = run_dialog(&settings, &ai, vec!["Esc"]);
        assert!(r.is_none());
    }
}
