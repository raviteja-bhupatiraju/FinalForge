//! A single-window IDE around the designer, laid out like modern Delphi:
//!
//! ```text
//! +-- menu: File Edit View Run --------------------------------------------+
//! +-- tool bar: new open save | undo redo | cut copy paste delete | align  |
//! | Structure       |[Design][Form1.rfm]                  | Tool Palette   |
//! | (tree + icons)  |  +-[ Form1 ]-------------+          | [search]       |
//! |=================|  | designed form         |          | v Standard     |
//! | Object Inspector|  | (handles, anchors,    |          |   Label       |
//! | [Button1: TB.. ]|  |  guides)              |          |   Button      |
//! | [search]        |  +-----------------------+          | > Additional   |
//! | [Properties|Ev.]|                                     |                |
//! | Name    Button1 |                                     |                |
//! +-- status bar: position | size | modified | message --------------------+
//! ```
//!
//! Everything is built from ordinary CCL controls, so the IDE runs on any
//! widgetset, including the text one (which is how it is tested).  Besides
//! the mouse-driven workflow, the IDE understands text commands (through
//! `App::on_command`), e.g. `new Button 40 40`, `select Button1`,
//! `set Caption OK`, `move 8 0`, `undo`, `save form.rfm`, `run`.

use std::collections::HashMap;

use ccl::app::App;
use ccl::comctrls::{
    NodeId, PageControl, StatusBar, TabSheet, ToolBar, ToolButton, ToolButtonStyle, TreeView,
};
use ccl::component::{Component, ComponentId, Handle};
use ccl::controls::Control;
use ccl::dialogs::{ColorDialog, OpenDialog, SaveDialog};
use ccl::extctrls::{Panel, Splitter};
use ccl::forms::{Form, FormBase, FormControl, ScrollBox};
use ccl::imglist::ImageList;
use ccl::menus::{MainMenu, MenuItem, PopupMenu};
use ccl::reflect::{PropKind, Value};
use ccl::searchbox::SearchBox;
use ccl::stdctrls::{Button, ComboBox, ComboBoxStyle, Edit, ListBox, Memo};
use ccl::types::*;

use super::filterbox::filter_box;
use super::inspector::{self, InspectorRow};
use super::palette::ComponentPalette;
use super::propgrid::{PropEditArgs, PropPathArgs, PropertyGrid};
use super::{AlignCommand, DesignHost, DesignSurface};

/// Looks up a control the UI construction just created; a miss is a construction bug, so it panics naming the type.
pub fn ui_mut<T: Component>(app: &mut App, h: impl Into<ComponentId>) -> &mut T {
    app.get_mut::<T>(h).unwrap_or_else(|| {
        panic!(
            "{} missing during UI construction",
            std::any::type_name::<T>()
        )
    })
}

/// A message for a failed file action: "Could not <action> <file name>: <cause>. <hint>".
pub fn io_message(action: &str, path: &std::path::Path, e: &std::io::Error) -> String {
    use std::io::ErrorKind;
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().to_string(),
    );
    let (cause, hint) = match e.kind() {
        ErrorKind::NotFound => (
            "it was not found",
            "Check that the file or folder still exists.",
        ),
        ErrorKind::PermissionDenied => (
            "access was denied",
            "Check that the file is not open elsewhere or read-only.",
        ),
        ErrorKind::AlreadyExists => ("it already exists", "Choose another name."),
        ErrorKind::InvalidInput | ErrorKind::InvalidData => (
            "the name or content is not valid",
            "Check the file name and its content.",
        ),
        ErrorKind::StorageFull => ("the disk is full", "Free some space and try again."),
        ErrorKind::ReadOnlyFilesystem => ("the location is read-only", "Choose another location."),
        _ => return format!("Could not {action} {name}: {e}."),
    };
    format!("Could not {action} {name}: {cause}. {hint}")
}

/// A short accessible name from a hint: the text before the first " (" or ":".
pub fn accessible_label(hint: &str) -> String {
    let end = hint
        .find(" (")
        .into_iter()
        .chain(hint.find(':'))
        .min()
        .unwrap_or(hint.len());
    hint[..end].trim().to_string()
}

pub mod about;
pub mod assistant_ui;
pub mod code;
pub mod configs_dialog;
pub mod core_build;
pub mod core_commands;
pub mod core_construct;
pub mod core_inspector;
pub mod core_project;
pub mod core_surface;
pub mod crate_deps;
pub mod crates;
pub mod editors;
pub mod empty_state;
pub mod features;
pub mod inspector_view;
pub mod installer_ui;
pub mod layout;
pub mod missing_classes;
pub mod notifications;
pub mod packages_ui;
pub mod project_ui;
pub mod rfm_edit;
pub mod ribbon_ui;
mod scratch_cleanup;
pub mod session_end;
pub mod status_ui;
pub mod workspace_roots;
use workspace_roots::ROOT_NODE_BASE;
pub mod find;
pub mod groups;
pub mod wizards_ui;
pub use super::iconbar;
pub use super::shared::{edit_lines_dialog, palette_classes, split_args};
pub mod bindings_ui;
pub mod borrowviz;
#[cfg(test)]
mod borrowviz_tests;
pub mod catalog;
pub mod ccl_upgrade_ui;
pub mod keymap;
pub mod keymap_page;
pub mod livedata_ui;
pub mod lsp;
pub mod mcp_tools;
pub mod msgview;
pub mod options;
pub mod options_layout;
pub mod panes;
pub mod project_scope;
pub mod project_tree;
pub mod settings;
mod systrash;
#[cfg(test)]
pub(crate) mod test_dirs;
pub mod tools;
pub mod uml_ui;
pub mod uses_ui;
pub mod views;
pub use uses_ui::{
    UsesAnswer, UsesChange, UsesEntry, build_uses_dialog, read_uses_dialog, set_uses_dialog_hook,
};
pub mod db_wizard_ui;
pub mod erd_ui;
pub use erd_ui::ErdAction;
pub mod device_ui;
pub mod disk_watch;
pub mod drop_ui;
pub mod editorconfig_ui;
pub mod vscode_ui;
pub use about::{about_dialog, about_info, logo};
pub use catalog::{CatalogAction, CatalogEntry};
pub use code::{
    FindRequest, OpenDoc, find_dialog, input_dialog, language_for, quick_pick_dialog,
    quick_pick_dialog_noted,
};
pub use configs_dialog::build_configurations_dialog;
pub use crates::{CargoSpot, CratesFetch, CratesQuery};
pub use disk_watch::DiskAction;
pub use features::cmdbar::BarRowInfo;
pub use features::{ExtCommand, IdeEvent, IdeFeature};
pub use keymap::{BoundKeys, CommandInfo, command_key};
pub use lsp::{FeatureRequest, component_first};
pub use packages_ui::prefetch_packages;
pub use settings::{Settings, crash_folder, default_settings_file};

/// VS Code runs a new folder in Restricted Mode, which turns rust-analyzer
/// (and so code completion) off until the folder is trusted.
const TRUST_HINT: &str = "If VS Code shows Restricted Mode, choose Trust (trusting the parent folder covers all your projects) so rust-analyzer can complete code.";

/// Menu, tool bar and command identifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IdeCommand {
    New,
    Open,
    Save,
    SaveAs,
    SaveAll,
    Exit,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Delete,
    SelectAll,
    BringToFront,
    SendToBack,
    AlignLefts,
    AlignTops,
    AlignRights,
    AlignBottoms,
    AlignHCenters,
    AlignVCenters,
    CenterHorizontally,
    CenterVertically,
    SpaceEquallyHorizontally,
    SpaceEquallyVertically,
    SameWidth,
    SameHeight,
    ShrinkWidth,
    GrowWidth,
    ShrinkHeight,
    GrowHeight,
    TabOrder,
    /// Edit > Size: the selection's widths and heights.
    Size,
    /// Edit > Scale: the selection (or the form's controls) by a percentage.
    Scale,
    ToggleGrid,
    ToggleSnap,
    ToggleGuides,
    ToggleAnchors,
    ToggleView,
    /// Open the form's code file in the external editor (VS Code).
    OpenCode,
    /// Open the form's `.rfm` text in the external editor.
    OpenFormText,
    /// Create a Cargo project for the form (`Cargo.toml`, `src/main.rs`,
    /// `src/unit1.rfm`, `src/unit1.rs`).
    NewProject,
    /// Open the form's project folder in the external editor.
    OpenProjectInVsCode,
    /// File > Open Project: a Cargo project (its Cargo.toml), with its form.
    OpenProject,
    /// Save, generate the missing handlers, `cargo run` the project.
    RunApp,
    /// Show the designed form as a real form inside the IDE.
    Run,
    /// Show or hide the Messages pane (build errors and warnings).
    ToggleMessages,
    /// `cargo build` the project without running it (Delphi's Compile).
    Compile,
    /// Stop the running program or build (Delphi's Program Reset).
    ProgramReset,
    /// Show a project folder (its Cargo.toml) in the Projects tree.
    OpenFolder,
    /// Close the active code tab.
    CloseTab,
    NextTab,
    PreviousTab,
    /// Go to a project file by fuzzy name (Ctrl+P).
    QuickOpen,
    /// Search the project (Shift+Ctrl+F).
    FindInFiles,
    GotoLine,
    NavigateBack,
    NavigateForward,
    /// Run any IDE command by name (Shift+Ctrl+P).
    CommandPalette,
    /// File > VS Code > Open File in VS Code: the active file at the caret
    /// (or the form's code).
    OpenInVsCode,
    /// Every reference to the symbol at the caret (Shift+F12).
    FindReferences,
    GotoImplementation,
    /// Rename the symbol at the caret everywhere (F2).
    RenameSymbol,
    FormatDocument,
    /// Quick fixes and refactorings at the caret (Ctrl+., also Alt+Enter).
    QuickFix,
    /// A symbol of the active file (Shift+Ctrl+O).
    GotoSymbol,
    /// A symbol of the workspace (Ctrl+T).
    WorkspaceSymbol,
    RestartLanguageServer,
    /// Run > Pause/Resume rust-analyzer (also the status bar panel's click).
    ToggleAnalyzer,
    /// Run > rust-analyzer Start Mode...: automatic, manual or ask.
    AnalyzerStartMode,
    /// Help > About Final Forge.
    About,
    /// File > Reopen: a recent project.
    Reopen,
    /// Run > Release Build: build with `--release`.
    ToggleRelease,
    /// File > Close All: every code tab (asking about unsaved ones).
    CloseAll,
    /// File > Revert: the active file (or the form) as saved on disk.
    Revert,
    /// Run > Parameters: the command line the program runs with.
    RunParameters,
    /// Run > Build Configurations: Debug, Release and custom ones.
    BuildConfigurations,
    /// View > Object Inspector (F11): to the inspector and back.
    ToggleInspector,
    /// View > Focus: the keyboard to the editor, Projects, Structure, the
    /// Tool Palette, Messages or Output (panes.rs).
    FocusEditor,
    FocusProjects,
    FocusStructure,
    FocusPalette,
    FocusMessages,
    FocusOutput,
    /// F6 / Shift+F6: the keyboard to the next or previous pane.
    NextPane,
    PreviousPane,
    /// Edit > Lock Controls: the designer neither moves nor resizes.
    LockControls,
    /// Component > Install Package: a crate of components on the palette.
    InstallPackage,
    UninstallPackage,
    /// File > New > Other: the New Items wizards.
    NewItems,
    /// File > New Project...: New Items on the projects.
    NewProjectItems,
    /// File > New Data Module: a data module in the project.
    NewDataModule,
    /// File > New Frame: a user component in the project.
    NewFrame,
    /// File > New Database Data Module: a data module made from a
    /// database by the Connect to Database wizard.
    NewDatabaseDataModule,
    /// File > Use Data Module (Alt+F11): the data modules the form uses.
    UseDataModule,
    /// File > Database > Connect to Database: the wizard on the open
    /// data module.
    ConnectToDatabase,
    /// File > Database > Refresh from Database: new tables and columns
    /// added to the open data module.
    RefreshFromDatabase,
    /// View > Forms: a form of the project, to design.
    ViewForms,
    /// Project > Use GTK Widgetset.
    UseGtk,
    /// Project > Fetch GTK Runtime.
    FetchGtkRuntime,
    /// Project > Remove from Project.
    RemoveFromProject,
    /// Project > Build Installer.
    BuildInstaller,
    /// View > Inlay Type Hints: the code editors show the types
    /// rust-analyzer infers.
    ToggleInlayHints,
    /// View > Borrow Error Explainer: markers on borrow-checker errors that show why.
    ToggleBorrowExplainer,
    /// View > Ownership View (Approximate): where the variable under the caret is live, moved and borrowed.
    ToggleOwnershipView,
    /// View > Appearance > Ribbon: the ribbon (on) or the classic menu bar (off).
    ToggleRibbon,
    /// View > Explain Borrow Error at Caret: the story of the caret line's borrow-checker error.
    ExplainBorrowError,
    /// File > Close Project: the IDE back to no project and a new form.
    CloseProject,
    /// Component > Rebuild Packages.
    RebuildPackages,
    /// Component > Reset Packages: only the default data package.
    ResetPackages,
    /// Tools > Options: the IDE's settings and key mappings.
    Options,
    /// Find in the active code tab (Ctrl+F), with replace (Ctrl+H).
    Find,
    Replace,
    FindNext,
    FindPrevious,
    /// A feature's command (`features.rs`): the Model menu, View > AI
    /// Assistant, and whatever features add.
    Ext(ExtCommand),
    /// View > Reset Window Layout: the default panes and sizes of the
    /// editing and debugging layouts.
    ResetLayout,
    /// View > Bindings Manager: every binding of the form in a list.
    ViewBindings,
    /// View > Bindings Designer: the form's bindings as a diagram.
    ViewBindingsDesigner,
    /// View > Data Diagram: the data module's tables and relationships.
    ViewDataDiagram,
    /// Bind Visually: the selection in the Bindings Designer.
    BindVisually,
    /// File > Database > Live Data in the Designer: designed datasets with `Active = True` open and
    /// their controls show the data (livedata_ui.rs).
    ToggleLiveData,
}

/// A handler renamed or removed in the form's code file with an event (`handler_renamed`), so the
/// code goes back and forth with the event's undo step.
pub struct HandlerCode {
    step: u64,
    unit: std::path::PathBuf,
    old: String,
    /// Empty: removed.
    new: String,
    /// The unit before and after.
    before: String,
    after: String,
    undone: bool,
}

/// The IDE main form.
#[derive(Default)]
pub struct Ide {
    pub form: FormBase,
    pub toolbar: Option<Handle<ToolBar>>,
    /// The ribbon (`ribbon_ui.rs`); `None` on the terminal front ends.
    pub ribbon: Option<Handle<ccl::ribbon::Ribbon>>,
    /// The ribbon's commands and what it shows now, to push only the changes (`refresh_ribbon`).
    pub ribbon_cache: ribbon_ui::RibbonCache,
    pub palette: Option<Handle<ComponentPalette>>,
    pub palette_search: Option<Handle<SearchBox>>,
    pub structure: Option<Handle<TreeView>>,
    pub selector: Option<Handle<ComboBox>>,
    pub inspector_search: Option<Handle<SearchBox>>,
    pub inspector_pages: Option<Handle<PageControl>>,
    /// The properties grid.
    pub inspector: Option<Handle<PropertyGrid>>,
    /// The events grid.
    pub events: Option<Handle<PropertyGrid>>,
    pub editor_pages: Option<Handle<PageControl>>,
    /// The editor groups beside and under the first one (`editor_pages`): made when needed, gone
    /// when empty (`groups.rs`).
    pub groups: groups::EditorGroups,
    pub design_page: Option<Handle<TabSheet>>,
    pub rfm_page: Option<Handle<TabSheet>>,
    pub rfm_memo: Option<Handle<ccl::extra::CodeEdit>>,
    pub host: Option<Handle<DesignHost>>,
    pub design_scroll: Option<Handle<ScrollBox>>,
    pub designer_popup: Option<ComponentId>,
    pub popup_verbs: Option<Vec<String>>,
    pub status: Option<Handle<StatusBar>>,
    /// The Debug / Release choice at the right of the status bar.
    pub build_config: Option<Handle<ComboBox>>,
    pub surface: Option<Handle<DesignSurface>>,
    pub design_root: Option<ComponentId>,
    pub open_dialog: Option<Handle<OpenDialog>>,
    pub save_dialog: Option<Handle<SaveDialog>>,
    pub color_dialog: Option<Handle<ColorDialog>>,
    pub tree_images: HashMap<String, i32>,
    pub tree_ids: Vec<ComponentId>,
    /// The Properties grid's Bind..., Edit Binding... and Remove Binding.
    pub binding_menu: Option<(ComponentId, ComponentId, ComponentId)>,
    /// The grids' "All Properties" / "Modified Only" / pin items: (events grid, mode, item).
    pub inspector_menu_items: Vec<(bool, u8, ComponentId)>,
    pub toggles: Vec<(IdeCommand, ComponentId)>,
    /// Every menu command: its name, menu item and default key.
    pub commands: Vec<keymap::CommandInfo>,
    /// The tool bar's buttons and their hints (without the key).
    pub tool_buttons: Vec<(IdeCommand, ComponentId, String)>,
    pub menu_toggles: Vec<(IdeCommand, ComponentId)>,
    /// Edit > Lock Controls is on.
    pub controls_locked: bool,
    handler_code: Vec<HandlerCode>,
    pub rfm_shown: Option<String>,
    pub clipboard: Option<String>,
    pub rows: Vec<InspectorRow>,
    /// Modification time of the open `.rfm` when it was last read or
    /// written, to notice edits made in another editor.
    pub file_stamp: Option<std::time::SystemTime>,
    pub last_watch: Option<std::time::Instant>,
    pub show_events: bool,
    pub palette_classes: Vec<String>,
    /// Whether the palette shows a data module's choice (non-visual
    /// components only); `None` before the first refresh.
    pub palette_for_data_module: Option<bool>,
    pub last_message: String,
    /// The notification history (the last 200 status messages; see `notifications.rs`).
    pub notifications: notifications::Log,
    /// The bottom pane under the designer (Messages, Output), its pages
    /// and splitter.
    pub messages_pane: Option<Handle<Panel>>,
    pub bottom_pages: Option<Handle<PageControl>>,
    pub messages_page: Option<ComponentId>,
    pub output_page: Option<ComponentId>,
    /// Build progress and compiler messages.
    pub messages: Option<Handle<ListBox>>,
    /// The running program's output.
    pub output: Option<Handle<ListBox>>,
    pub messages_splitter: Option<ComponentId>,
    /// The compiler message of each Messages row (`None`: a status line).
    pub build_messages: Vec<Option<super::codegen::BuildMessage>>,
    /// A build is running on a worker thread.
    pub building: bool,
    pub build_job: Option<super::build::Job>,
    pub run_job: Option<super::build::Job>,
    /// Run the program when the running build succeeds.
    pub run_after_build: bool,
    pub build_dir: Option<std::path::PathBuf>,
    /// The program building it (`cargo`).
    pub build_tool: &'static str,
    /// Code files open in editor tabs.
    pub docs: Vec<OpenDoc>,
    /// Tests and tools: `Some(true)` makes every folder count as trusted, `Some(false)` enforces
    /// trust; `None`: the default (`features/trust.rs`).  Kept here, not in the trust
    /// feature, so the answer is the same while that feature runs (TRUST-25).
    pub(crate) trust_all: Option<bool>,
    /// The folder of the Projects tree and of the language server.
    pub project_root: Option<std::path::PathBuf>,
    /// The roots of the window (docs/multi-root-design.md): `project_root` is the active one.  One implicit root
    /// while a single project is open; kept in step by `Ide::sync_single_workspace`.
    pub workspace: super::roots::Workspace,
    /// The root a tool call acts on (its `root` argument) while it runs; none: the active root.
    pub tool_root: Option<std::path::PathBuf>,
    /// The project being made joins the workspace as another root instead of replacing it.
    pub new_project_as_root: bool,
    /// The last session is being restored: no question is asked (which form to design is the first one).
    pub restoring_session: bool,
    pub explorer: Option<Handle<TreeView>>,
    /// What the Projects pane says with no project open (Open Folder, New Project, Recent).
    pub explorer_empty: Option<Handle<Panel>>,
    pub explorer_entries: Vec<super::workspace::TreeEntry>,
    /// Image index of every `ccl::filekind::FileKind` (by discriminant).
    pub explorer_images: Vec<i32>,
    /// The image list `explorer_images` index into (the tabs and lists show file icons from it).
    pub file_icons: Option<ComponentId>,
    pub nav_back: Vec<(std::path::PathBuf, ccl::extra::TextPos)>,
    pub nav_forward: Vec<(std::path::PathBuf, ccl::extra::TextPos)>,
    /// The language server's errors and warnings for the whole project.
    pub problems: Option<Handle<ListBox>>,
    pub problems_page: Option<ComponentId>,
    /// Find in Files (and reference) results, and where each row leads.
    pub search_results: Option<Handle<ListBox>>,
    pub search_page: Option<ComponentId>,
    pub search_targets: Vec<Option<(std::path::PathBuf, ccl::extra::TextPos)>>,
    pub last_search: String,
    pub last_find_options: super::workspace::FindOptions,
    /// The commands of the menus, for the command palette.
    pub palette_commands: Vec<(String, IdeCommand)>,
    /// CCL's command palette that lists them.
    pub command_palette: Option<ComponentId>,
    /// The Projects folder was chosen with File > Open Folder (so it does
    /// not follow the form).
    pub folder_opened: bool,
    /// The language server session being handled: the project
    /// language's (rust-analyzer for a Cargo project), or another
    /// language's while one of its files is handled.
    pub lsp: lsp::LspState,
    /// The borrow visualization's state (the explainer's stories, the ownership view's job and cache).
    pub borrow: borrowviz::BorrowVizState,
    /// The other languages' sessions, one per language (Python's, ...),
    /// each swapped in as `lsp` while one of its files is handled.
    pub lsp_parked: Vec<lsp::LspState>,
    /// rust-analyzer is paused for this session (not started, and not started on project open).
    pub analyzer_paused: bool,
    /// Format on save does not wait for a loading server until then (LSPDBG-04).
    pub format_wait_failed_until: Option<std::time::Instant>,
    /// A delayed automatic start: the project folder and when it is due.
    pub analyzer_due: Option<(std::path::PathBuf, std::time::Instant)>,
    /// The status bar panel the first language server session reports in
    /// (each session has its own after the feature panels, so no feature's
    /// status text and a server's share a panel).
    pub lsp_panel_base: usize,
    /// Where each Problems row leads.
    pub problem_targets: Vec<Option<(std::path::PathBuf, ccl::extra::TextPos)>>,
    /// crates.io lookups for `Cargo.toml` completion.
    pub crates: crates::CratesState,
    pub find_bar: find::FindBar,
    pub settings: settings::Settings,
    pub settings_file: Option<std::path::PathBuf>,
    /// The settings file existed but could not be read at start: it is never written (TRUST-09).
    pub settings_read_failed: bool,
    /// File > Reopen (its items are the recent projects).
    pub reopen_menu: Option<ComponentId>,
    /// The data package's library as loaded: the file and when it was
    /// built (a rebuild that changes it is loaded again).
    pub data_engines: Option<(std::path::PathBuf, std::time::SystemTime)>,
    pub package_builds: crate::designer::packages::BuildOwner,
    /// The running build said there is no Rust toolchain to build with.
    pub toolchain_missing: bool,
    /// The scratch project the unsaved form was put in to run.
    pub scratch_project: Option<std::path::PathBuf>,
    /// When New Items made the scratch project (`None`: a form put there
    /// to run, which is always unsaved work).
    pub scratch_made: Option<std::time::SystemTime>,
    /// The shutdown sequence has run (File > Exit and the window's close button share it).
    shut_down: bool,
    /// File > Close Project left the IDE without a form to design.
    pub form_closed: bool,
    /// The status bar tint: a debug session, a remote session.
    pub status_tint_debug: bool,
    /// Messages and Output: 'Nothing yet' while the list is empty (list, its empty state).
    pub list_empty: Vec<(Handle<ListBox>, Handle<ccl::emptystate::EmptyState>)>,
    pub status_tint_remote: bool,
    /// What shows in the editor area while it has no tab (no form, no file), and in the Structure
    /// pane while no form is open: a plain label, never rows or pages of a form.
    pub empty_editor: Option<Handle<ccl::emptystate::EmptyState>>,
    pub empty_structure: Option<Handle<ccl::emptystate::EmptyState>>,
    /// View > Form Designer > Show Code Beside Designer: the form's unit opens in a group beside the designer.
    pub code_beside: bool,
    /// Where the session had the Design and form-text pages (group numbers), applied when a form opens.
    pub pending_designer: Option<(usize, usize)>,
    /// The AI Assistant: its settings, conversation and pane.
    pub assistant: assistant_ui::AssistantState,
    /// Tools waiting for the running build to end.
    pub build_waiters: Vec<tools::ToolReply>,
    /// The Projects tree's file operations, for its Undo and Redo.
    pub project_undo: Vec<project_tree::FileOp>,
    pub project_redo: Vec<project_tree::FileOp>,
    /// Code tabs whose unsaved edits the user gave up in the project-switch question: they close
    /// when the switch really happens, and stay as they are if it does not (SHELL-10).
    pub discard_on_switch: Vec<std::path::PathBuf>,
    /// The UML views: the code model and the diagram tabs.
    pub uml: uml_ui::UmlState,
    /// The Bindings Designer's tab, when open.
    pub bindings_designer: Option<bindings_ui::BindingsTab>,
    /// The Data Diagram's tab, when open.
    pub data_diagram: Option<erd_ui::ErdTab>,
    /// Data diagram files of data modules not saved yet, by root.
    pub erd_unsaved: HashMap<ComponentId, crate::designer::dbmodule::ErdFile>,
    /// The table dataset picked last (a query dropped on a data module
    /// starts from it).
    pub last_table_pick: Option<String>,
    /// The features (`features.rs`) and what they added.
    pub features: features::FeatureHost,
    /// The tool windows and the edit and debug layouts (`layout.rs`).
    pub layout: layout::Layout,
    /// The key profiles and the editors' key map (`keymap.rs`).
    pub keys: keymap::KeyState,
    /// The project folder watched for changes made outside the IDE
    /// (`disk_watch.rs`).
    pub disk: disk_watch::DiskWatch,
    /// VS Code beside the IDE (`vscode_ui.rs`).
    pub vscode: vscode_ui::VsCodeState,
}

ccl::impl_component!(Ide, class = "Ide", form = form);
ccl::published! { impl Ide { @base form; } }
impl Control for Ide {}
impl FormControl for Ide {
    /// Closing the IDE window offers to save the form first.
    fn close_query(&mut self, app: &mut App, args: &mut ccl::messages::CloseQueryArgs) {
        args.can_close = self.confirm_discard(app) && self.confirm_close_docs(app);
        if args.can_close {
            self.shutdown(app);
        }
    }

    /// Files and folders dragged from the desktop onto the window open (`drop_ui.rs`).
    fn drop_files(&mut self, app: &mut App, args: &mut ccl::appevents::DropFilesArgs) {
        self.handle_drop(app, &args.files, args.pos);
    }
}

/// A header strip above a pane ("Structure", "Object Inspector", ...).
pub fn header(
    app: &mut App,
    owner: ComponentId,
    parent: ComponentId,
    caption: &str,
    top: i32,
) -> Handle<Panel> {
    let h = app.create_control::<Panel>(Some(owner), parent);
    let p = ui_mut::<Panel>(app, h);
    p.set_caption(caption);
    p.alignment = Alignment::LeftJustify;
    p.bevel_outer = BevelKind::None;
    p.border_width = 4;
    p.ctl.set_bounds(0, top, 200, 22);
    p.ctl.set_align(Align::Top);
    p.ctl.set_font(Font::default().with_style(FontStyle::Bold));
    // One flat header style for every tool window: the panel color, a bold title, a hairline below
    // (no colored bar); the density sets its height (`features::appearance`).
    p.ctl.set_color(Color::BTN_FACE);
    p.ctl
        .set_height(ccl::styles::tokens::current().metrics.panel_header_height);
    let line = app.create_control::<Panel>(Some(owner), h.id());
    {
        let l = ui_mut::<Panel>(app, line);
        l.bevel_outer = BevelKind::None;
        l.ctl.set_align(Align::Bottom);
        l.ctl.set_height(1);
        // The border color of the style (a system color: it follows theme switches by itself).
        l.ctl.set_color(Color::System(SystemColor::BtnShadow));
    }
    features::appearance::register_pane_header(h.id(), line.id());
    h
}

/// A compiler message as Delphi's Messages window words it:
/// `[rustc Error] unit1.rs(12,5): E0425 cannot find value ...`.
/// [`delphi_message`] labeled with the build tool: the program of the language's toolchain
/// (`Ide::build_tool`), so every row of a Haskell build reads `[ghc Warning]`, cabal's own lines
/// too, and a Nim build `[nimble ...]`; Rust builds (cargo, rustup, Android) and unnamed tools keep
/// `[rustc ...]`.
pub fn tool_message(m: &super::codegen::BuildMessage, build_tool: &str) -> String {
    let text = delphi_message(m);
    match build_tool {
        t if t.is_empty()
            || t.contains(' ')
            || t.starts_with("build-")
            || matches!(t, "cargo" | "rustup") =>
        {
            text
        }
        t => text.replacen("[rustc ", &format!("[{t} "), 1),
    }
}

pub fn delphi_message(m: &super::codegen::BuildMessage) -> String {
    let (kind, code) = match m.level.split_once('[') {
        Some((k, c)) => (k, format!("{} ", c.trim_end_matches(']'))),
        None => (m.level.as_str(), String::new()),
    };
    let mut kind = kind.to_string();
    if let Some(c) = kind.get_mut(..1) {
        c.make_ascii_uppercase();
    }
    match &m.file {
        Some(p) => format!(
            "[rustc {kind}] {}({},{}): {code}{}",
            p.file_name()
                .map(|n| n.to_string_lossy())
                .unwrap_or_default(),
            m.line,
            m.column,
            m.text
        ),
        None => format!("[rustc {kind}] {code}{}", m.text),
    }
}

/// The design host fills the scroll box's viewport, and is larger only
/// where the designed form (plus a margin) is.  The viewport depends on
/// the bars, which depend on the host: a few rounds settle it.
pub fn fit_host(
    app: &mut App,
    sb: &mut ScrollBox,
    host: impl Into<ComponentId>,
    root: ComponentId,
) {
    let host = host.into();
    let Some(rb) = app.control(root).map(|c| c.ctl().bounds()) else {
        return;
    };
    for _ in 0..3 {
        let vp = sb.viewport();
        let want = Size::new(vp.cx.max(rb.right + 48), vp.cy.max(rb.bottom + 48));
        match app.control_mut(host) {
            Some(c) if c.ctl().size() != want => c.ctl_mut().set_size(want.cx, want.cy),
            _ => return,
        }
        sb.update_range(app);
    }
}

impl Component for Ide {
    fn wants_idle(&self) -> bool {
        true
    }
    /// Takes in the changes made outside the IDE (the folder watch's, and
    /// once a second a look at the open files and the form for those it
    /// misses).
    fn idle(&mut self, app: &mut App) {
        crate::perf::heartbeat();
        self.fit_design_host(app);
        self.lsp_idle(app);
        self.features_form_idle(app);
        self.features_idle(app);
        self.session_blocker_idle(app);
        for (lb, e) in self.list_empty.clone() {
            let empty = app.get::<ListBox>(lb).is_some_and(|l| l.count() == 0);
            if let Some(c) = app.get_mut::<ccl::emptystate::EmptyState>(e)
                && c.ctl.visible() != empty
            {
                c.ctl.set_visible(empty);
            }
        }
        self.assistant_hold_idle(app);
        self.keys_idle(app);
        self.take_disk_batches(app);
        self.live_data_idle(app);
        let now = std::time::Instant::now();
        if self
            .last_watch
            .is_some_and(|t| now.duration_since(t) < std::time::Duration::from_millis(1000))
        {
            return;
        }
        self.last_watch = Some(now);
        self.watch_docs(app);
        self.check_form_on_disk(app);
    }
    fn after_construction(&mut self, app: &mut App) {
        self.build_ui(app);
        session_end::install(app, self.component_id());
    }
}

impl Ide {
    /// Creates the IDE window, optionally loading an `.rfm`.
    pub fn open(app: &mut App, path: Option<&str>) -> Handle<Ide> {
        // The designer's editors (in the core) run commands and place options pages through these.
        super::iconbar::set_dispatch(|app, ide, cmd| {
            app.with_taken_as::<Ide, _>(ide, |app, i| {
                i.execute(app, IdeCommand::Ext(features::ExtCommand(cmd)))
            });
        });
        crate::a11y::scale::set_relayout_hook(options_layout::relayout_page);
        // Data modules are designed on a form-like stand-in.
        super::datamodule::register_design_classes(&mut app.classes);
        // The trash of instances that crashed goes (their undo stacks are gone).
        project_tree::sweep_old_trash_soon();
        let h = app.create_form::<Ide>();
        app.with_taken_as::<Ide, _>(h, |app, ide| ide.apply_live_data(app));
        if let Some(p) = path {
            app.with_taken_as::<Ide, _>(h, |app, ide| ide.load(app, p));
        }
        h
    }

    pub fn me(&self) -> ComponentId {
        self.form.ctl.base.id()
    }

    pub fn with_surface<R>(
        &self,
        app: &mut App,
        f: impl FnOnce(&mut App, &mut DesignSurface) -> R,
    ) -> Option<R> {
        let s = self.surface?;
        app.with_taken_as::<DesignSurface, _>(s, f)
    }

    /// Shows `text` in the status bar's message panel (and records it in the notification history).
    pub fn set_status(&mut self, app: &mut App, text: impl Into<String>) {
        // The language's text (l10n), announced to screen readers (a11y).
        let text: String = text.into();
        let text = crate::l10n::tr_status(&text);
        let severity = notifications::Severity::classify(&text);
        self.record_notification(app, severity, "IDE", &text, None);
        self.show_status(app, text);
    }

    /// [`Ide::set_status`] with the severity, the source feature and an action (a button in the
    /// Notifications window: "Open log", "Retry") given.
    pub fn set_status_as(
        &mut self,
        app: &mut App,
        severity: notifications::Severity,
        source: &str,
        action: Option<notifications::Action>,
        text: impl Into<String>,
    ) {
        let text: String = text.into();
        let text = crate::l10n::tr_status(&text);
        self.record_notification(app, severity, source, &text, action);
        self.show_status(app, text);
    }

    fn show_status(&mut self, app: &mut App, text: String) {
        self.last_message = text.clone();
        if let Some(s) = self.status.and_then(|s| app.get_mut::<StatusBar>(s))
            && let Some(i) = s.panel_by_id("message")
        {
            s.set_panel_text(i, text.clone());
        }
        crate::a11y::announce(app, self.status, &text);
        // Every job start and end reports through the status line: keep Stop in step.
        self.sync_stop_command(app);
    }

    /// Whether a build or a program is running, which Run > Program Reset (and the Stop tool
    /// button) can stop.
    pub fn job_active(&self) -> bool {
        self.building || self.build_job.is_some() || self.run_job.is_some()
    }

    /// Enables Program Reset's menu item and Stop button only while there is something to stop.
    pub fn sync_stop_command(&mut self, app: &mut App) {
        let on = self.job_active();
        self.set_command_enabled(app, IdeCommand::ProgramReset, on);
    }

    /// The palette item under the pointer says what the component is in the status bar (`None`:
    /// the pointer left, the last message comes back).  The message itself is kept.
    pub fn palette_tip(&mut self, app: &mut App, tip: Option<String>) {
        let text = tip.unwrap_or_else(|| self.last_message.clone());
        if let Some(s) = self.status.and_then(|s| app.get_mut::<StatusBar>(s))
            && let Some(i) = s.panel_by_id("message")
        {
            s.set_panel_text(i, text);
        }
    }

    /// Shows a fault the IDE survived (or a crash of an earlier run) in the
    /// status bar and the Messages pane, without a dialog.
    pub fn report_fault(&mut self, app: &mut App, text: String) {
        self.set_status_as(
            app,
            notifications::Severity::Error,
            "IDE",
            Some(notifications::Action::open_pane(
                "Open Messages",
                "messages",
            )),
            text.clone(),
        );
        self.build_messages.push(None);
        if let Some(lb) = self.messages {
            app[lb].items_mut().add(text);
            app.with_taken_as::<ListBox, _>(lb, |app, l| l.scroll_to_end(app));
        }
    }

    /// Reports faults from now on: a panic the message loop recovered from
    /// (`OnException`, with the report the panic hook wrote) and, once, the
    /// crash report an earlier run left behind (`earlier`).
    pub fn watch_faults(&mut self, app: &mut App, earlier: Option<std::path::PathBuf>) {
        let me: Handle<Ide> = self.me().typed();
        app.on_exception.add(move |app, e| {
            let report = ccl::lifecycle::last_crash_report()
                .map(|p| format!(" (report: {})", p.display()))
                .unwrap_or_default();
            let text = format!("{}{report}", e.message);
            if app
                .with_taken_as::<Ide, _>(me, |app, ide| ide.report_fault(app, text.clone()))
                .is_none()
            {
                eprintln!("{text}");
            }
        });
        if let Some(p) = earlier {
            self.report_fault(
                app,
                format!(
                    "Final Forge closed unexpectedly last time. The crash report is {}. The .dmp file next to it holds parts of the program's memory and may include passwords or keys you typed: review it before sharing.",
                    p.display()
                ),
            );
        }
        // What the first start under the new name did (settings copied, an old variable in use).
        for text in forge_core::brand::take_startup_notes() {
            self.add_message(app, text, None);
        }
    }

    /// File > Save All (Shift+Ctrl+S), as in Delphi: the code tabs, the
    /// form, its code file (a stub for every handler the form names) and
    /// the project.  A form that is not in a project yet is offered one
    /// (Cargo.toml and src/main.rs, in a folder you pick).
    pub fn save_all(&mut self, app: &mut App) {
        self.save_all_checked(app);
    }

    fn save_all_checked(&mut self, app: &mut App) -> bool {
        if !self.save_modified_docs(app) || !self.apply_rfm_text(app) {
            return false;
        }
        if self.form_closed {
            return true;
        }
        if self.in_scratch_project(app) {
            return self.save_scratch_project(app);
        }
        let current = self
            .with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten();
        let in_project = current
            .as_deref()
            .and_then(|p| crate::lang::form_project(std::path::Path::new(p)));
        if in_project.is_none() {
            let r = app.message_dlg(
                "Final Forge",
                "The form is not in a project yet.\n\nSave a project for it too? You pick a folder; it gets Cargo.toml, src/main.rs, the form and its unit, so F9 can build and run it.\n\nNo saves just the form and its unit.",
                MsgDlgType::Confirmation,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No, MsgDlgBtn::Cancel]),
            );
            match r {
                // A canceled folder choice still saves the form below.
                ModalResult::Yes => self.new_project(app),
                ModalResult::No => {}
                _ => return false,
            }
        }
        let current = self
            .with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten();
        let rfm = match current {
            Some(p) => {
                if !self.save(app, &p) {
                    return false;
                }
                p
            }
            None => match self.ensure_saved(app) {
                Some(p) => p,
                None => return false,
            },
        };
        let rfm_path = std::path::PathBuf::from(&rfm);
        let units = crate::lang::form_units_for(&rfm_path);
        let unit = units.unit_path(&rfm_path);
        let form = self
            .design_root
            .and_then(|r| app.get_dyn(r))
            .map(|c| c.name().to_string())
            .unwrap_or_default();
        let handlers = self.form_handlers(app);
        let mut saved = vec![rfm_path.clone()];
        if !handlers.is_empty() || unit.exists() {
            if !self.flush_doc(app, &unit) {
                self.set_status(
                    app,
                    format!(
                        "Saved {rfm}, but {} has unsaved changes that could not be saved.",
                        unit.display()
                    ),
                );
                return false;
            }
            if !self.sync_form_struct(app, &unit) {
                return false;
            }
            if let Err(e) = units.sync_handlers(&unit, &form, &handlers) {
                self.set_status(
                    app,
                    format!("Saved {rfm}, but could not update {}: {e}", unit.display()),
                );
                return false;
            }
            self.reload_doc(app, &unit);
            saved.push(unit.clone());
        }
        // The data modules the form uses are linked into the program too.
        let Some(modules) = self.uses_sync_modules(app, &rfm_path) else {
            return false;
        };
        saved.extend(modules);
        if let Some((dir, _)) = crate::lang::form_project(&rfm_path) {
            match units.ensure_project_files(&dir, &rfm_path, &form) {
                Ok(files) => {
                    for f in files {
                        if !saved.contains(&f) {
                            saved.push(f);
                        }
                    }
                }
                Err(e) => {
                    self.set_status(
                        app,
                        format!(
                            "Saved the form, but could not write the project in {}: {e}",
                            dir.display()
                        ),
                    );
                    return false;
                }
            }
            self.sync_project_root(app);
            self.refresh_explorer(app);
            let names: Vec<String> = saved
                .iter()
                .map(|f| super::workspace::relative(&dir, f))
                .collect();
            self.refresh_project_components(app);
            self.set_status(
                app,
                format!(
                    "Saved project {}: {}.",
                    super::codegen::package_name(&dir),
                    names.join(", ")
                ),
            );
        } else {
            let names: Vec<String> = saved.iter().map(|f| f.display().to_string()).collect();
            self.set_status(app, format!("Saved {} (no project).", names.join(" and ")));
        }
        true
    }

    pub fn clear_palette(&mut self, app: &mut App) {
        if let Some(p) = self
            .palette
            .and_then(|p| app.get_mut::<ComponentPalette>(p))
        {
            p.set_selected(None);
        }
        if let Some(s) = self.surface.and_then(|s| app.get_mut::<DesignSurface>(s)) {
            s.designer.pending_class = None;
        }
    }

    /// File > Revert: the active code tab, or the form, back to the file.
    pub fn revert(&mut self, app: &mut App) {
        let ask = |app: &mut App, name: &str| {
            app.message_dlg(
                "Final Forge",
                &format!("Discard the changes to {name} and reload it from disk?"),
                MsgDlgType::Confirmation,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
            ) == ModalResult::Yes
        };
        if let Some(i) = self.active_doc(app) {
            let name = self.docs[i].name();
            if app[self.docs[i].editor].modified() && !ask(app, &name) {
                return;
            }
            let path = self.docs[i].path.clone();
            if self.reload_doc(app, &path) {
                self.set_status(app, format!("Reverted {name}."));
            } else {
                self.set_status(
                    app,
                    format!("Could not read {}; nothing was reloaded.", path.display()),
                );
            }
            return;
        }
        let Some((file, modified)) = self.with_surface(app, |_, s| {
            (s.designer.file_name.clone(), s.designer.modified)
        }) else {
            return;
        };
        let Some(file) = file else {
            self.set_status(
                app,
                "The form has not been saved yet: there is nothing to revert to.",
            );
            return;
        };
        if modified && !ask(app, &file) {
            return;
        }
        if self.load(app, &file) {
            self.set_status(app, format!("Reverted {file}."));
        }
    }

    /// Run > Parameters: the arguments Run passes to the program.
    pub fn run_parameters(&mut self, app: &mut App) {
        let current = self.settings.run_parameters.clone();
        if let Some(p) = input_dialog(
            app,
            "Run Parameters",
            "Command-line arguments for the program (quote ones with spaces):",
            &current,
        ) {
            self.settings.run_parameters = p.trim().to_string();
            self.save_settings(app);
        }
    }

    /// Opens the form's code file (`unit1.rs` next to `unit1.rfm`) in a
    /// code tab, first adding the handler `(method, event)` if given and
    /// putting the caret in it (Delphi's double click on an event).
    pub fn open_code(
        &mut self,
        app: &mut App,
        handler: Option<(String, String, &'static str, String)>,
    ) {
        let Some(rfm) = self.ensure_saved(app) else {
            let note = handler
                .map(|(m, e, _, _)| format!("{e} = {m}. "))
                .unwrap_or_default();
            self.set_status(
                app,
                format!("{note}The form has to be saved to get a code file."),
            );
            return;
        };
        let units = crate::lang::form_units_for(std::path::Path::new(&rfm));
        let code = units.unit_path(std::path::Path::new(&rfm));
        let form = self
            .design_root
            .and_then(|r| app.get_dyn(r))
            .map(|c| c.name().to_string())
            .unwrap_or_default();
        if !self.flush_doc(app, &code) {
            self.set_status(
                app,
                format!(
                    "{} has unsaved changes that could not be saved; nothing was changed in it.",
                    code.display()
                ),
            );
            return;
        }
        if !self.sync_form_struct(app, &code) {
            return;
        }
        let line = match &handler {
            Some((method, event, args, sender)) => {
                match units.add_handler(&code, &form, method, event, args, sender) {
                    Ok(l) => Some(l),
                    Err(e) => {
                        self.set_status(app, format!("Could not write {}: {e}", code.display()));
                        return;
                    }
                }
            }
            None => {
                if !code.exists()
                    && let Err(e) = std::fs::write(&code, units.new_unit(&form, &rfm))
                {
                    self.set_status(app, format!("Could not write {}: {e}", code.display()));
                    return;
                }
                None
            }
        };
        self.reload_doc(app, &code);
        if !self.open_file(app, &code, None) {
            return;
        }
        if let Some(i) = self.doc_index(&code) {
            self.place_code_beside(app, i);
        }
        // The caret goes into the handler's body (the line `ensure_handler`
        // reports), at its indentation.
        if let (Some(l), Some(i)) = (line, self.doc_index(&code)) {
            // `ensure_handler` counts lines from 1.
            let l = l.saturating_sub(1);
            let editor = self.docs[i].editor;
            let text = app[editor].line_text(l);
            let indent = text.chars().take_while(|c| *c == ' ').count();
            let from = self.current_location(app);
            app[editor].goto(ccl::extra::TextPos::new(l, indent));
            if let Some(f) = from {
                self.push_location(f);
            }
        }
        if let Some((m, _, _, _)) = handler {
            self.set_status(app, format!("{m} in {}.", code.display()));
        }
    }

    /// Double click on a component in the designer: its default event.
    pub fn default_event(&mut self, app: &mut App) {
        let Some(target) = self.inspected(app) else {
            return;
        };
        if app.get::<MainMenu>(target).is_some() || app.get::<PopupMenu>(target).is_some() {
            self.run_verb(app, &super::Verb::MenuDesigner);
            return;
        }
        if app.get::<ImageList>(target).is_some() {
            self.run_verb(app, &super::Verb::ImageListEditor);
            return;
        }
        if super::items_editor::handles(app, target) {
            self.run_verb(app, &super::Verb::EditStrings("Items".into()));
            return;
        }
        if app.get::<ToolBar>(target).is_some() {
            self.run_verb(app, &super::Verb::ToolbarEditor);
            return;
        }
        if let Some(v) = super::editors2::default_verb(app, target) {
            self.run_verb(app, &super::Verb::Ext(v));
            return;
        }
        if app.get::<ccl::actnlist::ActionList>(target).is_some() {
            self.run_verb(app, &super::Verb::ActionListEditor);
            return;
        }
        if super::fields_editor::is_data_set(app, target) {
            self.run_verb(app, &super::Verb::FieldsEditor);
            return;
        }
        if super::fields_editor::is_db_grid(app, target) {
            self.run_verb(app, &super::Verb::ColumnsEditor);
            return;
        }
        if let Some(v) = super::data_editors::default_verb(app, target) {
            self.run_verb(app, &super::Verb::Data(v));
            return;
        }
        let rows = inspector::rows(app, target, true);
        let class = app
            .get_dyn(target)
            .map(|c| c.class_name().to_string())
            .unwrap_or_default();
        let preferred = super::palette::default_event(&class).unwrap_or("OnClick");
        let Some(row) = rows
            .iter()
            .find(|r| r.name == preferred)
            .or_else(|| rows.iter().find(|r| r.name == "OnClick"))
            .or_else(|| rows.first())
            .cloned()
        else {
            return;
        };
        self.set_events_mode(app, true);
        if let Some(g) = self.events {
            let path = row.name.clone();
            app.with_taken_as::<PropertyGrid, _>(g, |app, pg| pg.select_key(app.metrics(), &path));
        }
        self.create_event_handler(app, &row.name);
    }

    pub fn editor_page_changed(&mut self, app: &mut App) {
        self.update_group_accents(app);
        self.sync_empty_states(app);
        // The groups that hold code tabs only (neither the first nor the designer's): no designer or
        // text pages to look after.
        let cur = self.active_group(app);
        if self.group_count() > 1
            && cur != self.editor_pages
            && cur != self.design_group(app)
            && cur != self.rfm_group(app)
        {
            if let Some(i) = self.active_doc(app) {
                let editor = self.docs[i].editor;
                app.set_focus(editor.id());
                let path = self.docs[i].path.display().to_string();
                self.set_status(app, path);
                self.update_code_status(app);
            }
            self.features_active_changed(app);
            return;
        }
        let active = cur
            .and_then(|p| app.get::<PageControl>(p))
            .and_then(|p| p.active_page());
        if active != self.rfm_page.map(|p| p.id())
            && (self.uml_page_activated(app)
                || self.bindings_page_activated(app)
                || self.data_diagram_page_activated(app))
        {
            self.apply_rfm_text(app);
            self.features_active_changed(app);
            return;
        }
        if active == self.rfm_page.map(|p| p.id()) {
            self.features_form_sync(app, true);
            let text = self.features_form_text().unwrap_or_else(|| {
                self.with_surface(app, |app, s| s.snapshot(app))
                    .unwrap_or_default()
            });
            if let Some(m) = self
                .rfm_memo
                .and_then(|m| app.get_mut::<ccl::extra::CodeEdit>(m))
            {
                m.set_text(&text);
            }
            self.rfm_shown = Some(text);
        } else {
            self.apply_rfm_text(app);
            match self.active_doc(app) {
                Some(i) => {
                    let editor = self.docs[i].editor;
                    app.set_focus(editor.id());
                    let path = self.docs[i].path.display().to_string();
                    self.set_status(app, path);
                    self.update_code_status(app);
                }
                None => {
                    self.focus_designer(app);
                    self.refresh(app);
                }
            }
        }
        self.features_active_changed(app);
    }

    /// Brings the Design page forward.
    pub fn show_design_page(&mut self, app: &mut App) {
        let (Some(pc), Some(page)) = (self.design_group(app), self.design_page) else {
            return;
        };
        app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_page(app, Some(page.id())));
        self.activate_group_of(pc);
        self.editor_page_changed(app);
    }

    /// The sequence when the IDE ends: window place, layout, features, jobs (once; SHELL-22).
    pub fn shutdown(&mut self, app: &mut App) {
        if self.shut_down {
            return;
        }
        self.shut_down = true;
        self.remember_window_place();
        self.save_layout(app);
        self.feature_event(app, &IdeEvent::Shutdown);
        self.shutdown_jobs();
    }

    /// Stops the build, the running program and the language server.
    pub fn shutdown_jobs(&mut self) {
        self.package_builds = Default::default();
        // Chats still being written (MCP-23).
        if let Some(s) = &self.assistant.store {
            s.flush();
        }
        // What Delete took out of the project goes to the system's recycle bin.
        self.trash_to_system();
        if let Some(j) = self.build_job.take() {
            j.kill();
        }
        if let Some(j) = self.run_job.take() {
            j.kill();
        }
        self.lsp.shutdown();
        // The sessions of other languages and roots, too: their servers would outlive the IDE.
        for s in &mut self.lsp_parked {
            s.shutdown();
        }
    }

    /// Applies an edited `.rfm` text back to the designer.
    pub fn apply_rfm_text(&mut self, app: &mut App) -> bool {
        if let Some(ok) = self.features_form_apply_text(app) {
            return ok;
        }
        let Some(shown) = self.rfm_shown.take() else {
            return true;
        };
        let text = self
            .rfm_memo
            .and_then(|m| app.get::<ccl::extra::CodeEdit>(m))
            .map(|m| m.text())
            .unwrap_or_default();
        if text.trim() == shown.trim() {
            return true;
        }
        // `restore` puts the form back when the text does not load.
        let r = self.with_surface(app, |app, s| {
            s.checkpoint(app);
            let r = s.restore(app, &text).map(|_| ());
            if r.is_err() {
                s.drop_checkpoint();
            }
            r
        });
        match r {
            Some(Ok(())) => {
                self.set_status(app, "Applied the edited form text.");
                true
            }
            Some(Err(e)) => {
                // Keep the text, and go back to it so it can be fixed.
                self.rfm_shown = Some(shown);
                if let (Some(pages), Some(page)) = (self.rfm_group(app), self.rfm_page)
                    && let Some(pc) = app.get_mut::<PageControl>(pages)
                {
                    pc.set_active_page(Some(page.id()));
                }
                self.set_status(app, format!("The form text has an error: {e}"));
                false
            }
            None => {
                self.rfm_shown = Some(shown);
                false
            }
        }
    }

    /// Rebuilds the structure tree, the selector, the inspector, the status
    /// bar and the caption from the designer state.
    pub fn refresh(&mut self, app: &mut App) {
        let Some(root) = self.design_root.filter(|_| !self.form_closed) else {
            return;
        };
        self.handler_code_follow(app);
        self.features_form_sync(app, false);
        self.sync_palette_to_root(app, root);
        let selected = self
            .with_surface(app, |_, s| s.designer.selected())
            .flatten()
            .unwrap_or(root);
        if app
            .get_dyn(selected)
            .is_some_and(|c| c.as_data_set().is_some() && c.has_prop("TableName"))
        {
            self.last_table_pick = app.get_dyn(selected).map(|c| c.name().to_string());
        }
        let modified = self
            .with_surface(app, |_, s| s.designer.modified)
            .unwrap_or(false);
        let pending = self
            .with_surface(app, |_, s| s.designer.pending_class.clone())
            .flatten();
        // Structure.
        let tree = inspector::tree(app, root);
        self.tree_ids = tree.iter().map(|r| r.id).collect();
        // Components an inherited form inherits are marked, as Delphi does.
        let label = |r: &inspector::TreeRow| {
            if inspector::is_group_row(r) {
                r.name.clone()
            } else if let Some(l) = inspector::uses_label(r) {
                l
            } else if super::inherit::is_inherited(app, r.id) {
                format!("{}: {} [inherited]", r.name, r.class)
            } else {
                format!("{}: {}", r.name, r.class)
            }
        };
        let lines: Vec<String> = tree.iter().map(label).collect();
        if let Some(t) = self.structure.and_then(|s| app.get_mut::<TreeView>(s)) {
            let current: Vec<String> = t
                .items
                .iter_depth_first()
                .map(|(n, _)| t.items.get(n).map(|x| x.text.clone()).unwrap_or_default())
                .collect();
            let depths_now: Vec<usize> = t.items.iter_depth_first().map(|(_, d)| d).collect();
            let depths: Vec<usize> = tree.iter().map(|r| r.depth).collect();
            if current != lines || depths_now != depths {
                t.items.clear();
                let mut stack: Vec<NodeId> = Vec::new();
                for (i, r) in tree.iter().enumerate() {
                    stack.truncate(r.depth);
                    let n = t.items.add(stack.last().copied(), lines[i].clone());
                    if let Some(node) = t.items.get_mut(n) {
                        node.data = i as u64;
                        let class = if inspector::is_group_row(r) {
                            "binding".to_string()
                        } else if inspector::uses_label(r).is_some() {
                            "datamodule".to_string()
                        } else {
                            r.class.to_ascii_lowercase()
                        };
                        node.image_index =
                            self.tree_images.get(&class).copied().unwrap_or_else(|| {
                                self.tree_images.get("form").copied().unwrap_or(-1)
                            });
                    }
                    stack.push(n);
                }
                t.full_expand();
            }
            let idx = tree.iter().position(|r| r.id == selected);
            let node = idx.and_then(|i| t.items.find_data(i as u64));
            t.set_selected(node);
        }
        if let Some(s) = self.structure {
            app.with_taken_as::<TreeView, _>(s, |app, t| {
                if let Some(n) = t.selected() {
                    t.make_visible(app.metrics(), n);
                }
            });
        }
        // Component selector.
        if let Some(cb) = self.selector.and_then(|s| app.get_mut::<ComboBox>(s)) {
            let items: Vec<String> = tree
                .iter()
                .map(|r| {
                    if inspector::is_group_row(r) {
                        r.name.clone()
                    } else if let Some(l) = inspector::uses_label(r) {
                        l
                    } else {
                        format!("{}: {}", r.name, r.class)
                    }
                })
                .collect();
            if cb.items().as_slice() != items.as_slice() {
                cb.items_mut().set_from_vec(items);
            }
            let idx = tree
                .iter()
                .position(|r| r.id == selected)
                .map_or(-1, |i| i as i32);
            // New items leave the text alone: the blank Form1's row stayed in the box when the
            // opened form's root took the same index (the terminal widgetset paints the text).
            let shown = usize::try_from(idx)
                .ok()
                .and_then(|i| cb.items().get(i))
                .unwrap_or("");
            if cb.item_index() != idx || cb.text() != shown {
                cb.set_item_index(idx);
            }
        }
        // Inspector.
        self.rows = inspector::rows(app, selected, self.show_events);
        let sel = self
            .with_surface(app, |_, s| s.designer.selection().to_vec())
            .unwrap_or_else(|| vec![selected]);
        let unit = self
            .with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten()
            .map(|f| {
                crate::lang::form_units_for(std::path::Path::new(&f))
                    .unit_path(std::path::Path::new(&f))
            });
        for g in [self.inspector, self.events].into_iter().flatten() {
            let done = app.get::<PropertyGrid>(g).is_some();
            if done {
                let r = Some(root);
                let (sel, unit) = (sel.clone(), unit.clone());
                // Reading the app while the grid is mutably borrowed is not
                // possible; take it out for the update.
                app.with_taken_as::<PropertyGrid, _>(g, |app, pg| {
                    pg.owner_data =
                        unit.map(|u| std::rc::Rc::new(u) as std::rc::Rc<dyn std::any::Any>);
                    pg.set_targets(app, r, sel);
                });
            } else {
                let me = self.me();
                app.defer_until_back(g.id(), move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.refresh(app));
                });
            }
        }
        self.rebuild_designer_popup(app);
        // Palette pick follows the designer (it is cleared after a drop).
        if let Some(p) = self
            .palette
            .and_then(|p| app.get_mut::<ComponentPalette>(p))
            && p.selected().map(|s| s.to_string()) != pending
        {
            p.set_selected(pending);
        }
        // Status bar.
        let (pos, size) = match app.control(selected).map(|c| c.ctl().bounds()) {
            Some(b) => {
                // The form's own position, not where the designer draws it.
                let at = super::form_position(selected).unwrap_or(Point::new(b.left, b.top));
                (
                    format!("{}, {}", at.x, at.y),
                    format!("{} x {}", b.width(), b.height()),
                )
            }
            None => (String::new(), String::new()),
        };
        // A code tab has its own status (line, column, language).
        if self.active_doc(app).is_some() {
            self.update_code_status(app);
        } else if let Some(s) = self.status.and_then(|s| app.get_mut::<StatusBar>(s)) {
            s.set_panel_text(0, pos);
            s.set_panel_text(1, size);
            s.set_panel_text(2, if modified { "Modified" } else { "" });
        }
        // A code tab names itself (update_code_status): the form's name only for the designer.
        if self.active_doc(app).is_none() {
            let name = app
                .get_dyn(root)
                .map(|c| c.name().to_string())
                .unwrap_or_default();
            self.form.set_caption(format!(
                "Final Forge - {name}{}",
                if modified { " *" } else { "" }
            ));
        }
        // The Bindings Designer follows every change of the form.
        self.bindings_designer_refresh(app);
        self.data_diagram_refresh(app);
        app.sync();
    }

    /// The selected component's inspector rows (for tests and terminals).
    pub fn inspector_rows(&self) -> &[InspectorRow] {
        &self.rows
    }

    /// Text commands.  Returns the status message.
    pub fn command(&mut self, app: &mut App, line: &str) -> String {
        let line = line.trim();
        let (cmd, arg) = line
            .split_once(' ')
            .map_or((line, ""), |(c, a)| (c, a.trim()));
        let Some(root) = self.design_root else {
            return "No form is open.".to_string();
        };
        match cmd.to_ascii_lowercase().as_str() {
            "new" => {
                let mut it = arg.split_whitespace();
                let class = it.next().unwrap_or("Button").to_string();
                let x = it.next().and_then(|v| v.parse().ok()).unwrap_or(16);
                let y = it.next().and_then(|v| v.parse().ok()).unwrap_or(16);
                let r = self.with_surface(app, |app, s| (s.add_component(app, &class, Point::new(x, y)), s.designer.last_error.clone()));
                match r {
                    Some((Some(id), _)) => self.set_status(app, format!("Created {}.", app.debug_name(id))),
                    Some((None, Some(e))) => self.set_status(app, e),
                    _ => self.set_status(app, format!("Unknown class {class}.")),
                }
            }
            "select" => {
                let ids: Vec<ComponentId> = arg
                    .split(',')
                    .map(|n| n.trim())
                    .filter_map(|n| {
                        let is_root = n.eq_ignore_ascii_case("form") || app.get_dyn(root).is_some_and(|r| r.name().eq_ignore_ascii_case(n));
                        if is_root { Some(root) } else { app.find_component(root, n) }
                    })
                    .collect();
                if ids.is_empty() {
                    self.set_status(app, format!("No component named {arg}."));
                } else {
                    self.with_surface(app, |app, s| s.select(app, ids));
                }
            }
            "set" => {
                let (prop, value) = arg.split_once(' ').unwrap_or((arg, ""));
                let target = self.with_surface(app, |_, s| s.designer.selected()).flatten().unwrap_or(root);
                let r = self.with_surface(app, |app, s| s.set_property(app, target, prop, value)).unwrap_or(Ok(()));
                match r {
                    Ok(()) => {
                        self.set_status(app, format!("{prop} = {value}"));
                        self.live_data_edited(app, &[target], prop);
                    }
                    Err(e) => self.set_status(app, format!("{prop}: {e}")),
                }
            }
            "rename" => {
                let target = self.with_surface(app, |_, s| s.designer.selected()).flatten().unwrap_or(root);
                let old_name = app.get_dyn(target).map(|c| c.name().to_string()).unwrap_or_default();
                let r = self.with_surface(app, |app, s| s.rename(app, target, arg)).unwrap_or(Ok(()));
                match r {
                    Ok(()) => {
                        self.uses_note_rename(app, target, &old_name, arg);
                        self.set_status(app, format!("Renamed to {arg}."));
                    }
                    Err(e) => self.set_status(app, e),
                }
            }
            "move" => {
                let mut it = arg.split_whitespace().filter_map(|v| v.parse::<i32>().ok());
                let (dx, dy) = (it.next().unwrap_or(0), it.next().unwrap_or(0));
                self.with_surface(app, |app, s| s.move_selection(app, dx, dy));
                self.set_status(app, format!("Moved by {dx},{dy}."));
            }
            "size" => {
                let mut it = arg.split_whitespace().filter_map(|v| v.parse::<i32>().ok());
                let (w, h) = (it.next().unwrap_or(0), it.next().unwrap_or(0));
                let target = self.with_surface(app, |_, s| s.designer.selected()).flatten().unwrap_or(root);
                let b = app.control(target).map(|c| c.ctl().bounds()).unwrap_or_default();
                self.with_surface(app, |app, s| s.set_control_bounds(app, target, Rect::bounds(b.left, b.top, w, h)));
                self.set_status(app, format!("Resized to {w}x{h}."));
            }
            "anchor" => {
                // anchor <side> [Target [left|right|top|bottom|center]]
                let mut it = arg.split_whitespace();
                let side = match it.next().map(|s| s.to_ascii_lowercase()) {
                    Some(s) if s.contains("left") => Some(AnchorKind::Left),
                    Some(s) if s.contains("top") => Some(AnchorKind::Top),
                    Some(s) if s.contains("right") => Some(AnchorKind::Right),
                    Some(s) if s.contains("bottom") => Some(AnchorKind::Bottom),
                    _ => None,
                };
                let target = self.with_surface(app, |_, s| s.designer.selected()).flatten().unwrap_or(root);
                let Some(side) = side else {
                    self.set_status(app, "anchor left|top|right|bottom [Target [left|top|right|bottom|center]]");
                    return self.last_message.clone();
                };
                let r = match it.next() {
                    None => self.with_surface(app, |app, s| s.toggle_anchor(app, target, side)),
                    Some(tname) => {
                        let parent = app.control(target).and_then(|c| c.ctl().parent());
                        let t = if tname.eq_ignore_ascii_case("parent") { parent } else { app.find_component(root, tname).or_else(|| app.get_dyn(root).filter(|c| c.name().eq_ignore_ascii_case(tname)).map(|_| root)) };
                        let reference = match it.next().map(|s| s.to_ascii_lowercase()).as_deref() {
                            Some("right" | "bottom") => AnchorSideReference::Bottom,
                            Some("center") => AnchorSideReference::Center,
                            _ => AnchorSideReference::Top,
                        };
                        match t {
                            Some(t) => self.with_surface(app, |app, s| s.glue_anchor(app, target, side, t, reference)),
                            None => Some(Err(format!("No component named {tname}."))),
                        }
                    }
                };
                match r {
                    Some(Ok(())) => self.set_status(app, "Anchors updated."),
                    Some(Err(e)) => self.set_status(app, e),
                    None => {}
                }
            }
            // `bind Text DataSource1 Name [bmOneWay]`: a property of the
            // selection bound to a source's field or path.
            "bind" => {
                let mut it = arg.split_whitespace();
                let (prop, source) = (it.next().unwrap_or_default().to_string(), it.next().unwrap_or_default().to_string());
                let path = it.next().unwrap_or_default().to_string();
                let mode = it.next().unwrap_or_default().to_string();
                let target = self.with_surface(app, |_, s| s.designer.selected()).flatten().unwrap_or(root);
                let spec = super::bindings::BindSpec { source, path, mode, format: String::new() };
                let r = self.with_surface(app, |app, s| match super::bindings::binding_for(app, target, &prop) {
                    Some(b) => s.update_binding(app, b, &spec).map(|()| b),
                    None => s.add_binding(app, target, &prop, &spec),
                });
                match r {
                    Some(Ok(b)) => {
                        let d = super::bindings::describe(app, b);
                        self.set_status(app, format!("Bound: {d}."));
                    }
                    Some(Err(e)) => self.set_status(app, e),
                    None => {}
                }
            }
            "unbind" => {
                let target = self.with_surface(app, |_, s| s.designer.selected()).flatten().unwrap_or(root);
                match super::bindings::binding_for(app, target, arg) {
                    Some(b) => match self.with_surface(app, |app, s| s.remove_binding(app, b)) {
                        Some(Err(e)) => self.set_status(app, e),
                        _ => self.set_status(app, format!("{arg} is no longer bound.")),
                    },
                    None => self.set_status(app, format!("{arg} is not bound.")),
                }
            }
            "bindings" => {
                let lines: Vec<String> = super::bindings::overview(app, root).into_iter().map(|(_, l)| l).collect();
                println!("{}", lines.join("\n"));
                self.set_status(app, format!("{} binding(s).", lines.len()));
            }
            "delete" => self.execute(app, IdeCommand::Delete),
            "undo" => self.execute(app, IdeCommand::Undo),
            "redo" => self.execute(app, IdeCommand::Redo),
            "copy" => self.execute(app, IdeCommand::Copy),
            "cut" => self.execute(app, IdeCommand::Cut),
            "paste" => self.execute(app, IdeCommand::Paste),
            "front" => self.execute(app, IdeCommand::BringToFront),
            "back" => self.execute(app, IdeCommand::SendToBack),
            "run" => self.execute(app, IdeCommand::Run),
            "align" => {
                let c = match arg.to_ascii_lowercase().as_str() {
                    "lefts" => Some(AlignCommand::Lefts),
                    "tops" => Some(AlignCommand::Tops),
                    "rights" => Some(AlignCommand::Rights),
                    "bottoms" => Some(AlignCommand::Bottoms),
                    "hcenters" => Some(AlignCommand::HorizontalCenters),
                    "vcenters" => Some(AlignCommand::VerticalCenters),
                    "width" => Some(AlignCommand::SameWidth),
                    "height" => Some(AlignCommand::SameHeight),
                    _ => None,
                };
                match c {
                    Some(c) => {
                        self.with_surface(app, |app, s| s.align(app, c));
                        self.set_status(app, format!("Aligned {arg}."));
                    }
                    None => self.set_status(app, "align lefts|tops|rights|bottoms|hcenters|vcenters|width|height"),
                }
            }
            "saveall" => self.execute(app, IdeCommand::SaveAll),
            "save" => {
                if arg.is_empty() {
                    self.execute(app, IdeCommand::Save);
                } else {
                    self.save(app, arg);
                }
            }
            // A form loads in the designer; any other file opens as the File menu would open it.
            "open" if !rfm_edit::is_rfm(std::path::Path::new(arg)) => {
                self.open_file(app, std::path::Path::new(arg), None);
            }
            "open" => {
                if self.confirm_discard(app) {
                    self.load(app, arg);
                }
            }
            "palette" => {
                self.filter_palette(app, arg);
                self.set_status(app, format!("Palette filter '{arg}'."));
            }
            "code" => self.execute(app, IdeCommand::OpenCode),
            // `handler OnClick`: a double click on the event in the inspector.
            "handler" => self.create_event_handler(app, arg),
            "runapp" => self.execute(app, IdeCommand::RunApp),
            "events" => self.set_events_mode(app, true),
            "properties" => self.set_events_mode(app, false),
            "props" | "inspect" => {
                self.refresh(app);
                let text = inspector::print_rows(&self.rows);
                println!("{text}");
                self.set_status(app, format!("{} rows.", self.rows.len()));
            }
            "tree" => {
                let text: Vec<String> = inspector::tree(app, root).into_iter().map(|r| format!("{}{}: {}", "  ".repeat(r.depth), r.name, r.class)).collect();
                println!("{}", text.join("\n"));
                self.set_status(app, format!("{} components.", text.len()));
            }
            "rfm" => {
                let text = self.with_surface(app, |app, s| s.snapshot(app)).unwrap_or_default();
                println!("{text}");
                self.set_status(app, "Printed .rfm.");
            }
            // `window 1024 700`: the IDE window's size (screenshots, tests).
            "window" => {
                let mut it = arg.split_whitespace().filter_map(|v| v.parse::<i32>().ok());
                let (w, h) = (it.next().unwrap_or(1200).max(400), it.next().unwrap_or(760).max(300));
                self.form.ctl.set_size(w, h);
                self.set_status(app, format!("Window {w}x{h}."));
            }
            // `verb Toolbar Editor`: a component verb of the selected component (the context
            // menu's), by (part of) its caption.
            "verb" => {
                let want = arg.to_lowercase();
                let target = self.with_surface(app, |_, s| s.designer.selected()).flatten();
                match target.and_then(|t| super::component_verbs(app, t).into_iter().find(|(c, _)| c.to_lowercase().contains(&want))) {
                    Some((_, v)) => self.run_verb(app, &v),
                    None => self.set_status(app, format!("No verb matches '{arg}'.")),
                }
            }
            // `exec Find in Files`: any menu command, by (part of) its name.
            "exec" => {
                let want = arg.to_lowercase();
                let found = self.palette_commands.iter().find(|(n, _)| n.to_lowercase().contains(&want)).map(|(_, c)| *c);
                match found {
                    Some(c) => self.execute(app, c),
                    None => self.set_status(app, format!("No command matches '{arg}'.")),
                }
            }
            // `key Ctrl+Tab`: a key as the keyboard sends it, through the
            // application's routing (once the IDE is back: its commands
            // run then).
            "key" => match ShortCut::parse(arg).and_then(|sc| sc.key.map(|k| (k, sc.shift))) {
                Some((key, shift)) => app.defer_until_back(self.me(), move |app| {
                    app.key_down(key, shift);
                    app.key_up(key, shift);
                }),
                None => self.set_status(app, format!("Not a key: '{arg}'.")),
            },
            // `edit src\main.rs 12:5`: a file in a code tab, at a line.
            "edit" => {
                let (file, at) = match arg.rsplit_once(' ') {
                    Some((f, pos)) if pos.chars().next().is_some_and(|c| c.is_ascii_digit()) => (f, Some(pos)),
                    _ => (arg, None),
                };
                let at = at.map(|p| {
                    let mut it = p.split(':').map(|n| n.parse::<usize>().unwrap_or(1).max(1) - 1);
                    ccl::extra::TextPos::new(it.next().unwrap_or(0), it.next().unwrap_or(0))
                });
                let path = std::path::PathBuf::from(file);
                let path = match (&self.project_root, path.is_relative()) {
                    (Some(root), true) => root.join(path),
                    _ => path,
                };
                self.open_file(app, &path, at);
            }
            // `dbselect Harbor Foods|customers`: loads a Database Explorer connection and selects it
            // (or one of its tables), as a click in the tree would (screenshots, scripts).
            "dbselect" => {
                let (conn, table) = arg.split_once('|').map_or((arg, ""), |(c, t)| (c.trim(), t.trim()));
                if !self.call_feature(app, "dbexplorer.select", &[conn, table]) {
                    self.set_status(app, format!("Nothing to select for '{arg}'."));
                }
            }
            // `root C:\code\app`: the project folder (as File > Open Folder).
            "root" => {
                self.folder_opened = true;
                self.set_project_root(app, Some(std::path::PathBuf::from(arg)));
                self.set_status(app, format!("Folder {arg}."));
            }
            "help" => self.set_status(app, "new <Class> [x y] | select <Name[,Name]> | set <Prop> <value> | rename <Name> | move dx dy | size w h | anchor <side> [Target [edge]] | delete | copy | cut | paste | undo | redo | front | back | align <what> | save [path] | open <path> | run | palette <filter> | props | events | tree | rfm | key <keys>"),
            _ => self.set_status(app, format!("Unknown command '{cmd}' (try 'help').")),
        }
        self.refresh(app);
        self.last_message.clone()
    }
}

/// A modal list of `names` (standing for `ids`) to put in tab order with
/// Up / Down and "Sort by position".  Returns the new order.
pub fn tab_order_dialog(
    app: &mut App,
    title: &str,
    names: Vec<String>,
    ids: Vec<ComponentId>,
) -> Option<Vec<ComponentId>> {
    use ccl::stdctrls::ListBox;
    let f = app.create_form::<Form>();
    {
        let form = ui_mut::<Form>(app, f);
        form.form.set_caption(title);
        form.form.ctl.set_size(360, 320);
        form.form.set_position(Position::MainFormCenter);
    }
    let side = app.create_control::<Panel>(Some(f.id()), f.id());
    {
        let p = ui_mut::<Panel>(app, side);
        p.ctl.set_width(110);
        p.ctl.set_align(Align::Right);
        p.bevel_outer = BevelKind::None;
    }
    let list = app.create_control::<ListBox>(Some(f.id()), f.id());
    {
        let l = ui_mut::<ListBox>(app, list);
        l.ctl.set_align(Align::Client);
        l.items_mut().set_from_vec(names.clone());
        l.set_item_index(0);
    }
    // The current order, as indexes into `ids`, shared with the buttons.
    let order = std::rc::Rc::new(std::cell::RefCell::new(
        (0..ids.len()).collect::<Vec<usize>>(),
    ));
    let positions: Vec<(i32, i32)> = ids
        .iter()
        .map(|id| {
            app.control(*id)
                .map_or((0, 0), |c| (c.ctl().top(), c.ctl().left()))
        })
        .collect();
    let lid = list.id();
    let names_rc = std::rc::Rc::new(names);
    let show = {
        let order = order.clone();
        let names = names_rc.clone();
        move |app: &mut App, select: i32| {
            if let Some(l) = app.get_mut::<ListBox>(lid) {
                let items: Vec<String> = order.borrow().iter().map(|i| names[*i].clone()).collect();
                l.items_mut().set_from_vec(items);
                l.set_item_index(select);
            }
        }
    };
    let show = std::rc::Rc::new(show);
    {
        use iconbar::{SEP, tool};
        let tbar = iconbar::icon_bar(
            app,
            f.id(),
            side.id(),
            "TabOrder",
            vec![
                tool(
                    "up",
                    "arrow-up",
                    "Move Up",
                    "",
                    "move the control earlier in the tab order",
                ),
                tool(
                    "down",
                    "arrow-down",
                    "Move Down",
                    "",
                    "move the control later in the tab order",
                ),
                SEP,
                tool(
                    "sort",
                    "arrow-down-up",
                    "Sort by Position",
                    "",
                    "order the controls by their place on the form (top to bottom, left to right)",
                ),
            ],
        );
        tbar.place(app, Rect::bounds(2, 8, tbar.width.max(100), 30));
        for (name, action) in [("up", 1), ("down", 2), ("sort", 3)] {
            let order = order.clone();
            let show = show.clone();
            let positions = positions.clone();
            tbar.on(app, name, move |app| {
                let cur = app.get::<ListBox>(lid).map_or(-1, |l| l.item_index());
                let mut o = order.borrow_mut();
                let sel = match action {
                    1 if cur > 0 => {
                        o.swap(cur as usize, cur as usize - 1);
                        cur - 1
                    }
                    2 if cur >= 0 && (cur as usize) + 1 < o.len() => {
                        o.swap(cur as usize, cur as usize + 1);
                        cur + 1
                    }
                    3 => {
                        o.sort_by_key(|i| positions[*i]);
                        0
                    }
                    _ => cur,
                };
                drop(o);
                show(app, sel);
            });
        }
    }
    for (caption, top, result) in [
        ("OK", 230, ModalResult::Ok),
        ("Cancel", 262, ModalResult::Cancel),
    ] {
        let b = app.create_control::<Button>(Some(f.id()), side.id());
        let btn = ui_mut::<Button>(app, b);
        btn.ctl.set_caption(caption);
        btn.ctl.set_bounds(8, top, 94, 26);
        btn.modal_result = result;
        btn.default = result == ModalResult::Ok;
        btn.cancel = result == ModalResult::Cancel;
    }
    app.sync();
    let r = app.show_modal(f.id());
    app.destroy(f);
    let result = order.borrow().iter().map(|i| ids[*i]).collect();
    (r == ModalResult::Ok).then_some(result)
}

/// Lazarus' menu designer as a dialog: the menu's items as a tree, buttons
/// to add items, sub-menus and separators, move and delete them, and the
/// selected item in an object inspector grid.  Changes go through the
/// designer (`surface`), so they can be undone.
pub fn menu_designer_dialog(
    app: &mut App,
    title: &str,
    surface: ComponentId,
    root: ComponentId,
    menu: ComponentId,
) {
    use super::menu_tree::MenuTree;
    use std::rc::Rc;
    let f = app.create_form::<Form>();
    {
        let form = ui_mut::<Form>(app, f);
        form.form.set_caption(title);
        form.form.ctl.set_size(760, 520);
        form.form.set_position(Position::MainFormCenter);
    }
    let fid = f.id();
    let bar = app.create_control::<Panel>(Some(fid), fid);
    {
        let p = ui_mut::<Panel>(app, bar);
        p.ctl.set_height(36);
        p.ctl.set_align(Align::Top);
        p.bevel_outer = BevelKind::None;
    }
    let status = app.create_control::<Panel>(Some(fid), fid);
    {
        let p = ui_mut::<Panel>(app, status);
        p.ctl.set_height(24);
        p.ctl.set_align(Align::Bottom);
        p.bevel_outer = BevelKind::None;
        p.alignment = Alignment::LeftJustify;
        p.border_width = 6;
        p.set_caption("Drag to move; drop onto an item for a submenu.  Ctrl+arrows move and indent.  F2 renames.  Ctrl+Z undoes.");
    }
    let tree = app.create_control::<MenuTree>(Some(fid), fid);
    {
        let t = ui_mut::<MenuTree>(app, tree);
        t.ctl.set_width(380);
        t.ctl.set_align(Align::Left);
    }
    let split = app.create_control::<ccl::extctrls::Splitter>(Some(fid), fid);
    ccl::controls::ControlAccess::ctl_mut(&mut app[split]).set_align(Align::Left);
    ccl::controls::ControlAccess::ctl_mut(&mut app[split]).set_left(380);
    let grid = app.create_control::<PropertyGrid>(Some(fid), fid);
    ui_mut::<PropertyGrid>(app, grid)
        .ctl
        .set_align(Align::Client);
    // The caption editor shown over a row.
    let editor = app.create_control::<Edit>(Some(fid), fid);
    app[editor].ctl.set_visible(false);
    let (tid, gid, eid) = (tree.id(), grid.id(), editor.id());
    // Undo reloads the form: the menu, and the selected item, are found
    // again by name.
    let menu_name = app
        .get_dyn(menu)
        .map(|c| c.name().to_string())
        .unwrap_or_default();
    let cur_menu = move |app: &App| app.find_component(root, &menu_name);
    let picked: Rc<std::cell::RefCell<String>> = Rc::default();
    // The selected item in the grid and on the form.
    let selected: super::menu_tree::ShowItem = {
        let picked = picked.clone();
        Rc::new(move |app: &mut App, item: Option<ComponentId>| {
            let targets: Vec<ComponentId> = item.into_iter().collect();
            app.with_taken_as::<PropertyGrid, _>(gid, |app, g| {
                g.set_targets(app, Some(root), targets)
            });
            *picked.borrow_mut() = item
                .and_then(|i| app.get_dyn(i))
                .map(|c| c.name().to_string())
                .unwrap_or_default();
            super::action_editor::select_on_form(app, surface, item);
        })
    };
    // The tree from the menu, `sel` selected.  When the menu is gone, so is
    // the designer.
    let show: super::menu_tree::ShowItem = {
        let (cur_menu, selected) = (cur_menu.clone(), selected.clone());
        Rc::new(move |app: &mut App, sel: Option<ComponentId>| {
            let Some(menu) = cur_menu(app) else {
                if let Some(form) = app.get_mut::<Form>(fid) {
                    form.form.set_modal_result(ModalResult::Cancel);
                }
                return;
            };
            app.with_taken_as::<MenuTree, _>(tid, |app, t| t.refresh(app, menu, sel));
            let sel = app.get::<MenuTree>(tid).and_then(|t| t.selected_item());
            selected(app, sel);
        })
    };
    {
        let (show, picked) = (show.clone(), picked.clone());
        super::action_editor::undo_keys(
            app,
            fid,
            surface,
            Rc::new(move |app: &mut App| {
                let name = picked.borrow().clone();
                let sel = (!name.is_empty())
                    .then(|| app.find_component(root, &name))
                    .flatten();
                show(app, sel);
            }),
        );
    }
    let change = super::menu_tree::wire(app, tid, eid, surface, show.clone(), selected);
    {
        let show = show.clone();
        ui_mut::<PropertyGrid>(app, grid)
            .on_edit
            .set(move |app, sender, a| {
                a.handled = true;
                let (p, t) = (a.path.clone(), a.text.clone());
                let sid = sender.base().id();
                let show = show.clone();
                app.defer_until_back(sid, move |app| {
                    let Some(item) = app.get::<MenuTree>(tid).and_then(|t| t.selected_item())
                    else {
                        return;
                    };
                    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
                        s.set_property(app, item, &p, &t)
                    });
                    show(app, Some(item));
                });
            });
    }
    {
        // "..." of ImageIndex: the pictures of the menu's image list.
        let show = show.clone();
        ui_mut::<PropertyGrid>(app, grid).on_ellipsis.set(move |app, sender, a: &mut PropPathArgs| {
            if !a.path.eq_ignore_ascii_case("ImageIndex") {
                return;
            }
            a.handled = true;
            let sid = sender.base().id();
            let show = show.clone();
            app.defer_until_back(sid, move |app| {
                let Some(item) = app.get::<MenuTree>(tid).and_then(|t| t.selected_item()) else { return };
                let Some(il) = super::image_list_for(app, item) else {
                    app.show_message("Set the menu's Images to an image list first: its pictures are what ImageIndex picks from.");
                    return;
                };
                let images: Vec<ccl::graphics::Image> = app.get::<ccl::imglist::ImageList>(il).map(|l| (0..l.count() as i32).filter_map(|i| l.get(i).cloned()).collect()).unwrap_or_default();
                let now = app.get::<MenuItem>(item).map_or(-1, |m| m.image_index());
                let caption = app.get::<MenuItem>(item).map(|m| ccl::menus::strip_accel(m.caption())).unwrap_or_default();
                if let Some(i) = super::picture::image_index_dialog(app, &format!("Picture of {caption}"), images, now) {
                    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.set_property(app, item, "ImageIndex", &i.to_string()));
                    show(app, Some(item));
                }
            });
        });
    }

    // The button bar: what the keys do, for the mouse.
    use iconbar::{self, SEP, tool};
    let mbar = iconbar::icon_bar(
        app,
        fid,
        bar.id(),
        "MenuEd",
        vec![
            tool(
                "0",
                "plus",
                "New Item",
                "Ins",
                "add a menu item after the selected one",
            ),
            tool(
                "1",
                "corner-down-right",
                "Submenu",
                "",
                "add a submenu to the selected item",
            ),
            tool(
                "2",
                "minus",
                "Separator",
                "",
                "add a separator line after the selected item",
            ),
            tool(
                "3",
                "trash",
                "Delete",
                "Del",
                "delete the item and its submenu",
            ),
            SEP,
            tool("4", "arrow-up", "Move Up", "Ctrl+Up", "move the item up"),
            tool(
                "5",
                "arrow-down",
                "Move Down",
                "Ctrl+Down",
                "move the item down",
            ),
            tool(
                "6",
                "list-indent-increase",
                "Indent",
                "Ctrl+Right",
                "move the item into the item above, as its submenu",
            ),
            tool(
                "7",
                "list-indent-decrease",
                "Outdent",
                "Ctrl+Left",
                "move the item out of its submenu",
            ),
        ],
    );
    mbar.place(app, Rect::bounds(4, 3, mbar.width, 30));
    {
        let b = app.create_control::<Button>(Some(fid), bar.id());
        let btn = ui_mut::<Button>(app, b);
        btn.ctl.set_caption("Close");
        btn.ctl.set_bounds(680, 5, 70, 26);
        btn.ctl
            .set_anchors(Anchors::of(&[AnchorKind::Top, AnchorKind::Right]));
        btn.modal_result = ModalResult::Ok;
        btn.cancel = true;
    }
    for (name, action) in [
        ("0", 0u8),
        ("1", 1),
        ("2", 2),
        ("3", 3),
        ("4", 4),
        ("5", 5),
        ("6", 6),
        ("7", 7),
    ] {
        let (change, cur_menu) = (change.clone(), cur_menu.clone());
        mbar.on(app, name, move |app| {
            let Some(menu) = cur_menu(app) else { return };
            let row = app
                .get::<MenuTree>(tid)
                .and_then(|t| t.selected_row().cloned());
            let (parent, index, item) = row.map_or((menu, app.menu_items(menu).len(), None), |r| {
                (r.parent, r.index, r.item)
            });
            match action {
                0 | 2 => change(
                    app,
                    Box::new(move |app, s| {
                        Some(s.insert_menu_item(
                            app,
                            parent,
                            if item.is_some() { index + 1 } else { index },
                            action == 2,
                        ))
                    }),
                ),
                1 => change(
                    app,
                    Box::new(move |app, s| {
                        Some(s.insert_menu_item(
                            app,
                            item.unwrap_or(menu),
                            item.map_or(index, |i| app.menu_items(i).len()),
                            false,
                        ))
                    }),
                ),
                3 => {
                    if let Some(item) = item {
                        change(
                            app,
                            Box::new(move |app, s| {
                                s.delete_component(app, item);
                                let items = app.menu_items(parent);
                                items.get(index).or(items.last()).copied()
                            }),
                        );
                    }
                }
                _ => {
                    // The tree's keys do the moving.
                    let (key, shift) = match action {
                        4 => (VirtualKey::UP, ShiftKey::Ctrl),
                        5 => (VirtualKey::DOWN, ShiftKey::Ctrl),
                        6 => (VirtualKey::RIGHT, ShiftKey::Ctrl),
                        _ => (VirtualKey::LEFT, ShiftKey::Ctrl),
                    };
                    app.set_focus(tid);
                    app.with_taken_as::<MenuTree, _>(tid, |app, t| {
                        let mut a = ccl::messages::KeyArgs {
                            key: Some(key),
                            shift: ShiftState::of(&[shift]),
                        };
                        t.key_down(app, &mut a);
                    });
                }
            }
        });
    }
    let first = app.menu_items(menu).first().copied();
    show(app, first);
    app.sync();
    app.set_focus(tid);
    app.show_modal(fid);
    app.destroy(f);
}

/// The label of collection item `i` in the collection editor: its text,
/// caption or name if it has one.
pub fn item_label(i: usize, props: &[(String, Value)]) -> String {
    let text = ["Text", "Caption", "DisplayName", "Name"]
        .iter()
        .find_map(|k| {
            props
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(k))
                .map(|(_, v)| v.to_text())
        })
        .filter(|t| !t.is_empty());
    match text {
        Some(t) => format!("{i} - {t}"),
        None => format!("{i} - Item"),
    }
}

/// Lazarus' collection editor: the items of collection `path` of `target`
/// in a list with Add / Delete / Up / Down, and the selected item's
/// properties in an object inspector grid.  Every change goes through the
/// designer (`surface`), so it can be undone.
pub fn collection_editor_dialog(
    app: &mut App,
    title: &str,
    surface: ComponentId,
    root: ComponentId,
    target: ComponentId,
    path: &str,
) {
    use ccl::stdctrls::ListBox;
    let items_of =
        move |app: &App, path: &str| match app.get_dyn(target).and_then(|c| c.get_path(path)) {
            Some(Value::Items(v)) => v,
            _ => Vec::new(),
        };
    let f = app.create_form::<Form>();
    {
        let form = ui_mut::<Form>(app, f);
        form.form.set_caption(title);
        form.form.ctl.set_size(560, 380);
        form.form.set_position(Position::MainFormCenter);
    }
    let fid = f.id();
    let bar = app.create_control::<Panel>(Some(fid), fid);
    {
        let p = ui_mut::<Panel>(app, bar);
        p.ctl.set_height(36);
        p.ctl.set_align(Align::Top);
        p.bevel_outer = BevelKind::None;
    }
    let list = app.create_control::<ListBox>(Some(fid), fid);
    {
        let l = ui_mut::<ListBox>(app, list);
        l.ctl.set_width(200);
        l.ctl.set_align(Align::Left);
    }
    let grid = app.create_control::<PropertyGrid>(Some(fid), fid);
    ui_mut::<PropertyGrid>(app, grid)
        .ctl
        .set_align(Align::Client);
    let (lid, gid) = (list.id(), grid.id());
    let path_s = path.to_string();
    // Shows the items in the list and item `sel` in the grid.
    type ShowIndex = std::rc::Rc<dyn Fn(&mut App, i32)>;
    let show: ShowIndex = {
        let path = path_s.clone();
        std::rc::Rc::new(move |app: &mut App, sel: i32| {
            let items = items_of(app, &path);
            let labels: Vec<String> = items
                .iter()
                .enumerate()
                .map(|(i, p)| item_label(i, p))
                .collect();
            let sel = sel.clamp(-1, labels.len() as i32 - 1);
            if let Some(l) = app.get_mut::<ListBox>(lid) {
                if l.items().as_slice() != labels.as_slice() {
                    l.items_mut().set_from_vec(labels);
                }
                l.set_item_index(sel);
            }
            let prefix = if sel >= 0 {
                format!("{path}[{sel}]")
            } else {
                "-".to_string()
            };
            app.with_taken_as::<PropertyGrid, _>(gid, |app, g| {
                g.set_item(app, Some(root), target, &prefix)
            });
        })
    };
    // Item property edits.
    {
        let show = show.clone();
        ui_mut::<PropertyGrid>(app, grid)
            .on_edit
            .set(move |app, sender, a| {
                a.handled = true;
                let (p, t) = (a.path.clone(), a.text.clone());
                let sid = sender.base().id();
                let show = show.clone();
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
                        s.set_property(app, target, &p, &t)
                    });
                    let sel = app.get::<ListBox>(lid).map_or(-1, |l| l.item_index());
                    show(app, sel);
                });
            });
    }
    {
        let show = show.clone();
        ui_mut::<ListBox>(app, list)
            .on_selection_change
            .set(move |app, sender, _| {
                let sel = sender
                    .downcast_ref::<ListBox>()
                    .map_or(-1, |l| l.item_index());
                let sid = sender.base().id();
                let show = show.clone();
                app.defer_until_back(sid, move |app| show(app, sel));
            });
    }
    // Add / Delete / Up / Down change the list of items.
    use iconbar::{self, SEP, tool};
    let cbar = iconbar::icon_bar(
        app,
        fid,
        bar.id(),
        "CollEd",
        vec![
            tool(
                "0",
                "plus",
                "Add",
                "",
                "add a new item at the end of the collection",
            ),
            tool("1", "trash", "Delete", "", "delete the selected item"),
            SEP,
            tool("2", "arrow-up", "Move Up", "", "move the selected item up"),
            tool(
                "3",
                "arrow-down",
                "Move Down",
                "",
                "move the selected item down",
            ),
        ],
    );
    cbar.place(app, Rect::bounds(4, 3, cbar.width, 30));
    {
        let b = app.create_control::<Button>(Some(fid), bar.id());
        let btn = ui_mut::<Button>(app, b);
        btn.ctl.set_caption("Close");
        btn.ctl.set_bounds(6 + cbar.width + 8, 5, 74, 26);
        btn.modal_result = ModalResult::Ok;
        btn.cancel = true;
    }
    for (name, action) in [("0", 0), ("1", 1), ("2", 2), ("3", 3)] {
        let show = show.clone();
        let path = path_s.clone();
        cbar.on(app, name, move |app| {
            let mut items = items_of(app, &path);
            let cur = app.get::<ListBox>(lid).map_or(-1, |l| l.item_index());
            let n = items.len() as i32;
            let sel = match action {
                0 => {
                    items.push(Vec::new());
                    n
                }
                1 if cur >= 0 && cur < n => {
                    items.remove(cur as usize);
                    cur.min(n - 2)
                }
                2 if cur > 0 && cur < n => {
                    items.swap(cur as usize, cur as usize - 1);
                    cur - 1
                }
                3 if cur >= 0 && cur + 1 < n => {
                    items.swap(cur as usize, cur as usize + 1);
                    cur + 1
                }
                _ => return,
            };
            let p = path.clone();
            app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
                s.set_property_value(app, target, &p, Value::Items(items))
            });
            show(app, sel);
        });
    }
    show(
        app,
        if items_of(app, path).is_empty() {
            -1
        } else {
            0
        },
    );
    app.sync();
    app.show_modal(fid);
    app.destroy(f);
}
