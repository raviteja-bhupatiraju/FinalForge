//! IDE features: the extension points that let a feature (the debugger,
//! the test explorer, source control, the terminal, navigation panes, the
//! start page, the assistant...) plug into the IDE without editing
//! `ide.rs`.
//!
//! # Adding a feature
//!
//! 1. Write the feature in its own module, `designer/ide/features/<name>.rs`
//!    (its pure logic can live elsewhere, e.g. `crates/final-forge/src/debug/`).  A child
//!    module of `features` sees the IDE's private fields and methods.
//! 2. Add two lines here: `mod <name>;` under "feature modules" and
//!    `Box::new(<name>::<Feature>::default()),` in [`builtin_features`].
//!    Nothing else is shared; those lines merge trivially.
//! 3. Implement [`IdeFeature`]; every method has a default, so implement
//!    only what the feature needs:
//!    * [`commands`](IdeFeature::commands): [`CommandSpec`]s.  Each has a
//!      stable `id` (`"Debug.StepOver"`; it is also the key-mapping settings
//!      key), a caption, a menu path (`"&Debug"`, or an existing menu such as
//!      `"&View"`, or a submenu `"&View/Tool &Windows"`; empty: command
//!      palette only), a group (items sort by group; a separator goes
//!      between groups; built-in items are group 0, Help's About is 1000),
//!      a default key (`"F9"`) and extra keys, a check mark, a tool bar
//!      button and a code-editor context menu caption.  The IDE runs one
//!      through [`IdeFeature::execute`] with its id.  New top-level menus
//!      take their place in [`MENU_ORDER`] (Debug and Test after Run, Git
//!      after Project, Terminal after Tools, Help last).  Run a command from
//!      code with `ide.execute(app, IdeCommand::Ext(ExtCommand("Debug.StepOver")))`.
//!    * [`pages`](IdeFeature::pages): tabs in the bottom pane
//!      ([`PagePlace::Bottom`], beside Messages and Output) or tool windows
//!      docked left (beside Structure) or right (beside Projects).  The IDE
//!      makes the empty [`TabSheet`]; fill it in [`setup`](IdeFeature::setup)
//!      (`ide.page(id)`), show it with [`Ide::show_page`], badge it with
//!      [`Ide::set_page_badge`].
//!    * [`status_items`](IdeFeature::status_items): status bar panels, set
//!      with [`Ide::set_status_item`].
//!    * [`options_pages`](IdeFeature::options_pages): Tools > Options pages
//!      ([`OptionsPage`]); their values persist in the settings file as
//!      `feature.<key>=<value>` ([`Ide::feature_setting`]).
//!    * [`page_mode`](IdeFeature::page_mode): when a page shows by itself
//!      (`layout.rs`): always, on first use (the default for bottom pages),
//!      or with the debug layout.  Users close tabs (hiding the pane) and
//!      reopen them from View > Tool Windows; [`Ide::show_page`] reopens
//!      a hidden page, [`Ide::hide_page`] hides one.  A debugger switches
//!      layouts with [`Ide::set_layout_mode`].
//!    * [`claim_command`](IdeFeature::claim_command): run a built-in
//!      command your way (the palette takes Command Palette, the debugger
//!      Program Reset while debugging, run configurations F9).
//!    * [`close_page`](IdeFeature::close_page): close an editor page the
//!      feature made (diff tabs) from its close box, Ctrl+F4 or Close All.
//!    * Other entry points: [`Ide::show_options`] (Tools > Options at a
//!      page), [`Ide::set_tree_decorations`] (Projects tree colors),
//!      [`IdeEvent::VirtualLineClicked`]'s `part` (which code lens part).
//!    * [`idle`](IdeFeature::idle): every idle tick (throttle it yourself).
//!    * [`on_event`](IdeFeature::on_event): [`IdeEvent`]s (project opened
//!      and closed, file opened/saved/closed, active file, build started
//!      and finished, gutter and code lens clicks, settings changed,
//!      shutdown).
//! 4. Event handlers of the controls a feature makes reach the feature
//!    with [`with_feature`]: `features::with_feature::<MyFeature, _>(app,
//!    ide_id, |f, ide, app| ...)`.  Other code reads a feature with
//!    [`Ide::feature`].
//!
//! # Editor decorations
//!
//! [`Ide::set_decorations`] puts a named layer of [`Decorations`] (gutter
//! marks, line backgrounds, ghost text, virtual lines (code lens),
//! overview ruler marks) on a file, open or not: a file opened later gets
//! them, a closed one keeps them (moved with its edits while it was open).
//! Use one layer per feature (`"debug"`, `"git"`, `"tests"`); other layers
//! are never touched.  Glyph-margin clicks, drags of draggable marks and
//! code lens clicks come back as [`IdeEvent::GutterClicked`],
//! [`IdeEvent::GutterDragged`] and [`IdeEvent::VirtualLineClicked`].
//!
//! # What not to touch
//!
//! `ide.rs`'s `IdeCommand` enum, menu table, `execute` match and bottom
//! pages are not for features: add commands and pages here.  Keymap
//! defaults of built-in commands are in `ide.rs`'s menu table; a feature's
//! defaults are in its `CommandSpec`s.

use std::any::Any;
use std::cell::RefCell;
use std::path::{Path, PathBuf};

use super::*;
use ccl::actnlist::Action;
use ccl::extra::CodeEdit;
pub use ccl::extra::codeedit::GhostClickArgs;
pub use ccl::extra::codeedit::{
    Decorations, GhostText, GutterArea, GutterClickArgs, GutterDragArgs, GutterGlyph, GutterMark,
    LineBackground, MarkColor, MarkRole, MarkSegment, MarkStyle, OverviewLane, OverviewMark,
    RangeMark, VirtualLine, VirtualLineClickArgs,
};

// ---- feature modules (one line each) -------------------------------------------
pub mod access;
pub mod appearance;
pub mod assistant;
pub mod bgtasks;
pub mod bookmarks;
pub mod borrowviz;
pub mod clipboardhistory;
pub mod cmdbar;
pub mod debug;
pub mod editor;
pub mod editplus;
pub mod files;
pub mod gototest;
mod help;
pub mod history;
pub mod hotexit;
pub mod inspect;
pub mod kbmacros;
pub mod largefile;
pub mod linestage;
pub mod lint;
pub mod manifest_lint;
pub mod maxeditor;
mod nav;
mod navtools;
pub mod nimcc;
pub mod notifications;
mod onboarding;
pub mod packages;
mod palette;
mod problems;
pub mod profiler;
pub mod quickfix;
pub mod roots_cmds;
pub mod runcfg;
pub mod scm;
pub mod scratch;
pub mod searchview;
pub mod settingsio;
pub mod setup;
pub mod stepfilter;
pub mod sysdeps;
pub mod tasks;
pub mod terminal;
pub mod test_explorer;
pub mod theme;
pub mod todo;
pub mod toolchain;
pub mod tour;
pub mod trust;
mod welcome;
pub mod wsl;

/// The features of the IDE, in the order their menu items, pages and
/// tool bar buttons appear.  One line per feature.
pub fn builtin_features() -> Vec<Box<dyn IdeFeature>> {
    vec![
        Box::new(nimcc::NimCompilerFeature::default()),
        Box::new(assistant::AssistantFeature::default()),
        Box::new(debug::DebugFeature::default()),
        Box::new(welcome::WelcomeFeature::default()),
        Box::new(help::HelpFeature::default()),
        Box::new(onboarding::OnboardingFeature::default()),
        Box::new(palette::PaletteFeature::default()),
        Box::new(nav::NavFeature::default()),
        Box::new(navtools::NavToolsFeature::default()),
        Box::new(bookmarks::BookmarksFeature::default()),
        Box::new(problems::ProblemsFeature::default()),
        Box::new(searchview::SearchViewFeature::default()),
        Box::new(todo::TodoFeature::default()),
        Box::new(tasks::TasksFeature::default()),
        Box::new(test_explorer::TestsFeature::default()),
        Box::new(scm::ScmFeature::default()),
        Box::new(terminal::TerminalFeature::default()),
        Box::new(editor::EditorFeature::default()),
        Box::new(borrowviz::BorrowVizFeature),
        Box::new(editplus::EditPlusFeature),
        Box::new(files::FilesFeature::default()),
        Box::new(history::HistoryFeature::default()),
        Box::new(hotexit::HotExitFeature::default()),
        Box::new(scratch::ScratchFeature),
        Box::new(clipboardhistory::ClipboardHistoryFeature::default()),
        Box::new(trust::TrustFeature::new()),
        Box::new(roots_cmds::RootsFeature),
        Box::new(maxeditor::MaxEditorFeature),
        Box::new(crate::perf::feature::PerfFeature),
        // Before run configurations: F9 in a language tour runs the lesson.
        Box::new(tour::TourFeature::default()),
        // Before run configurations: F9 in a remote workspace builds and runs on the target.
        Box::new(runcfg::RunConfigFeature::default()),
        Box::new(lint::LintFeature::default()),
        Box::new(access::AccessFeature::default()),
        Box::new(wsl::WslFeature::default()),
        Box::new(profiler::ProfilerFeature::default()),
        Box::new(theme::ThemeFeature::default()),
        Box::new(appearance::AppearanceFeature::default()),
        Box::new(packages::PackagesFeature::default()),
        Box::new(setup::SetupFeature::default()),
        Box::new(toolchain::ToolchainFeature::default()),
        Box::new(sysdeps::SysdepsFeature),
        Box::new(notifications::NotificationsFeature::default()),
        Box::new(bgtasks::BackgroundTasksFeature::default()),
        Box::new(gototest::GoToTestFeature),
        Box::new(largefile::LargeFileFeature),
        Box::new(settingsio::SettingsIoFeature),
        Box::new(stepfilter::StepFilterFeature),
        Box::new(kbmacros::KeyboardMacrosFeature::default()),
        Box::new(linestage::LineStageFeature),
        Box::new(inspect::InspectFeature::default()),
        Box::new(manifest_lint::ManifestLintFeature::default()),
        Box::new(quickfix::QuickFixFeature::default()),
    ]
}

/// The order of the top-level menus.  A menu not listed goes before
/// Tools.
pub const MENU_ORDER: &[&str] = &[
    "File",
    "Edit",
    "View",
    "Search",
    "Refactor",
    "Run",
    "Debug",
    "Test",
    "Project",
    "Git",
    "Model",
    "Component",
    "Tools",
    "Terminal",
    "Window",
    "Help",
];

/// The group of built-in menu items (feature items default to
/// [`FEATURE_GROUP`], below them).
pub const BUILTIN_GROUP: i32 = 0;
pub const FEATURE_GROUP: i32 = 100;
/// Help > About's group: feature items in Help go above it.
pub const ABOUT_GROUP: i32 = 1000;

/// A feature's command, by its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ExtCommand(pub &'static str);

/// A tool bar button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolSpec {
    /// A glyph of `ccl::glyphs::command_glyph` (`"run"`); unknown: blank.
    pub glyph: &'static str,
    pub hint: &'static str,
}

/// A command a feature adds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandSpec {
    /// Stable and unique: the command's id and its key mapping's settings
    /// key (`Debug.StepOver`).
    pub id: &'static str,
    /// The menu caption (`&Step Over`).  For a palette-only command, the
    /// palette name (`Git: Fetch`).
    pub caption: &'static str,
    /// The menu path (`&Debug`, `&View/Tool &Windows`); empty: the command
    /// palette and key only.
    pub menu: &'static str,
    pub group: i32,
    /// The default key (`F10`, `Shift+Ctrl+B`); empty: none.
    pub key: &'static str,
    /// More keys that run it (not remappable).
    pub extra_keys: &'static [&'static str],
    /// A check mark (set it with [`Ide::set_command_checked`]).
    pub check: bool,
    /// The caption in the code editor's context menu.
    pub context: Option<&'static str>,
    pub tool: Option<ToolSpec>,
}

impl CommandSpec {
    pub const fn new(id: &'static str, caption: &'static str) -> Self {
        CommandSpec {
            id,
            caption,
            menu: "",
            group: FEATURE_GROUP,
            key: "",
            extra_keys: &[],
            check: false,
            context: None,
            tool: None,
        }
    }
    pub const fn menu(mut self, menu: &'static str) -> Self {
        self.menu = menu;
        self
    }
    pub const fn group(mut self, group: i32) -> Self {
        self.group = group;
        self
    }
    pub const fn key(mut self, key: &'static str) -> Self {
        self.key = key;
        self
    }
    pub const fn extra_keys(mut self, keys: &'static [&'static str]) -> Self {
        self.extra_keys = keys;
        self
    }
    pub const fn check(mut self) -> Self {
        self.check = true;
        self
    }
    pub const fn context(mut self, caption: &'static str) -> Self {
        self.context = Some(caption);
        self
    }
    pub const fn tool(mut self, glyph: &'static str, hint: &'static str) -> Self {
        self.tool = Some(ToolSpec { glyph, hint });
        self
    }
    pub fn command(&self) -> IdeCommand {
        IdeCommand::Ext(ExtCommand(self.id))
    }
}

/// Where a page goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PagePlace {
    /// The bottom pane, after Messages, Problems, Output and Search Results.
    Bottom,
    /// Docked left, a tab beside Structure.
    Left,
    /// Docked right, a tab beside Projects.
    Right,
    /// The lower dock of the left column, under the Structure dock (the Object Inspector's by
    /// default).  Features do not place pages here; the user docks panes into it.
    LeftLow,
    /// The lower dock of the right column, under the Projects dock (the Tool Palette's by default).
    RightLow,
}

/// When a page (a tool window) is shown by itself (see `layout.rs`): the
/// user's choices override it, per layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PaneMode {
    /// Shown while editing (and its dock's pages while debugging).
    Always,
    /// Hidden until used: [`Ide::show_page`] shows it (Search Results,
    /// References, Test Explorer, Terminal).  The default of bottom pages.
    #[default]
    OnDemand,
    /// Part of the debug layout: shown when a debug session starts, hidden
    /// when it ends.
    Debug,
}

/// How the Projects tree shows a file or folder (source control status).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TreeDecoration {
    /// The text color.
    pub color: Option<Color>,
    pub bold: bool,
}

/// A page a feature adds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageSpec {
    /// Unique (`"tests"`).
    pub id: &'static str,
    pub caption: &'static str,
    pub place: PagePlace,
}

/// A status bar panel a feature adds (right of the message).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatusSpec {
    pub id: &'static str,
    /// The panel's least width: it grows to fit its text.
    pub width: i32,
}

/// Something that happened in the IDE.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum IdeEvent<'a> {
    /// A project (or folder) is shown in the Projects tree.
    ProjectOpened(&'a Path),
    /// Another root of the open workspace became the active one (its folder).  Nothing closed: what runs
    /// in the other roots goes on, and what belongs to the window stays.
    ActiveRootChanged(&'a Path),
    ProjectClosed(&'a Path),
    /// A file opened in an editor tab (its decorations are on already).
    FileOpened {
        path: &'a Path,
        editor: Handle<CodeEdit>,
    },
    FileSaved(&'a Path),
    /// The text of a file's first tab changed (every edit: keep the work light).
    FileEdited(&'a Path),
    /// A file's tab is closing (its decorations were kept).
    FileClosed(&'a Path),
    /// The active editor tab's file (`None`: the designer or a diagram).
    ActiveFileChanged(Option<&'a Path>),
    /// A build started in the project folder.
    BuildStarted(&'a Path),
    BuildFinished {
        success: bool,
    },
    /// A click in an editor's gutter: the glyph margin (breakpoints), the
    /// line numbers or the fold column.
    GutterClicked {
        path: &'a Path,
        line: usize,
        button: MouseButton,
        area: GutterArea,
        marks: &'a [(String, u64)],
    },
    /// A code lens whose language says it is an action of its own ([`Language::lens_is_action`](crate::lang::Language::lens_is_action)).
    LensClicked {
        path: &'a Path,
        line: usize,
        title: &'a str,
    },
    /// A draggable gutter mark of layer `layer` (the execution pointer)
    /// was dragged from line `from` to line `to` (0-based).
    GutterDragged {
        path: &'a Path,
        layer: &'a str,
        tag: u64,
        from: usize,
        to: usize,
    },
    /// A click on a virtual line (code lens): its tag is the part's when
    /// a part was clicked (`part`: its index in [`VirtualLine::parts`], as
    /// [`VirtualLine::from_parts`] made them).
    VirtualLineClicked {
        path: &'a Path,
        line: usize,
        layer: &'a str,
        tag: u64,
        part: Option<usize>,
    },
    /// A click on the ghost text at the end of `line` (a package version hint).
    GhostClicked {
        path: &'a Path,
        line: usize,
    },
    /// What is trusted changed (a folder was trusted or untrusted, trust was switched on or off,
    /// the open folder went from restricted to trusted or back): features start what they held
    /// back in Restricted Mode, or stop it.
    TrustChanged,
    /// Tools > Options was applied (feature settings may have changed).
    SettingsChanged,
    /// The settings file was attached (`Ide::use_settings_file`): what a
    /// feature read from beside it while setting up (the IDE opens before
    /// the program attaches the file) is read again.
    SettingsFileAttached,
    /// The IDE is closing.
    Shutdown,
}

/// The settings features keep (`feature.<key>=<value>` lines).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FeatureSettings(pub Vec<(String, String)>);

impl FeatureSettings {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
    pub fn get_bool(&self, key: &str, default: bool) -> bool {
        self.get(key).map_or(default, |v| v == "true")
    }
    /// Sets `key` (an empty value removes it).
    pub fn set(&mut self, key: &str, value: impl Into<String>) {
        // A line break in a key would inject settings lines (TRUST-12).
        if key.contains(['\r', '\n']) {
            return;
        }
        let value = value.into();
        self.0.retain(|(k, _)| k != key);
        if !value.is_empty() {
            self.0.push((key.to_string(), value));
        }
    }
}

pub use super::options_layout::{
    InstallHook, InstallUi, OptionsPageBuilder, PageLayout, Status, Width,
};

/// A page of Tools > Options.
pub trait OptionsPage {
    fn caption(&self) -> &str;
    /// Makes the page's rows with `page` (they lay themselves out).
    fn build(&mut self, app: &mut App, page: &mut OptionsPageBuilder, values: &FeatureSettings);
    /// OK: the controls' values into `values`.
    fn apply(&mut self, app: &App, values: &mut FeatureSettings);
}

/// A feature of the IDE.  See the module documentation.
pub trait IdeFeature: Any {
    /// Unique and stable (`"debug"`).
    fn id(&self) -> &'static str;
    fn commands(&self) -> Vec<CommandSpec> {
        Vec::new()
    }
    fn pages(&self) -> Vec<PageSpec> {
        Vec::new()
    }
    fn status_items(&self) -> Vec<StatusSpec> {
        Vec::new()
    }
    /// Tools > Options pages (made each time the dialog opens).
    fn options_pages(&self) -> Vec<Box<dyn OptionsPage>> {
        Vec::new()
    }
    /// When page `id` (one of [`pages`](IdeFeature::pages)) shows by
    /// itself; bottom pages default to [`PaneMode::OnDemand`], docked ones
    /// to [`PaneMode::Always`].
    fn page_mode(&self, page: &PageSpec) -> PaneMode {
        if page.place == PagePlace::Bottom {
            PaneMode::OnDemand
        } else {
            PaneMode::Always
        }
    }
    /// The window is built (every control of the IDE exists, the editor
    /// pages included): fill the pages.
    fn setup(&mut self, _ide: &mut Ide, _app: &mut App) {}
    /// One of the feature's commands (by id).
    fn execute(&mut self, _ide: &mut Ide, _app: &mut App, _cmd: &str) {}
    /// A click on one of the feature's [`status_items`](IdeFeature::status_items)
    /// (by id).
    fn status_clicked(&mut self, _ide: &mut Ide, _app: &mut App, _id: &str) {}
    /// A built-in command is about to run (`IdeCommand::CommandPalette`,
    /// `IdeCommand::ProgramReset`...): return true to run it your way
    /// instead (the menu item, its key, the tool bar and the palette all
    /// come here).  Features are asked in order; the first to claim it wins.
    fn claim_command(&mut self, _ide: &mut Ide, _app: &mut App, _cmd: IdeCommand) -> bool {
        false
    }
    /// The file `path` is about to close: whether it may.  Ask about what would be lost with it
    /// besides its text (an open transaction).
    fn may_close_file(&mut self, _ide: &mut Ide, _app: &mut App, _path: &Path) -> bool {
        true
    }
    /// Whether `path` is a form document of this feature's language (a file the designer shows as a form without being an `.rfm`).
    fn form_file(&self, _path: &Path) -> bool {
        false
    }
    /// Loads the form document `path` into the designer; `None`: not this feature's file.
    fn form_load(&mut self, _ide: &mut Ide, _app: &mut App, _path: &str) -> Option<bool> {
        None
    }
    /// Whether the designer shows one of this feature's form documents.
    fn form_active(&self, _ide: &Ide) -> bool {
        false
    }
    /// Whether one of this feature's form documents is open (shown or not).
    fn form_is_open(&self, _ide: &Ide) -> bool {
        false
    }
    /// The designer is about to show something else: let go of the form document.
    fn form_leave(&mut self, _ide: &mut Ide, _app: &mut App) {}
    /// Saves the shown form document to `path`; `None`: not shown.
    fn form_save(&mut self, _ide: &mut Ide, _app: &mut App, _path: &str) -> Option<bool> {
        None
    }
    /// The designer changed (`force`: even if it looks unchanged): bring the form document's text in line.
    fn form_sync(&mut self, _ide: &mut Ide, _app: &mut App, _force: bool) {}
    /// The text of the shown form document, when it is one.
    fn form_text(&self) -> Option<String> {
        None
    }
    /// The edited text of the shown form document is to be applied to the designer; whether it was one.
    fn form_apply_text(&mut self, _ide: &mut Ide, _app: &mut App) -> bool {
        false
    }
    /// None leaves the text to another designer. A handled edit reports whether it was applied.
    fn try_apply_form_text(&mut self, ide: &mut Ide, app: &mut App) -> Option<bool> {
        self.form_apply_text(ide, app).then_some(true)
    }
    /// Idle time: finish what form documents are waiting for (a server's answer, say).
    fn form_idle(&mut self, _ide: &mut Ide, _app: &mut App) {}
    /// A handler stub was written: check the form document's handlers again.
    fn form_handlers_changed(&mut self, _ide: &mut Ide, _app: &mut App) {}
    /// The command that runs or checks a tour lesson of `language` in its own way: `None` when the language is not this feature's, else
    /// its `(program, arguments)` (inner `None`: the program is missing).
    fn tour_command(
        &self,
        _ide: &Ide,
        _language: &str,
        _root: &Path,
        _file: &str,
    ) -> Option<Option<(PathBuf, Vec<String>)>> {
        None
    }
    /// The build of the project in `dir` made `exe` (what the project's manifest or program is): run it your own way (a Python
    /// project through uv, say) and return true, or leave it to the IDE.
    fn start_program(&mut self, _ide: &mut Ide, _app: &mut App, _dir: &Path, _exe: &Path) -> bool {
        false
    }
    /// An editor page the IDE does not own is to close (its close box,
    /// File > Close Tab / Ctrl+F4, Close All): return true when it was the
    /// feature's and is closed (a diff tab, the start page).
    fn close_page(&mut self, _ide: &mut Ide, _app: &mut App, _page: ComponentId) -> bool {
        false
    }
    fn idle(&mut self, _ide: &mut Ide, _app: &mut App) {}
    fn on_event(&mut self, _ide: &mut Ide, _app: &mut App, _ev: &IdeEvent) {}
    /// The project is about to change to `next` (`None`: it closes): ask about
    /// unsaved work the feature holds (a data viewer's edits, a query not saved)
    /// and return `false` to cancel the switch.  Called by the entry points that
    /// can still stop it (File > Open Project, Open Folder, Recent, New, Close).
    fn project_closing(&mut self, _ide: &mut Ide, _app: &mut App, _next: Option<&Path>) -> bool {
        true
    }
    /// The project changed (the single path is `Ide::set_project_root`): close or
    /// reset every window, page and piece of state that belonged to the old
    /// project.  Also called when the same folder is opened again
    /// ([`ProjectChange::Reloaded`]: drop what read the files, keep the rest).
    fn project_closed(&mut self, _ide: &mut Ide, _app: &mut App, _change: ProjectChange) {}
}

/// How the project changed (see [`IdeFeature::project_closed`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectChange {
    /// Another project (or folder) replaced the open one.
    Switched,
    /// The same folder was opened again.
    Reloaded,
}

/// A page made for a feature.
#[derive(Clone, Debug)]
struct PageEntry {
    spec: PageSpec,
    sheet: Handle<TabSheet>,
    mode: PaneMode,
}

/// Decorations of a file not open in an editor.
#[derive(Clone, Debug)]
struct StoredLayer {
    path: PathBuf,
    layer: String,
    decorations: Decorations,
}

/// The features and what they added.
#[derive(Default)]
pub struct FeatureHost {
    /// `None` while a feature runs.
    slots: Vec<Option<Box<dyn IdeFeature>>>,
    ids: Vec<&'static str>,
    /// Every command: its feature.
    commands: Vec<(usize, CommandSpec)>,
    pages: Vec<PageEntry>,
    status: Vec<(&'static str, usize)>,
    /// Commands waiting for their (busy) feature.
    pending: Vec<&'static str>,
    stored: Vec<StoredLayer>,
    /// Actions carrying the keys menus cannot (palette-only commands,
    /// extra keys).
    key_actions: Vec<(IdeCommand, ComponentId)>,
    code_popup: Option<ComponentId>,
    /// The context menu's items that show a command's key: `(item,
    /// caption, command)`.
    code_popup_keys: Vec<(ComponentId, String, IdeCommand)>,
    /// The language-aware context menus: `(sql, popup)` (SQL scripts; plain text without a server).
    alt_popups: Vec<(bool, ComponentId)>,
    alt_popup_keys: Vec<(ComponentId, String, IdeCommand)>,
    pub(super) left_dock: Option<Handle<PageControl>>,
    pub(super) right_dock: Option<Handle<PageControl>>,
    /// The lower docks of the two columns (the Object Inspector's and the Tool Palette's).
    pub(super) left_low: Option<Handle<PageControl>>,
    pub(super) right_low: Option<Handle<PageControl>>,
    /// The Projects tree's decorations, by layer: `(path key, decoration)`.
    tree_layers: Vec<(String, Vec<(String, TreeDecoration)>)>,
    /// Modeless windows bound to the open project (`Ide::bind_window_to_project`): destroyed
    /// when the project changes.
    pub(super) project_windows: Vec<ComponentId>,
}

impl FeatureHost {
    /// The pages placed at `place`.
    pub(super) fn has_pages(&self, place: PagePlace) -> bool {
        self.slots
            .iter()
            .flatten()
            .any(|f| f.pages().iter().any(|p| p.place == place))
    }
}

/// Makes a set of features for a new IDE.
pub type FeatureProvider = fn() -> Vec<Box<dyn IdeFeature>>;

static PROVIDERS: std::sync::Mutex<Vec<FeatureProvider>> = std::sync::Mutex::new(Vec::new());

/// Adds features that live outside this crate (a language's own, say) to every IDE made afterwards (idempotent; the
/// program registers them once at start).
pub fn register_feature_provider(f: FeatureProvider) {
    let mut p = PROVIDERS.lock().unwrap_or_else(|e| e.into_inner());
    if !p.iter().any(|g| std::ptr::fn_addr_eq(*g, f)) {
        p.push(f);
    }
}

thread_local! {
    static EXTRA: RefCell<Option<FeatureProvider>> = const { RefCell::new(None) };
}

/// Adds features to the IDEs made afterwards on this thread (tests and
/// experiments; the product's features are [`builtin_features`]).
pub fn set_extra_features(f: Option<FeatureProvider>) {
    EXTRA.with(|e| *e.borrow_mut() = f);
}

thread_local! {
    /// A tour step runs a command that would show a dialog on failure: the failure is a message in the step instead.
    static QUIET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static FAILED: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Runs `f` with the failures of commands that honor [`is_quiet`] kept instead of shown in a dialog; the failure, if any.
pub fn quietly(f: impl FnOnce()) -> Option<String> {
    FAILED.with(|x| *x.borrow_mut() = None);
    // FEATB-30: reset even when `f` unwinds.
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            QUIET.with(|q| q.set(false));
        }
    }
    QUIET.with(|q| q.set(true));
    let reset = Reset;
    f();
    drop(reset);
    FAILED.with(|x| x.borrow_mut().take())
}

/// Whether a command runs under [`quietly`].
pub fn is_quiet() -> bool {
    QUIET.with(std::cell::Cell::get)
}

/// Records `text` as the failure [`quietly`] returns.
pub fn note_failure(text: String) {
    FAILED.with(|x| *x.borrow_mut() = Some(text));
}

/// A call into a feature that lives in another crate: the IDE core names it, the crate that has the feature registers it
/// ([`register_feature_call`]).  `args` are the call's text arguments; the result says whether it did its work.
pub type FeatureCall = fn(&mut Ide, &mut App, &[&str]) -> bool;

static CALLS: std::sync::Mutex<Vec<(&'static str, FeatureCall)>> =
    std::sync::Mutex::new(Vec::new());

/// Registers the call `name` (idempotent).
pub fn register_feature_call(name: &'static str, f: FeatureCall) {
    let mut c = CALLS.lock().unwrap_or_else(|e| e.into_inner());
    if !c.iter().any(|(n, _)| *n == name) {
        c.push((name, f));
    }
}

impl Ide {
    /// Runs the registered call `name`; `false` when there is none (the feature's crate is not registered) or it failed.
    pub fn call_feature(&mut self, app: &mut App, name: &str, args: &[&str]) -> bool {
        let f = CALLS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, f)| *f);
        f.is_some_and(|f| f(self, app, args))
    }
}

/// Runs `f` on feature `F` of the IDE `ide` (from a control's event
/// handler).  `None` when the IDE is busy or has no such feature.
pub fn with_feature<F: IdeFeature, R>(
    app: &mut App,
    ide: ComponentId,
    f: impl FnOnce(&mut F, &mut Ide, &mut App) -> R,
) -> Option<R> {
    app.with_taken_as::<Ide, _>(ide, |app, ide| ide.with_feature::<F, R>(app, f))
        .flatten()
}

// ---- menus ---------------------------------------------------------------------------

/// One command for the menu planner.
#[derive(Clone, Debug)]
pub struct MenuEntry {
    /// The menu path, top first (`["&Debug"]`, `["&View", "Tool &Windows"]`).
    pub path: Vec<String>,
    pub caption: String,
    pub key: ShortCut,
    pub cmd: IdeCommand,
    pub group: i32,
    pub check: bool,
    /// A built-in separator.
    pub separator: bool,
}

/// A planned menu item.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuNode {
    Separator,
    Command {
        caption: String,
        key: ShortCut,
        cmd: IdeCommand,
        check: bool,
    },
    Sub {
        caption: String,
        items: Vec<MenuNode>,
    },
}

pub fn bare(s: &str) -> String {
    s.replace('&', "").trim().to_ascii_lowercase()
}

/// Where top-level menu `name` goes in [`MENU_ORDER`].
pub fn menu_rank(name: &str) -> usize {
    let b = bare(name);
    // Listed menus at even ranks, the others just before Tools.
    match MENU_ORDER.iter().position(|m| bare(m) == b) {
        Some(i) => i * 2,
        None => MENU_ORDER.iter().position(|m| *m == "Tools").unwrap_or(0) * 2 - 1,
    }
}

/// The menus `entries` make: top-level menus in [`MENU_ORDER`], items
/// sorted by group (stable), separators between groups and where built-in
/// separators are, submenus where their first item goes.
pub fn plan_menus(entries: &[MenuEntry]) -> Vec<(String, Vec<MenuNode>)> {
    let mut tops: Vec<(String, Vec<&MenuEntry>)> = Vec::new();
    for e in entries {
        let Some(top) = e.path.first() else { continue };
        match tops.iter_mut().find(|(t, _)| bare(t) == bare(top)) {
            Some((_, v)) => v.push(e),
            None => tops.push((top.clone(), vec![e])),
        }
    }
    // Stable: equal ranks keep their first-seen order.
    tops.sort_by_key(|(t, _)| menu_rank(t));
    tops.into_iter()
        .map(|(t, es)| (t, plan_level(es, 1)))
        .collect()
}

pub fn plan_level(mut entries: Vec<&MenuEntry>, depth: usize) -> Vec<MenuNode> {
    entries.sort_by_key(|e| e.group);
    let mut out: Vec<MenuNode> = Vec::new();
    let mut subs: Vec<(String, usize, Vec<&MenuEntry>)> = Vec::new();
    let mut last_group: Option<i32> = None;
    for e in entries {
        if e.separator {
            if out.last().is_some_and(|n| *n != MenuNode::Separator) {
                out.push(MenuNode::Separator);
            }
            continue;
        }
        if let Some(sub) = e.path.get(depth)
            && let Some(s) = subs.iter_mut().find(|(n, _, _)| bare(n) == bare(sub))
        {
            s.2.push(e);
            continue;
        }
        if last_group.is_some_and(|g| g != e.group)
            && out.last().is_some_and(|n| *n != MenuNode::Separator)
        {
            out.push(MenuNode::Separator);
        }
        last_group = Some(e.group);
        match e.path.get(depth) {
            Some(sub) => {
                subs.push((sub.clone(), out.len(), vec![e]));
                out.push(MenuNode::Sub {
                    caption: sub.clone(),
                    items: Vec::new(),
                });
            }
            None => out.push(MenuNode::Command {
                caption: e.caption.clone(),
                key: e.key,
                cmd: e.cmd,
                check: e.check,
            }),
        }
    }
    for (_, at, es) in subs {
        if let MenuNode::Sub { items, .. } = &mut out[at] {
            *items = plan_level(es, depth + 1);
        }
    }
    while out.last() == Some(&MenuNode::Separator) {
        out.pop();
    }
    out
}

/// The palette name of a menu command: `View: Tool Windows: Outline`.
pub fn command_name(path: &[String], caption: &str) -> String {
    let mut parts: Vec<String> = path.iter().map(|p| p.replace('&', "")).collect();
    parts.push(caption.replace('&', "").trim_end_matches("...").to_string());
    parts.join(": ")
}

impl Ide {
    // ---- installation (ide.rs calls these while building the window) --------------

    /// Makes the features (first thing while the window is built).
    pub fn install_features(&mut self) {
        let mut all = builtin_features();
        for provider in PROVIDERS.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            all.extend(provider());
        }
        if let Some(extra) = EXTRA.with(|e| *e.borrow()) {
            all.extend(extra());
        }
        for (i, f) in all.into_iter().enumerate() {
            for c in f.commands() {
                self.features.commands.push((i, c));
            }
            self.features.ids.push(f.id());
            self.features.slots.push(Some(f));
        }
    }

    /// The feature commands for the menu planner.
    pub fn feature_menu_entries(&self) -> Vec<MenuEntry> {
        self.features
            .commands
            .iter()
            .filter(|(_, c)| !c.menu.is_empty())
            .map(|(_, c)| MenuEntry {
                path: c.menu.split('/').map(str::to_string).collect(),
                caption: c.caption.to_string(),
                key: ShortCut::parse(c.key).unwrap_or_default(),
                cmd: c.command(),
                group: c.group,
                check: c.check,
                separator: false,
            })
            .collect()
    }

    /// Makes the planned menu items under `parent` (whose path is `path`).
    pub fn create_menu_nodes(
        &mut self,
        app: &mut App,
        parent: ComponentId,
        path: &[String],
        nodes: &[MenuNode],
    ) {
        let me = self.me();
        for node in nodes {
            match node {
                MenuNode::Separator => {
                    app.create_menu_item(Some(me), parent, "-");
                }
                MenuNode::Sub { caption, items } => {
                    let sub = app.create_menu_item(Some(me), parent, caption);
                    let mut p = path.to_vec();
                    p.push(caption.clone());
                    self.create_menu_nodes(app, sub.id(), &p, items);
                }
                MenuNode::Command {
                    caption,
                    key,
                    cmd,
                    check,
                } => {
                    let cmd = *cmd;
                    let item = app.create_menu_item(Some(me), parent, caption);
                    // The keys come from the key mappings (apply_shortcuts).
                    self.commands.push(keymap::CommandInfo {
                        cmd,
                        name: command_name(path, caption),
                        item: Some(item.id()),
                        default: *key,
                        caption: caption.clone(),
                    });
                    let mi = app.get_mut::<MenuItem>(item).unwrap();
                    if matches!(
                        cmd,
                        IdeCommand::ToggleGrid
                            | IdeCommand::ToggleSnap
                            | IdeCommand::ToggleGuides
                            | IdeCommand::ToggleAnchors
                            | IdeCommand::ToggleInlayHints
                            | IdeCommand::ToggleBorrowExplainer
                            | IdeCommand::ToggleOwnershipView
                            | IdeCommand::ToggleRibbon
                    ) {
                        mi.set_checked(true);
                        self.menu_toggles.push((cmd, item.id()));
                    }
                    if *check
                        || matches!(
                            cmd,
                            IdeCommand::ToggleMessages
                                | IdeCommand::LockControls
                                | IdeCommand::UseGtk
                                | IdeCommand::ToggleLiveData
                        )
                    {
                        self.menu_toggles.push((cmd, item.id()));
                    }
                    // Reopen is a submenu; its items are the recent projects.
                    if cmd == IdeCommand::Reopen {
                        self.reopen_menu = Some(item.id());
                        continue;
                    }
                    mi.on_click.set(move |app, _, _| {
                        app.with_taken_as::<Ide, _>(me, |app, ide| ide.execute(app, cmd));
                    });
                }
            }
        }
    }

    /// Registers the palette-only commands (after the menus).
    pub fn add_palette_only_commands(&mut self) {
        // (The File menu has no spare access key for it: New Items... opens the same dialog.)
        self.commands.push(keymap::CommandInfo {
            cmd: IdeCommand::NewProjectItems,
            name: "File: New Project...".into(),
            item: None,
            default: ShortCut::default(),
            caption: "New Project...".into(),
        });
        for (_, c) in self.features.commands.clone() {
            if c.menu.is_empty() {
                self.commands.push(keymap::CommandInfo {
                    cmd: c.command(),
                    name: c.caption.replace('&', ""),
                    item: None,
                    default: ShortCut::parse(c.key).unwrap_or_default(),
                    caption: c.caption.to_string(),
                });
            }
        }
    }

    /// The feature tool bar buttons: `(glyph, hint, command)`.
    pub fn feature_tool_buttons(&self) -> Vec<(&'static str, &'static str, IdeCommand)> {
        self.features
            .commands
            .iter()
            .filter_map(|(_, c)| c.tool.map(|t| (t.glyph, t.hint, c.command())))
            .collect()
    }

    /// Adds the feature status panels to the status bar.
    pub fn add_feature_status_items(&mut self, app: &mut App, status: Handle<StatusBar>) {
        let specs: Vec<(&'static str, StatusSpec)> = self
            .features
            .slots
            .iter()
            .flatten()
            .flat_map(|f| f.status_items().into_iter().map(|s| (f.id(), s)))
            .collect();
        for (owner, s) in specs {
            // The width is the least: the panel grows to its text.
            let i = app[status].add_auto_panel(s.width);
            self.features.status.push((s.id, i));
            // A stable id (`files.indent`), not the index; the features with a click action get the hand and the highlight.
            let id: &'static str = Box::leak(format!("{owner}.{}", s.id).into_boxed_str());
            let b = &mut app[status];
            b.set_panel_id(i, id);
            b.set_panel_priority(i, status_priority(owner, s.id));
            b.set_panel_clickable(
                i,
                [
                    "remote",
                    "mcp",
                    "files",
                    "packages",
                    "workspace",
                    "runtarget",
                    "notifications",
                    "bgtasks",
                    "largefile",
                ]
                .contains(&owner),
            );
        }
    }

    /// Makes the feature pages, then lets every feature set itself up.
    pub fn setup_features(&mut self, app: &mut App) {
        let me = self.me();
        let specs: Vec<(PageSpec, PaneMode)> = self
            .features
            .slots
            .iter()
            .flatten()
            .flat_map(|f| f.pages().into_iter().map(|p| (p, f.page_mode(&p))))
            .collect();
        for (spec, mode) in specs {
            let parent = match spec.place {
                PagePlace::Bottom => self.bottom_pages,
                PagePlace::Left => self.features.left_dock,
                PagePlace::Right => self.features.right_dock,
                PagePlace::LeftLow => self.features.left_low,
                PagePlace::RightLow => self.features.right_low,
            };
            let Some(parent) = parent else { continue };
            let sheet = app.create_control::<TabSheet>(Some(me), parent.id());
            app[sheet].set_caption(spec.caption);
            self.features.pages.push(PageEntry { spec, sheet, mode });
        }
        self.each_feature(app, |f, ide, app| {
            f.setup(ide, app);
            crate::startup::phase(&format!("    setup feature {}", f.id()));
        });
    }

    /// The actions that carry keys menu items cannot: `(command, action)`.
    pub fn feature_key_actions(&self) -> Vec<(IdeCommand, ComponentId)> {
        self.features.key_actions.clone()
    }

    /// Carries the keys menu items cannot: a palette-only command's key
    /// and every command's extra keys (called by `apply_shortcuts`).  An
    /// extra key a command has as its key in the profiles is that one's.
    pub fn apply_feature_keys(&mut self, app: &mut App) {
        let me = self.me();
        let mut wanted: Vec<(IdeCommand, ShortCut, Vec<ShortCut>)> = Vec::new();
        let primaries: Vec<ShortCut> = self
            .commands
            .iter()
            .map(|c| self.shortcut_of(c.cmd))
            .filter(|k| k.key.is_some())
            .collect();
        let free = |k: &ShortCut| {
            !primaries
                .iter()
                .any(|p| p == k || (p.is_chord() && p.first() == *k))
        };
        let ide_keys = super::keymap::ide_layer_keys(&self.effective_keys());
        for c in &self.commands {
            let extra: Vec<ShortCut> = match c.cmd {
                IdeCommand::Ext(ExtCommand(id)) => self
                    .features
                    .commands
                    .iter()
                    .find(|(_, s)| s.id == id)
                    .map(|(_, s)| {
                        s.extra_keys
                            .iter()
                            .filter_map(|k| ShortCut::parse(k))
                            .filter(free)
                            .collect()
                    })
                    .unwrap_or_default(),
                cmd => builtin_extra_keys(cmd)
                    .iter()
                    .filter_map(|k| ShortCut::parse(k))
                    .filter(free)
                    .collect(),
            };
            let primary = if c.item.is_none() {
                self.global_shortcut_in(c.cmd, &ide_keys)
            } else {
                ShortCut::none()
            };
            if primary.key.is_some() || !extra.is_empty() {
                wanted.push((c.cmd, primary, extra));
            }
        }
        // An action made for an earlier profile's keys that has none now must not keep them (they
        // would run the command from a key another command has since been given).
        for (cmd, id) in self.features.key_actions.clone() {
            if !wanted.iter().any(|(c, _, _)| *c == cmd)
                && let Some(a) = app.get_mut::<Action>(id)
            {
                a.set_shortcut(ShortCut::none());
                a.set_secondary_shortcuts(Vec::new());
            }
        }
        for (cmd, primary, extra) in wanted {
            let id = match self
                .features
                .key_actions
                .iter()
                .find(|(c, _)| *c == cmd)
                .map(|(_, a)| *a)
                .filter(|a| app.exists(*a))
            {
                Some(a) => a,
                None => {
                    let a = app.create::<Action>(Some(me));
                    app[a].on_execute.set(move |app, _, _| {
                        app.with_taken_as::<Ide, _>(me, |app, ide| ide.execute(app, cmd));
                    });
                    self.features.key_actions.push((cmd, a.id()));
                    a.id()
                }
            };
            if let Some(a) = app.get_mut::<Action>(id) {
                a.set_shortcut(primary);
                a.set_secondary_shortcuts(extra);
            }
        }
        self.refresh_tool_window_keys(app);
    }

    // ---- running features ------------------------------------------------------------

    /// Calls `f` on every feature (one taken out at a time).
    pub fn each_feature(
        &mut self,
        app: &mut App,
        mut f: impl FnMut(&mut dyn IdeFeature, &mut Ide, &mut App),
    ) {
        for i in 0..self.features.slots.len() {
            let Some(mut b) = self.features.slots[i].take() else {
                continue;
            };
            f(b.as_mut(), self, app);
            self.features.slots[i] = Some(b);
        }
        self.run_pending_commands(app);
    }

    /// Tells every feature what happened.
    pub fn feature_event(&mut self, app: &mut App, ev: &IdeEvent) {
        self.each_feature(app, |f, ide, app| f.on_event(ide, app, ev));
    }

    pub fn features_idle(&mut self, app: &mut App) {
        self.groups_idle(app);
        self.tg_idle(app);
        self.each_feature(app, |f, ide, app| f.idle(ide, app));
    }

    /// Offers built-in command `cmd` to the features
    /// ([`IdeFeature::claim_command`]); whether one ran it.
    pub fn features_claim(&mut self, app: &mut App, cmd: IdeCommand) -> bool {
        if matches!(cmd, IdeCommand::Ext(_)) {
            return false;
        }
        for i in 0..self.features.slots.len() {
            let Some(mut b) = self.features.slots[i].take() else {
                continue;
            };
            let claimed = b.claim_command(self, app, cmd);
            self.features.slots[i] = Some(b);
            if claimed {
                self.run_pending_commands(app);
                return true;
            }
        }
        false
    }

    /// Whether a feature takes `path` for a form document ([`IdeFeature::form_file`]).
    pub fn features_form_file(&self, path: &Path) -> bool {
        self.features
            .slots
            .iter()
            .flatten()
            .any(|b| b.form_file(path))
    }

    /// Whether a feature's form document is shown in the designer.
    pub fn features_form_active(&self) -> bool {
        self.features
            .slots
            .iter()
            .flatten()
            .any(|b| b.form_active(self))
    }

    /// Whether a feature's form document is open.
    pub fn features_form_open(&self) -> bool {
        self.features
            .slots
            .iter()
            .flatten()
            .any(|b| b.form_is_open(self))
    }

    /// Offers `path` to the features as a form document; `None` when none took it.
    pub fn features_form_load(&mut self, app: &mut App, path: &str) -> Option<bool> {
        for i in 0..self.features.slots.len() {
            let Some(mut b) = self.features.slots[i].take() else {
                continue;
            };
            let r = b.form_load(self, app, path);
            self.features.slots[i] = Some(b);
            if r.is_some() {
                return r;
            }
        }
        None
    }

    /// Saves the shown form document to `path`; `None` when none is shown.
    pub fn features_form_save(&mut self, app: &mut App, path: &str) -> Option<bool> {
        for i in 0..self.features.slots.len() {
            let Some(mut b) = self.features.slots[i].take() else {
                continue;
            };
            let r = b.form_save(self, app, path);
            self.features.slots[i] = Some(b);
            if r.is_some() {
                return r;
            }
        }
        None
    }

    /// Applies the edited text of the shown form document; whether one was shown.
    pub fn features_form_apply_text(&mut self, app: &mut App) -> Option<bool> {
        for i in 0..self.features.slots.len() {
            let Some(mut b) = self.features.slots[i].take() else {
                continue;
            };
            let r = b.try_apply_form_text(self, app);
            self.features.slots[i] = Some(b);
            if r.is_some() {
                return r;
            }
        }
        None
    }

    /// The text of the shown form document.
    pub fn features_form_text(&self) -> Option<String> {
        self.features
            .slots
            .iter()
            .flatten()
            .find_map(|b| b.form_text())
    }

    /// Runs `f` on every feature taken out of its slot (the hooks that return nothing).
    pub fn features_each(
        &mut self,
        app: &mut App,
        f: impl Fn(&mut dyn IdeFeature, &mut Ide, &mut App),
    ) {
        for i in 0..self.features.slots.len() {
            let Some(mut b) = self.features.slots[i].take() else {
                continue;
            };
            f(b.as_mut(), self, app);
            self.features.slots[i] = Some(b);
        }
    }

    pub fn features_form_leave(&mut self, app: &mut App) {
        self.features_each(app, |b, ide, app| b.form_leave(ide, app));
    }

    pub fn features_form_sync(&mut self, app: &mut App, force: bool) {
        self.features_each(app, |b, ide, app| b.form_sync(ide, app, force));
    }

    pub fn features_form_idle(&mut self, app: &mut App) {
        self.features_each(app, |b, ide, app| b.form_idle(ide, app));
    }

    pub fn features_form_handlers_changed(&mut self, app: &mut App) {
        self.features_each(app, |b, ide, app| b.form_handlers_changed(ide, app));
    }

    /// Asks the features for a tour lesson's own command ([`IdeFeature::tour_command`]).
    pub fn features_tour_command(
        &self,
        language: &str,
        root: &Path,
        file: &str,
    ) -> Option<Option<(PathBuf, Vec<String>)>> {
        self.features
            .slots
            .iter()
            .flatten()
            .find_map(|b| b.tour_command(self, language, root, file))
    }

    /// Offers a built program to the features ([`IdeFeature::start_program`]); whether one ran it.
    pub fn features_start_program(&mut self, app: &mut App, dir: &Path, exe: &Path) -> bool {
        for i in 0..self.features.slots.len() {
            let Some(mut b) = self.features.slots[i].take() else {
                continue;
            };
            let ran = b.start_program(self, app, dir, exe);
            self.features.slots[i] = Some(b);
            if ran {
                return true;
            }
        }
        false
    }

    /// Whether no feature objects to closing `paths` ([`IdeFeature::may_close_file`]).
    pub(super) fn features_let_close(&mut self, app: &mut App, paths: &[PathBuf]) -> bool {
        for i in 0..self.features.slots.len() {
            let Some(mut b) = self.features.slots[i].take() else {
                continue;
            };
            let may = paths.iter().all(|p| b.may_close_file(self, app, p));
            self.features.slots[i] = Some(b);
            if !may {
                return false;
            }
        }
        true
    }

    /// Asks the features to close editor page `page`
    /// ([`IdeFeature::close_page`]); whether one did.
    pub fn features_close_page(&mut self, app: &mut App, page: ComponentId) -> bool {
        for i in 0..self.features.slots.len() {
            let Some(mut b) = self.features.slots[i].take() else {
                continue;
            };
            let closed = b.close_page(self, app, page);
            self.features.slots[i] = Some(b);
            if closed {
                self.run_pending_commands(app);
                return true;
            }
        }
        false
    }

    /// The feature pages: spec, sheet and mode (for the layout).
    pub fn feature_pages(&self) -> Vec<(PageSpec, ComponentId, PaneMode)> {
        self.features
            .pages
            .iter()
            .map(|p| (p.spec, p.sheet.id(), p.mode))
            .collect()
    }

    /// Every feature command.
    pub fn feature_command_specs(&self) -> Vec<CommandSpec> {
        self.features.commands.iter().map(|(_, c)| *c).collect()
    }

    /// Runs feature command `id` (queued while its feature is busy).
    pub fn run_feature_command(&mut self, app: &mut App, id: &'static str) {
        let Some(owner) = self
            .features
            .commands
            .iter()
            .find(|(_, c)| c.id == id)
            .map(|(i, _)| *i)
        else {
            self.set_status(app, format!("No command {id}."));
            return;
        };
        // Restricted Mode: a command that runs what the project defines is refused.
        if let Some(what) = trust::restricted_command(id)
            && !self.require_workspace_trust(app, what)
        {
            return;
        }
        match self.features.slots[owner].take() {
            Some(mut f) => {
                // The stall watchdog (FINAL_FORGE_STALL_MS) names the command a long freeze was in.
                let _busy = crate::perf::busy(id);
                f.execute(self, app, id);
                self.features.slots[owner] = Some(f);
                self.run_pending_commands(app);
            }
            None => self.features.pending.push(id),
        }
    }

    /// A click on status bar panel `index`: its feature's
    /// [`IdeFeature::status_clicked`].  `false` when no feature has it.
    pub fn feature_status_clicked(&mut self, app: &mut App, index: usize) -> bool {
        let Some(id) = self
            .features
            .status
            .iter()
            .find(|(_, i)| *i == index)
            .map(|(n, _)| *n)
        else {
            return false;
        };
        let Some(owner) = self.features.slots.iter().position(|s| {
            s.as_ref()
                .is_some_and(|f| f.status_items().iter().any(|s| s.id == id))
        }) else {
            return false;
        };
        if let Some(mut f) = self.features.slots[owner].take() {
            f.status_clicked(self, app, id);
            self.features.slots[owner] = Some(f);
        }
        true
    }

    /// Runs command `id` once the feature command that is running ends (when its feature is back, for a
    /// command that looks that feature up).
    pub fn queue_feature_command(&mut self, id: &'static str) {
        self.features.pending.push(id);
    }

    pub fn run_pending_commands(&mut self, app: &mut App) {
        // A command that keeps queueing itself stops here.
        for _ in 0..16 {
            if self.features.pending.is_empty() {
                return;
            }
            let ready: Vec<&'static str> = std::mem::take(&mut self.features.pending);
            for id in ready {
                self.run_feature_command(app, id);
            }
        }
    }

    /// Runs `f` on feature `F` (`None`: not installed, or busy).
    pub fn with_feature<F: IdeFeature, R>(
        &mut self,
        app: &mut App,
        f: impl FnOnce(&mut F, &mut Ide, &mut App) -> R,
    ) -> Option<R> {
        let i = self.features.slots.iter().position(|s| {
            s.as_ref()
                .is_some_and(|b| (b.as_ref() as &dyn Any).is::<F>())
        })?;
        let mut b = self.features.slots[i].take()?;
        let r = f(
            (b.as_mut() as &mut dyn Any)
                .downcast_mut::<F>()
                .expect("checked above"),
            self,
            app,
        );
        self.features.slots[i] = Some(b);
        self.run_pending_commands(app);
        Some(r)
    }

    /// Feature `F` (`None`: not installed, or running).
    pub fn feature<F: IdeFeature>(&self) -> Option<&F> {
        self.features
            .slots
            .iter()
            .flatten()
            .find_map(|b| (b.as_ref() as &dyn Any).downcast_ref::<F>())
    }

    /// The ids of the installed features.
    pub fn feature_ids(&self) -> &[&'static str] {
        &self.features.ids
    }

    /// The IDE's component id (for event handlers: [`with_feature`]).
    pub fn component_id(&self) -> ComponentId {
        self.me()
    }

    // ---- commands ------------------------------------------------------------------------

    /// Checks or unchecks a command's menu item and tool button.
    pub fn set_command_checked(&mut self, app: &mut App, cmd: IdeCommand, on: bool) {
        self.set_toggle(app, cmd, on);
    }

    /// Whether a command's menu item is enabled (`None`: it has no menu item).
    pub fn command_enabled(&self, app: &App, cmd: IdeCommand) -> Option<bool> {
        let item = self
            .commands
            .iter()
            .find(|c| c.cmd == cmd)
            .and_then(|c| c.item)?;
        app.get::<MenuItem>(item).map(|m| m.enabled())
    }

    /// Enables or disables a command's menu item and tool button.
    pub fn set_command_enabled(&mut self, app: &mut App, cmd: IdeCommand, on: bool) {
        if let Some(item) = self
            .commands
            .iter()
            .find(|c| c.cmd == cmd)
            .and_then(|c| c.item)
            && let Some(m) = app.get_mut::<MenuItem>(item)
        {
            m.set_enabled(on);
        }
        for (c, id, _) in &self.tool_buttons {
            if *c == cmd
                && let Some(b) = app.control_mut(*id)
            {
                b.ctl_mut().set_enabled(on);
            }
        }
        if let Some((_, a)) = self.features.key_actions.iter().find(|(c, _)| *c == cmd)
            && let Some(a) = app.get_mut::<Action>(*a)
        {
            a.set_enabled(on);
        }
    }

    /// Whether `cmd`'s menu item is checked.
    pub fn command_checked(&self, app: &App, cmd: IdeCommand) -> bool {
        self.menu_toggles
            .iter()
            .find(|(c, _)| *c == cmd)
            .and_then(|(_, id)| app.get::<MenuItem>(*id))
            .is_some_and(|m| m.checked())
    }

    /// The menu item of `cmd` (`None`: palette only).
    pub fn command_menu_item(&self, cmd: IdeCommand) -> Option<ComponentId> {
        self.commands
            .iter()
            .find(|c| c.cmd == cmd)
            .and_then(|c| c.item)
    }

    // ---- pages --------------------------------------------------------------------------

    /// The sheet of feature page `id`.
    pub fn page(&self, id: &str) -> Option<Handle<TabSheet>> {
        self.features
            .pages
            .iter()
            .find(|p| p.spec.id == id)
            .map(|p| p.sheet)
    }

    /// Shows page `id` (a hidden tool window comes back) and brings it
    /// forward (showing the bottom pane for a bottom page).
    pub fn show_page(&mut self, app: &mut App, id: &str) {
        // The assistant works: its page stays in front (a dot on this one).
        if self.assistant_holds_ui(app) {
            if let Some(sheet) = self.page(id) {
                self.hold_page_news(app, sheet.id());
            }
            return;
        }
        if self.show_pane(app, id) {
            return;
        }
        let Some(p) = self
            .features
            .pages
            .iter()
            .find(|p| p.spec.id == id)
            .cloned()
        else {
            return;
        };
        let pc = match p.spec.place {
            PagePlace::Bottom => {
                self.show_bottom_page(app, Some(p.sheet.id()));
                return;
            }
            PagePlace::Left => self.features.left_dock,
            PagePlace::Right => self.features.right_dock,
            PagePlace::LeftLow => self.features.left_low,
            PagePlace::RightLow => self.features.right_low,
        };
        if let Some(pc) = pc {
            app.with_taken_as::<PageControl, _>(pc, |app, pc| {
                pc.select_page(app, Some(p.sheet.id()))
            });
        }
    }

    /// Shows a count on page `id`'s tab (`Tests (3)`); `None` clears it.
    pub fn set_page_badge(&mut self, app: &mut App, id: &str, badge: Option<usize>) {
        let Some(p) = self.features.pages.iter().find(|p| p.spec.id == id) else {
            return;
        };
        let caption = match badge {
            Some(n) => format!("{} ({n})", p.spec.caption),
            None => p.spec.caption.to_string(),
        };
        app[p.sheet].set_caption(caption);
    }

    /// Hides page `id` (as its tab's close box does).
    pub fn hide_page(&mut self, app: &mut App, id: &str) {
        self.hide_pane(app, id);
    }

    /// Whether page `id`'s tab is shown.
    pub fn page_visible(&self, app: &App, id: &str) -> bool {
        self.pane_visible(app, id)
    }

    /// Adds a bottom page at run time (a terminal per tab, a diff view).
    pub fn add_bottom_page(&mut self, app: &mut App, caption: &str) -> Option<Handle<TabSheet>> {
        // In the group of the bottom pane that has the focus.
        let pages = self.default_bottom_strip()?;
        let sheet = app.create_control::<TabSheet>(Some(self.me()), pages.id());
        app[sheet].set_caption(caption);
        self.add_runtime_pane(app, sheet.id(), caption);
        Some(sheet)
    }

    /// Tools > Options, open at the page captioned `page` (a feature's
    /// page, `Editor`, `Key Mappings`...; unknown: the first page).
    pub fn show_options(&mut self, app: &mut App, page: &str) {
        options::set_start_page(Some(page.to_string()));
        self.execute(app, IdeCommand::Options);
        options::set_start_page(None);
    }

    // ---- the Projects tree ---------------------------------------------------------------

    /// Puts decorations layer `layer` on the Projects tree (`(path,
    /// decoration)`; an empty list removes it).  Files and folders not in
    /// the tree yet get theirs when they appear; the first layer set wins
    /// where two decorate the same path.
    pub fn set_tree_decorations(
        &mut self,
        app: &mut App,
        layer: &str,
        items: Vec<(PathBuf, TreeDecoration)>,
    ) {
        let items: Vec<(String, TreeDecoration)> =
            items.into_iter().map(|(p, d)| (tree_key(&p), d)).collect();
        let layers = &mut self.features.tree_layers;
        match layers.iter_mut().find(|(l, _)| l == layer) {
            Some(l) if items.is_empty() => {
                let l = l.0.clone();
                layers.retain(|(n, _)| *n != l);
            }
            Some(l) => l.1 = items,
            None if items.is_empty() => {}
            None => layers.push((layer.to_string(), items)),
        }
        self.decorate_project_tree(app);
    }

    /// The decoration the Projects tree shows for `path`.
    pub fn tree_decoration(&self, path: &Path) -> Option<TreeDecoration> {
        let k = tree_key(path);
        self.features
            .tree_layers
            .iter()
            .find_map(|(_, items)| items.iter().find(|(p, _)| *p == k).map(|(_, d)| *d))
    }

    /// Paints the decorations onto the Projects tree's nodes (after it was
    /// filled).
    pub fn decorate_project_tree(&mut self, app: &mut App) {
        let Some(tv) = self.explorer else { return };
        let map: std::collections::HashMap<&str, TreeDecoration> = self
            .features
            .tree_layers
            .iter()
            .rev()
            .flat_map(|(_, items)| items.iter().map(|(p, d)| (p.as_str(), *d)))
            .collect();
        let keys: Vec<String> = self
            .explorer_entries
            .iter()
            .map(|e| tree_key(&e.path))
            .collect();
        let t = &mut app[tv];
        let nodes: Vec<(NodeId, u64)> = t
            .items()
            .iter_depth_first()
            .filter_map(|(id, _)| t.items().get(id).map(|n| (id, n.data)))
            .collect();
        let mut changed = false;
        for (id, data) in nodes {
            let d = keys
                .get(data as usize)
                .and_then(|k| map.get(k.as_str()))
                .copied()
                .unwrap_or_default();
            // Layers give light colors (dark green on the dark theme was unreadable).
            let color = d.color.map(|c| legible(ccl::styles::adapt(c)));
            if let Some(n) = t.items_mut().get_mut(id)
                && (n.font_color != color || n.bold != d.bold)
            {
                n.font_color = color;
                n.bold = d.bold;
                changed = true;
            }
        }
        if changed {
            t.ctl.invalidate();
        }
    }

    // ---- status bar ---------------------------------------------------------------------

    /// Sets the text of status item `id`.
    pub fn set_status_item(&mut self, app: &mut App, id: &str, text: impl Into<String>) {
        let (Some(s), Some(i)) = (
            self.status,
            self.features
                .status
                .iter()
                .find(|(n, _)| *n == id)
                .map(|(_, i)| *i),
        ) else {
            return;
        };
        let text: String = text.into();
        app[s].set_panel_text(i, text.clone());
        self.status_item_changed(app, id, &text);
    }

    /// The status bar panel of item `id`.
    pub fn status_item_index(&self, id: &str) -> Option<usize> {
        self.features
            .status
            .iter()
            .find(|(n, _)| *n == id)
            .map(|(_, i)| *i)
    }

    // ---- settings ---------------------------------------------------------------------------

    /// A feature setting (`debug.adapter`).
    pub fn feature_setting(&self, key: &str) -> Option<&str> {
        self.settings.features.get(key)
    }

    /// Sets and saves a feature setting (an empty value removes it).
    pub fn set_feature_setting(&mut self, app: &mut App, key: &str, value: impl Into<String>) {
        self.settings.features.set(key, value);
        self.save_settings(app);
        self.status_setting_changed(app, key);
    }

    /// Removes every feature setting whose key starts with `prefix` and saves; whether any was there.
    pub fn clear_feature_settings(&mut self, app: &mut App, prefix: &str) -> bool {
        let before = self.settings.features.0.len();
        self.settings
            .features
            .0
            .retain(|(k, _)| !k.starts_with(prefix));
        let any = self.settings.features.0.len() != before;
        if any {
            self.save_settings(app);
        }
        any
    }

    /// Every feature's Tools > Options pages.
    pub fn feature_options_pages(&self) -> Vec<Box<dyn OptionsPage>> {
        self.features
            .slots
            .iter()
            .flatten()
            .flat_map(|f| f.options_pages())
            .collect()
    }

    // ---- editors and decorations ---------------------------------------------------------

    /// The path of the active code tab.
    pub fn active_path(&self, app: &App) -> Option<PathBuf> {
        self.active_doc(app).map(|i| self.docs[i].path.clone())
    }

    /// The editor of `path` when it is open.
    pub fn editor_of(&self, path: &Path) -> Option<Handle<CodeEdit>> {
        self.doc_index(path).map(|i| self.docs[i].editor)
    }

    /// Puts decorations layer `layer` on `path` (open or not); an empty
    /// set removes the layer.
    pub fn set_decorations(&mut self, app: &mut App, path: &Path, layer: &str, d: Decorations) {
        self.features
            .stored
            .retain(|s| !(s.layer == layer && workspace_same(&s.path, path)));
        if let Some(e) = self.editor_of(path) {
            // The file's other tabs (split editors) show the same marks.
            for j in self.doc_tabs_of(path) {
                let other = self.docs[j].editor;
                if other != e {
                    app[other].set_decorations(layer, d.clone());
                }
            }
            app[e].set_decorations(layer, d);
            return;
        }
        let st = &mut self.features.stored;
        st.retain(|s| !(s.layer == layer && workspace_same(&s.path, path)));
        if !d.is_empty() {
            st.push(StoredLayer {
                path: path.to_path_buf(),
                layer: layer.to_string(),
                decorations: d,
            });
        }
    }

    /// The decorations layer `layer` of `path` has now (lines moved by
    /// the edits made since it was set).
    pub fn decorations_of(&self, app: &App, path: &Path, layer: &str) -> Option<Decorations> {
        if let Some(e) = self.editor_of(path) {
            return app[e].decorations(layer).map(|d| d.clone());
        }
        self.features
            .stored
            .iter()
            .find(|s| s.layer == layer && workspace_same(&s.path, path))
            .map(|s| s.decorations.clone())
    }

    /// The files that have layer `layer`.
    pub fn decorated_files(&self, app: &App, layer: &str) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = self
            .docs
            .iter()
            .filter(|d| app[d.editor].decorations(layer).is_some())
            .map(|d| d.path.clone())
            .collect();
        out.extend(
            self.features
                .stored
                .iter()
                .filter(|s| s.layer == layer)
                .map(|s| s.path.clone()),
        );
        out
    }

    /// Removes layer `layer` from every file.
    pub fn clear_decoration_layer(&mut self, app: &mut App, layer: &str) {
        for d in &self.docs {
            app[d.editor].clear_decorations(layer);
        }
        self.features.stored.retain(|s| s.layer != layer);
    }

    // ---- hooks (called from ide.rs and code.rs) ----------------------------------------------

    /// A code tab was made: its stored decorations, its gutter and code
    /// lens clicks, its context menu; then the features hear of it.
    pub fn features_doc_opened(&mut self, app: &mut App, i: usize) {
        let (path, editor) = (self.docs[i].path.clone(), self.docs[i].editor);
        let (mine, rest): (Vec<StoredLayer>, Vec<StoredLayer>) =
            std::mem::take(&mut self.features.stored)
                .into_iter()
                .partition(|s| workspace_same(&s.path, &path));
        self.features.stored = rest;
        for s in mine {
            app[editor].set_decorations(&s.layer, s.decorations);
        }
        let me = self.me();
        app[editor]
            .on_gutter_click
            .set(move |app, sender, a: &mut GutterClickArgs| {
                // The glyph margin belongs to decorations (breakpoints): no line
                // selection there.
                if a.area == GutterArea::Glyph {
                    a.handled = true;
                }
                let (sid, a) = (sender.base().id(), a.clone());
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        let Some(path) = ide
                            .docs
                            .iter()
                            .find(|d| d.editor.id() == sid)
                            .map(|d| d.path.clone())
                        else {
                            return;
                        };
                        ide.feature_event(
                            app,
                            &IdeEvent::GutterClicked {
                                path: &path,
                                line: a.line,
                                button: a.button,
                                area: a.area,
                                marks: &a.marks,
                            },
                        );
                    });
                });
            });
        app[editor]
            .on_gutter_drag
            .set(move |app, sender, a: &mut GutterDragArgs| {
                let (sid, a) = (sender.base().id(), a.clone());
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        let Some(path) = ide
                            .docs
                            .iter()
                            .find(|d| d.editor.id() == sid)
                            .map(|d| d.path.clone())
                        else {
                            return;
                        };
                        ide.feature_event(
                            app,
                            &IdeEvent::GutterDragged {
                                path: &path,
                                layer: &a.layer,
                                tag: a.tag,
                                from: a.from,
                                to: a.to,
                            },
                        );
                    });
                });
            });
        app[editor]
            .on_virtual_line_click
            .set(move |app, sender, a: &mut VirtualLineClickArgs| {
                let (sid, a) = (sender.base().id(), a.clone());
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        let Some(path) = ide
                            .docs
                            .iter()
                            .find(|d| d.editor.id() == sid)
                            .map(|d| d.path.clone())
                        else {
                            return;
                        };
                        ide.feature_event(
                            app,
                            &IdeEvent::VirtualLineClicked {
                                path: &path,
                                line: a.line,
                                layer: &a.layer,
                                tag: a.tag,
                                part: a.part,
                            },
                        );
                    });
                });
            });
        app[editor]
            .on_ghost_click
            .set(move |app, sender, a: &mut GhostClickArgs| {
                let (sid, line) = (sender.base().id(), a.line);
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        let Some(path) = ide
                            .docs
                            .iter()
                            .find(|d| d.editor.id() == sid)
                            .map(|d| d.path.clone())
                        else {
                            return;
                        };
                        ide.feature_event(app, &IdeEvent::GhostClicked { path: &path, line });
                    });
                });
            });
        self.wire_editor_keys(app, editor);
        if !self.attach_alt_popup(app, editor.id(), &path) {
            self.attach_code_popup(app, editor.id());
        }
        self.feature_event(
            app,
            &IdeEvent::FileOpened {
                path: &path,
                editor,
            },
        );
    }

    /// A code tab is closing: its decorations are kept for the file.
    pub fn features_doc_closing(&mut self, app: &mut App, i: usize) {
        let (path, editor) = (self.docs[i].path.clone(), self.docs[i].editor);
        for layer in app[editor].decoration_layers() {
            if let Some(d) = app[editor].decorations(&layer).map(|d| d.clone()) {
                self.features.stored.push(StoredLayer {
                    path: path.clone(),
                    layer,
                    decorations: d,
                });
            }
        }
        self.feature_event(app, &IdeEvent::FileClosed(&path));
    }

    pub fn features_doc_saved(&mut self, app: &mut App, i: usize) {
        let path = self.docs[i].path.clone();
        self.feature_event(app, &IdeEvent::FileSaved(&path));
    }

    /// The Projects tree's folder changed from `old` to the current one.
    pub fn features_project_changed(&mut self, app: &mut App, old: Option<PathBuf>) {
        if let Some(old) = old {
            self.feature_event(app, &IdeEvent::ProjectClosed(&old));
        }
        if let Some(new) = self.project_root.clone() {
            self.feature_event(app, &IdeEvent::ProjectOpened(&new));
        }
    }

    pub fn features_active_changed(&mut self, app: &mut App) {
        let path = self.active_path(app);
        self.feature_event(app, &IdeEvent::ActiveFileChanged(path.as_deref()));
    }

    /// The build ended (the tools waiting on it hear first).
    pub fn build_finished(&mut self, app: &mut App, success: bool) {
        self.build_finished_for_tools(app, success);
        self.feature_event(app, &IdeEvent::BuildFinished { success });
    }

    /// The code editors' context menu: the features' items, then the
    /// built-in ones.
    pub fn attach_code_popup(&mut self, app: &mut App, editor: ComponentId) {
        let me = self.me();
        let popup = match self.features.code_popup.filter(|p| app.exists(*p)) {
            Some(p) => p,
            None => {
                let p = app.create::<PopupMenu>(Some(me)).id();
                // What every editor's menu starts with (navigation, then the clipboard), then the
                // features' items in submenus (33 loose items put the clipboard off the screen).
                let mut items: Vec<(String, Option<IdeCommand>)> = Vec::new();
                for (caption, cmd) in [
                    (
                        "Go to &Definition",
                        Some(IdeCommand::Ext(ExtCommand(nav::GOTO_DEFINITION))),
                    ),
                    (
                        "Pee&k Definition",
                        Some(IdeCommand::Ext(ExtCommand(nav::PEEK))),
                    ),
                    ("Find All &References", Some(IdeCommand::FindReferences)),
                    ("Re&name Symbol...", Some(IdeCommand::RenameSymbol)),
                    ("&Quick Fix...", Some(IdeCommand::QuickFix)),
                    ("-", None),
                    ("Cu&t", Some(IdeCommand::Cut)),
                    ("&Copy", Some(IdeCommand::Copy)),
                    ("&Paste", Some(IdeCommand::Paste)),
                ] {
                    items.push((caption.to_string(), cmd));
                }
                // The submenus, in order, with what the editor itself adds to them.
                let ext = |id: &'static str| Some(IdeCommand::Ext(ExtCommand(id)));
                // (submenu caption, its items: caption and command).
                type Submenu = (&'static str, Vec<(String, Option<IdeCommand>)>);
                let mut subs: Vec<Submenu> = vec![
                    ("&Go To", Vec::new()),
                    (
                        "&Source",
                        vec![
                            ("Format Se&lection".into(), ext("Editor.FormatSelection")),
                            ("E&xpand Selection".into(), ext("Editor.ExpandSelection")),
                            ("Shrin&k Selection".into(), ext("Editor.ShrinkSelection")),
                        ],
                    ),
                    ("Run and De&bug", Vec::new()),
                    (
                        "F&old",
                        vec![
                            ("&Fold".into(), ext("Editor.Fold")),
                            ("&Unfold".into(), ext("Editor.Unfold")),
                            ("Fold &All".into(), ext("Editor.FoldAll")),
                            ("Unfold A&ll".into(), ext("Editor.UnfoldAll")),
                            ("&Toggle Fold".into(), ext("Editor.ToggleFold")),
                        ],
                    ),
                    (
                        "Tr&ansform",
                        vec![
                            ("To &Upper Case".into(), ext("Editor.UpperCase")),
                            ("To &Lower Case".into(), ext("Editor.LowerCase")),
                            ("&Title Case".into(), ext("Editor.TitleCase")),
                            ("&Snake Case".into(), ext("Editor.SnakeCase")),
                            ("&Kebab Case".into(), ext("Editor.KebabCase")),
                            ("&Camel Case".into(), ext("Editor.CamelCase")),
                            ("&Pascal Case".into(), ext("Editor.PascalCase")),
                            ("-".into(), None),
                            (
                                "Sort Lines &Ascending".into(),
                                ext("Editor.SortLinesAscending"),
                            ),
                            (
                                "Sort Lines &Descending".into(),
                                ext("Editor.SortLinesDescending"),
                            ),
                        ],
                    ),
                    ("A&I Assistant", Vec::new()),
                    ("&Version Control", Vec::new()),
                ];
                let mut loose: Vec<(String, Option<IdeCommand>)> = Vec::new();
                // The features' items in the order of `POPUP_ORDER` (the most used first), the rest after.
                let mut from_features: Vec<_> = self
                    .features
                    .commands
                    .iter()
                    .filter_map(|(_, c)| {
                        c.context
                            .filter(|_| c.id != nav::PEEK)
                            .map(|caption| (c, caption))
                    })
                    .collect();
                from_features.sort_by_key(|(c, _)| {
                    POPUP_ORDER
                        .iter()
                        .position(|id| *id == c.id)
                        .unwrap_or(usize::MAX)
                });
                for (c, caption) in from_features {
                    let (sub, caption) = match popup_submenu(c.id) {
                        Some(name) => (
                            subs.iter().position(|(n, _)| *n == name),
                            caption.strip_prefix("Git: ").unwrap_or(caption),
                        ),
                        None => (None, caption),
                    };
                    match sub {
                        Some(k) => subs[k].1.push((caption.to_string(), Some(c.command()))),
                        None => loose.push((caption.to_string(), Some(c.command()))),
                    }
                }
                self.features.code_popup_keys.clear();
                let add = |app: &mut App,
                           keys: &mut Vec<(ComponentId, String, IdeCommand)>,
                           parent: ComponentId,
                           caption: &str,
                           cmd: Option<IdeCommand>| {
                    let item = app.create_menu_item(Some(me), parent, caption);
                    if let Some(cmd) = cmd {
                        app[item].on_click.set(move |app, _, _| {
                            app.with_taken_as::<Ide, _>(me, |app, ide| ide.execute(app, cmd));
                        });
                        // Captions with a key of their own keep it.
                        if !caption.contains('\t') {
                            keys.push((item.id(), caption.to_string(), cmd));
                        }
                    }
                    item
                };
                let mut keys = Vec::new();
                for (caption, cmd) in &items {
                    add(app, &mut keys, p, caption, *cmd);
                }
                if subs.iter().any(|(_, v)| !v.is_empty()) {
                    add(app, &mut keys, p, "-", None);
                }
                for (name, children) in &subs {
                    if children.is_empty() {
                        continue;
                    }
                    let parent = add(app, &mut keys, p, name, None).id();
                    for (caption, cmd) in children {
                        add(app, &mut keys, parent, caption, *cmd);
                    }
                }
                if !loose.is_empty() {
                    add(app, &mut keys, p, "-", None);
                    for (caption, cmd) in &loose {
                        add(app, &mut keys, p, caption, *cmd);
                    }
                }
                self.features.code_popup_keys = keys;
                self.features.code_popup = Some(p);
                self.refresh_code_popup_keys(app);
                p
            }
        };
        if let Some(c) = app.control_mut(editor) {
            c.ctl_mut().popup_menu = Some(popup);
        }
    }

    /// The context menu of SQL scripts (they lead with the run commands) and of plain text (no
    /// language server: no navigation, refactoring or debugging items). `false`: the full menu.
    pub fn attach_alt_popup(&mut self, app: &mut App, editor: ComponentId, path: &Path) -> bool {
        let sql = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("sql"));
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let plain = matches!(
            ext.as_str(),
            "txt"
                | "md"
                | "markdown"
                | "json"
                | "toml"
                | "yaml"
                | "yml"
                | "csv"
                | "tsv"
                | "log"
                | "ini"
                | "cfg"
                | "conf"
                | "xml"
                | "rfm"
                | "env"
                | "gitignore"
        );
        if !sql && !plain {
            return false;
        }
        let me = self.me();
        let popup = match self
            .features
            .alt_popups
            .iter()
            .find(|(s, p)| *s == sql && app.exists(*p))
            .map(|(_, p)| *p)
        {
            Some(p) => p,
            None => {
                let p = app.create::<PopupMenu>(Some(me)).id();
                let ext = |id: &'static str| Some(IdeCommand::Ext(ExtCommand(id)));
                let mut items: Vec<(&str, Option<IdeCommand>)> = Vec::new();
                if sql {
                    items.extend([
                        ("&Run Statement", ext("SqlEditor.Run")),
                        ("Run &Script", ext("SqlEditor.RunScript")),
                        ("E&xplain", ext("SqlEditor.Explain")),
                        ("&Format SQL", ext("SqlEditor.Format")),
                        ("Open in &Query Editor", ext("SqlEditor.OpenInVisualQuery")),
                        ("-", None),
                    ]);
                }
                items.extend([
                    ("Cu&t", Some(IdeCommand::Cut)),
                    ("&Copy", Some(IdeCommand::Copy)),
                    ("&Paste", Some(IdeCommand::Paste)),
                    ("-", None),
                ]);
                items.extend([
                    ("Format Se&lection", ext("Editor.FormatSelection")),
                    ("E&xpand Selection", ext("Editor.ExpandSelection")),
                    ("Shrin&k Selection", ext("Editor.ShrinkSelection")),
                ]);
                let mut keys = Vec::new();
                for (caption, cmd) in items {
                    let item = app.create_menu_item(Some(me), p, caption);
                    if let Some(cmd) = cmd {
                        app[item].on_click.set(move |app, _, _| {
                            app.with_taken_as::<Ide, _>(me, |app, ide| ide.execute(app, cmd));
                        });
                        keys.push((item.id(), caption.to_string(), cmd));
                    }
                }
                self.features.alt_popup_keys.extend(keys);
                self.features.alt_popups.push((sql, p));
                self.refresh_code_popup_keys(app);
                p
            }
        };
        if let Some(c) = app.control_mut(editor) {
            c.ctl_mut().popup_menu = Some(popup);
        }
        true
    }

    /// The code editors' context menu (for tests).
    pub fn code_popup(&self) -> Option<ComponentId> {
        self.features.code_popup
    }

    /// The current keys after the code editors' context menu items.
    pub fn refresh_code_popup_keys(&mut self, app: &mut App) {
        for (item, caption, cmd) in self
            .features
            .code_popup_keys
            .iter()
            .chain(self.features.alt_popup_keys.iter())
            .cloned()
            .collect::<Vec<_>>()
        {
            let sc = self.shortcut_of(cmd);
            let text = if sc.key.is_none() {
                caption
            } else {
                format!("{caption}\t{sc}")
            };
            if let Some(m) = app.get_mut::<MenuItem>(item)
                && m.caption() != text
            {
                m.set_caption(text);
            }
        }
    }
}

/// The order of the features' items in the code editor's submenus (what is not listed follows).
const POPUP_ORDER: [&str; 17] = [
    "Nav.GotoTypeDefinition",
    "Docs.Symbol",
    "CallHierarchy",
    "TraitImplementations",
    "ShowInDiagram",
    "Debug.ShowDisassembly",
    "Debug.ToggleBreakpoint",
    "Debug.BreakpointProperties",
    "Debug.RunToCursor",
    "Debug.SetNextStatement",
    "Debug.AddWatch",
    "Debug.Evaluate",
    "Test.RunAtCursor",
    "Test.DebugAtCursor",
    "Terminal.RunSelection",
    "AI.Explain",
    "AI.Fix",
];

/// The submenu of the code editor's context menu a feature's item goes in (`None`: the menu's end).
pub fn popup_submenu(id: &str) -> Option<&'static str> {
    Some(match id {
        nav::TYPE_DEF
        | "TraitImplementations"
        | "CallHierarchy"
        | "ShowInDiagram"
        | "Debug.ShowDisassembly"
        | "Docs.Symbol"
        | "Cpp.SwitchHeaderSource" => "&Go To",
        "Lint.FixFile" | "Editor.InsertSnippet" | "SqlEditor.OpenInVisualQuery" => "&Source",
        "Debug.RunToCursor"
        | "Debug.SetNextStatement"
        | "Debug.ToggleBreakpoint"
        | "Debug.BreakpointProperties"
        | "Debug.AddWatch"
        | "Debug.Evaluate"
        | "Debug.StepOver"
        | "Test.RunAtCursor"
        | "Test.DebugAtCursor"
        | "Terminal.RunSelection" => "Run and De&bug",
        "AI.Explain" | "AI.Fix" | "AI.GenerateTests" => "A&I Assistant",
        "Git.DiffFile" | "Git.ToggleBlame" | "Git.FileHistory" => "&Version Control",
        _ => return None,
    })
}

/// More keys of built-in commands (they cannot be remapped).
pub fn builtin_extra_keys(cmd: IdeCommand) -> &'static [&'static str] {
    match cmd {
        // VS and JetBrains users press Alt+Enter; Ctrl+. is VS Code's.
        IdeCommand::QuickFix => &["Alt+Enter"],
        _ => &[],
    }
}

/// A path as the Projects tree's decorations key it.
pub fn tree_key(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let s = s
        .strip_prefix("//?/")
        .unwrap_or(&s)
        .trim_end_matches('/')
        .to_string();
    if cfg!(windows) { s.to_lowercase() } else { s }
}

pub fn workspace_same(a: &Path, b: &Path) -> bool {
    crate::designer::workspace::same_path(a, b)
}

/// How little a feature's status panel matters when the bar is too narrow (see
/// `StatusPanel::priority`; 0 is never hidden, the highest number goes first).
pub fn status_priority(owner: &str, id: &str) -> u8 {
    match (owner, id) {
        ("debug", _) => 0,
        ("scm", _) => 2,
        ("notifications", _) | ("trust", _) | ("bgtasks", _) => 3,
        ("files", "files.indent") => 4,
        ("remote", _) | ("wsl", _) | ("workspace", _) | ("runtarget", _) | ("mcp", _) => 5,
        ("todo", _) | ("packages", _) | ("kbmacros", _) | ("assistant", _) => 6,
        ("tasks", _) => 7,
        ("files", "files.eol") => 7,
        ("files", "files.encoding") => 8,
        ("largefile", _) => 8,
        ("files", "files.editorconfig") => 9,
        _ => 6,
    }
}

/// `c` moved toward white (dark palette) or black (light one) until it differs from the window color by at least
/// 110 of 255 in lightness: a git color stays readable on any skin.
fn legible(c: Color) -> Color {
    use ccl::styles::{is_dark, luminance};
    let Color::Rgb(r, g, b) = c else { return c };
    let (back, to) = (
        i32::from(luminance(Color::WINDOW)),
        if is_dark() { 255 } else { 0 },
    );
    let at = |t: i32| {
        let mix = |v: u8| (i32::from(v) + (to - i32::from(v)) * t / 10) as u8;
        Color::Rgb(mix(r), mix(g), mix(b))
    };
    (0..=10)
        .map(at)
        .find(|c| (i32::from(luminance(*c)) - back).abs() >= 110)
        .unwrap_or_else(|| at(10))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, caption: &str, group: i32, cmd: &'static str) -> MenuEntry {
        MenuEntry {
            path: path.split('/').map(str::to_string).collect(),
            caption: caption.into(),
            key: ShortCut::none(),
            cmd: IdeCommand::Ext(ExtCommand(cmd)),
            group,
            check: false,
            separator: false,
        }
    }

    fn captions(nodes: &[MenuNode]) -> Vec<String> {
        nodes
            .iter()
            .map(|n| match n {
                MenuNode::Separator => "-".to_string(),
                MenuNode::Command { caption, .. } => caption.clone(),
                MenuNode::Sub { caption, items } => {
                    format!("{caption}>[{}]", captions(items).join(","))
                }
            })
            .collect()
    }

    #[test]
    fn menus_follow_the_menu_order_and_groups_get_separators() {
        let mut sep = entry("&File", "-", 0, "x");
        sep.separator = true;
        let es = vec![
            entry("&File", "&New", 0, "a"),
            sep,
            entry("&File", "E&xit", 0, "b"),
            entry("&Help", "&About", ABOUT_GROUP, "about"),
            entry("&Debug", "&Toggle Breakpoint", 20, "bp"),
            entry("&Debug", "&Start", 10, "start"),
            entry("&Debug", "Step &Over", 10, "over"),
            entry("&File", "Recent &Tests", FEATURE_GROUP, "t"),
            entry("&Help", "&Documentation", FEATURE_GROUP, "docs"),
            entry("&View", "&Messages", 0, "m"),
            entry("&View/Tool &Windows", "&Outline", 100, "outline"),
            entry("&View/Tool &Windows", "&Breakpoints", 100, "bps"),
            entry("Wei&rd", "Thing", 100, "w"),
            entry("&Tools", "&Options", 0, "o"),
        ];
        let plan = plan_menus(&es);
        let tops: Vec<&str> = plan.iter().map(|(t, _)| t.as_str()).collect();
        assert_eq!(
            tops,
            ["&File", "&View", "&Debug", "Wei&rd", "&Tools", "&Help"]
        );
        assert_eq!(
            captions(&plan[0].1),
            ["&New", "-", "E&xit", "-", "Recent &Tests"]
        );
        assert_eq!(
            captions(&plan[1].1),
            ["&Messages", "-", "Tool &Windows>[&Outline,&Breakpoints]"]
        );
        assert_eq!(
            captions(&plan[2].1),
            ["&Start", "Step &Over", "-", "&Toggle Breakpoint"]
        );
        assert_eq!(captions(&plan[5].1), ["&Documentation", "-", "&About"]);
        assert_eq!(
            command_name(&["&View".into(), "Tool &Windows".into()], "&Outline..."),
            "View: Tool Windows: Outline"
        );
    }

    #[test]
    fn command_specs_build_in_const_context() {
        const C: CommandSpec = CommandSpec::new("Debug.StepOver", "Step &Over")
            .menu("&Debug")
            .group(10)
            .key("F8")
            .extra_keys(&["F10"])
            .context("Step Over")
            .tool("run", "Step over");
        assert_eq!(C.command(), IdeCommand::Ext(ExtCommand("Debug.StepOver")));
        assert_eq!(C.key, "F8");
        assert_eq!(C.extra_keys, ["F10"]);
        assert!(!C.check && C.tool.is_some());
        assert_eq!(keymap::command_key(C.command()), "Debug.StepOver");
    }

    #[test]
    fn feature_settings_set_get_and_remove() {
        let mut s = FeatureSettings::default();
        s.set("debug.adapter", "lldb-dap");
        s.set("git.blame", "true");
        assert_eq!(s.get("debug.adapter"), Some("lldb-dap"));
        assert!(s.get_bool("git.blame", false));
        assert!(s.get_bool("missing", true));
        s.set("debug.adapter", "");
        assert_eq!(s.get("debug.adapter"), None);
    }
}
