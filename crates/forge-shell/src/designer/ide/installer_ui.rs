//! Project > Deployment: the installer settings of the project (kept in
//! it, see `crate::deploy::settings`), edited on six tabs (General, Files,
//! Shortcuts, Associations, Windows, Linux), checked as they are typed,
//! and the installers built from them on a worker thread, their progress
//! in the Messages pane and the output folder opened at the end.
//!
//! * Empty boxes show what they default to (the project's name, version,
//!   authors...), grayed, so only what differs needs typing.
//! * The targets list says how each output is made here: by the system's
//!   tool, by Final Forge itself, or what is missing (WSL is asked in the
//!   background when the dialog opens).
//! * A missing tool is offered after the build: Inno Setup and WiX
//!   through the install recipes (`crate::lang::install`), the Linux tools
//!   by their install command, run in WSL after the user agreed to it.
//! * The assistant's `get_installer_settings`, `set_installer_settings`
//!   and `build_installer` tools use the same functions ([`Ide::start_deployment`]).

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Mutex;

use super::tools::ToolReply;
use super::*;
use crate::deploy::build::{self, Environment, Host, Method, Request, Wsl};
use crate::deploy::settings::{
    self, Arch, Association, ExtraFiles, InstallerSettings, ProjectInfo, Scope, Target,
};
use crate::deploy::tools::{self as dtools, LinuxTools, ToolEnv};
use crate::designer::gtk_runtime;
use ccl::checklst::CheckListBox;
use ccl::stdctrls::{CheckBox, Label};

// ---------------------------------------------------------------------------
// The fields
// ---------------------------------------------------------------------------

/// A text box of the dialog: its key, tab, caption, and whether a Browse
/// button picks a project file for it (the filter).
struct TextField {
    key: &'static str,
    tab: &'static str,
    caption: &'static str,
    browse: Option<&'static str>,
    hint: &'static str,
}

const TEXT_FIELDS: &[TextField] = &[
    TextField {
        key: "app_name",
        tab: "General",
        caption: "&Application name:",
        browse: None,
        hint: "The name people see: the Start menu, the setup's title, the menu entry.",
    },
    TextField {
        key: "version",
        tab: "General",
        caption: "&Version:",
        browse: None,
        hint: "Empty: the project's version.",
    },
    TextField {
        key: "publisher",
        tab: "General",
        caption: "&Publisher:",
        browse: None,
        hint: "Empty: the project's authors.",
    },
    TextField {
        key: "website",
        tab: "General",
        caption: "&Website:",
        browse: None,
        hint: "https://...",
    },
    TextField {
        key: "description",
        tab: "General",
        caption: "&Description:",
        browse: None,
        hint: "The first sentence is the packages' summary.",
    },
    TextField {
        key: "executable",
        tab: "General",
        caption: "E&xecutable:",
        browse: None,
        hint: "The program's file name without .exe (empty: the project's).",
    },
    TextField {
        key: "icon",
        tab: "General",
        caption: "&Icon (.ico):",
        browse: Some("Icons (*.ico)|*.ico"),
        hint: "The Windows setup's and program's icon, in the project.",
    },
    TextField {
        key: "icon_png",
        tab: "General",
        caption: "Icon (.p&ng):",
        browse: Some("PNG images (*.png)|*.png"),
        hint: "The Linux menu icon (256x256 is best); empty: a plain one.",
    },
    TextField {
        key: "license_file",
        tab: "General",
        caption: "&License file:",
        browse: Some("Text files (*.txt;*.md;LICENSE*)|*.txt;*.md;LICENSE*|All files (*.*)|*.*"),
        hint: "Shown for agreement in the Windows setup; the copyright file on Linux.",
    },
    TextField {
        key: "install_dir",
        tab: "Shortcuts",
        caption: "Install &folder:",
        browse: None,
        hint: "Inno Setup's terms: {autopf} is Program Files, or the user's Programs folder when installing per user.",
    },
    TextField {
        key: "app_guid",
        tab: "Windows",
        caption: "App &GUID:",
        browse: None,
        hint: "The installer's identity: keep it, so new versions upgrade old ones. Empty: derived from the package name.",
    },
    TextField {
        key: "signing_windows",
        tab: "Windows",
        caption: "&Signing command:",
        browse: None,
        hint: "Run for the program and each setup; {file} is the file. Read passwords from %VARIABLES%, never type them here.",
    },
    TextField {
        key: "build_windows",
        tab: "Windows",
        caption: "Custom &build:",
        browse: None,
        hint: "A command instead of the language's release build (run in the project folder).",
    },
    TextField {
        key: "windows_output",
        tab: "Windows",
        caption: "Its &program:",
        browse: None,
        hint: "The program the custom build makes, relative to the project.",
    },
    TextField {
        key: "package_name",
        tab: "Linux",
        caption: "Pac&kage name:",
        browse: None,
        hint: "Lower case letters, digits and + - .",
    },
    TextField {
        key: "maintainer",
        tab: "Linux",
        caption: "&Maintainer:",
        browse: None,
        hint: "Name <mail>",
    },
    TextField {
        key: "section",
        tab: "Linux",
        caption: "Debian s&ection:",
        browse: None,
        hint: "utils, editors, games, devel...",
    },
    TextField {
        key: "categories",
        tab: "Linux",
        caption: "Menu &categories:",
        browse: None,
        hint: "Freedesktop categories separated by ; (Utility;Office).",
    },
    TextField {
        key: "deps_deb",
        tab: "Linux",
        caption: "Depends (.&deb):",
        browse: None,
        hint: "Extra Debian packages, separated by commas.",
    },
    TextField {
        key: "deps_rpm",
        tab: "Linux",
        caption: "Depends (.&rpm):",
        browse: None,
        hint: "Extra RPM packages, separated by commas.",
    },
    TextField {
        key: "deps_apk",
        tab: "Linux",
        caption: "Depends (.a&pk):",
        browse: None,
        hint: "Extra Alpine packages, separated by commas.",
    },
    TextField {
        key: "apk_rust_target",
        tab: "Linux",
        caption: "Alpine &Rust target:",
        browse: None,
        hint: "Cross-compiles the .apk with this target (empty: built inside Alpine, the reliable way).",
    },
    TextField {
        key: "signing_linux",
        tab: "Linux",
        caption: "Si&gning command:",
        browse: None,
        hint: "Run in Linux for each package; {file} is the file (rpm --addsign {file}).",
    },
    TextField {
        key: "build_linux",
        tab: "Linux",
        caption: "Custom b&uild:",
        browse: None,
        hint: "A command instead of the language's release build, run in Linux.",
    },
    TextField {
        key: "linux_output",
        tab: "Linux",
        caption: "Its pr&ogram:",
        browse: None,
        hint: "The program the custom Linux build makes, relative to the project.",
    },
];

/// A check box of the dialog.
const FLAGS: &[(&str, &str, &str)] = &[
    ("start_menu", "Shortcuts", "&Start menu shortcut"),
    (
        "desktop_shortcut",
        "Shortcuts",
        "&Desktop shortcut (ticked in the setup)",
    ),
    (
        "run_after_install",
        "Shortcuts",
        "&Run the program when setup ends",
    ),
    (
        "gtk_runtime",
        "Windows",
        "Carry the G&TK runtime (GTK programs)",
    ),
    ("desktop_entry", "Linux", "Menu en&try (.desktop)"),
    ("terminal", "Linux", "Console program (opens a terminal)"),
    (
        "appstream",
        "Linux",
        "AppStream metadata (software centers)",
    ),
    ("no_default_depends", "Linux", "No GTK 3 dependency"),
];

const TABS: [&str; 6] = [
    "General",
    "Files",
    "Shortcuts",
    "Associations",
    "Windows",
    "Linux",
];

pub fn list(v: &[String], sep: &str) -> String {
    v.join(sep)
}

pub fn split(v: &str, seps: &[char]) -> Vec<String> {
    v.split(seps)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// The text of field `key` in `s`.
pub fn field_text(s: &InstallerSettings, key: &str) -> String {
    match key {
        "app_name" => s.app_name.clone(),
        "version" => s.version.clone(),
        "publisher" => s.publisher.clone(),
        "website" => s.website.clone(),
        "description" => s.description.clone(),
        "executable" => s.executable.clone(),
        "icon" => s.icon.clone(),
        "icon_png" => s.icon_png.clone(),
        "license_file" => s.license_file.clone(),
        "install_dir" => s.install_dir.clone(),
        "app_guid" => s.windows.app_guid.clone(),
        "signing_windows" => s.signing.windows.clone(),
        "build_windows" => s.build.windows.clone(),
        "windows_output" => s.build.windows_output.clone(),
        "package_name" => s.linux.package_name.clone(),
        "maintainer" => s.linux.maintainer.clone(),
        "section" => s.linux.section.clone(),
        "categories" => list(&s.linux.categories, ";"),
        "deps_deb" => list(&s.linux.depends.deb, ", "),
        "deps_rpm" => list(&s.linux.depends.rpm, ", "),
        "deps_apk" => list(&s.linux.depends.apk, ", "),
        "apk_rust_target" => s.linux.apk_rust_target.clone(),
        "signing_linux" => s.signing.linux.clone(),
        "build_linux" => s.build.linux.clone(),
        "linux_output" => s.build.linux_output.clone(),
        _ => String::new(),
    }
}

/// `s` with field `key` set from its text.
pub fn set_field_text(s: &mut InstallerSettings, key: &str, v: &str) {
    let t = v.trim().to_string();
    match key {
        "app_name" => s.app_name = t,
        "version" => s.version = t,
        "publisher" => s.publisher = t,
        "website" => s.website = t,
        "description" => s.description = t,
        "executable" => s.executable = t,
        "icon" => s.icon = t,
        "icon_png" => s.icon_png = t,
        "license_file" => s.license_file = t,
        "install_dir" => s.install_dir = t,
        "app_guid" => s.windows.app_guid = t,
        "signing_windows" => s.signing.windows = t,
        "build_windows" => s.build.windows = t,
        "windows_output" => s.build.windows_output = t,
        "package_name" => s.linux.package_name = t,
        "maintainer" => s.linux.maintainer = t,
        "section" => s.linux.section = if t.is_empty() { "utils".into() } else { t },
        "categories" => s.linux.categories = split(&t, &[';', ',']),
        "deps_deb" => s.linux.depends.deb = split(&t, &[',']),
        "deps_rpm" => s.linux.depends.rpm = split(&t, &[',']),
        "deps_apk" => s.linux.depends.apk = split(&t, &[',']),
        "apk_rust_target" => s.linux.apk_rust_target = t,
        "signing_linux" => s.signing.linux = t,
        "build_linux" => s.build.linux = t,
        "linux_output" => s.build.linux_output = t,
        _ => {}
    }
}

pub fn flag(s: &InstallerSettings, key: &str) -> bool {
    match key {
        "start_menu" => s.start_menu,
        "desktop_shortcut" => s.desktop_shortcut,
        "run_after_install" => s.run_after_install,
        "gtk_runtime" => s.windows.gtk_runtime,
        "desktop_entry" => s.linux.desktop_entry,
        "terminal" => s.linux.terminal,
        "appstream" => s.linux.appstream,
        "no_default_depends" => s.linux.no_default_depends,
        _ => false,
    }
}

pub fn set_flag(s: &mut InstallerSettings, key: &str, v: bool) {
    match key {
        "start_menu" => s.start_menu = v,
        "desktop_shortcut" => s.desktop_shortcut = v,
        "run_after_install" => s.run_after_install = v,
        "gtk_runtime" => s.windows.gtk_runtime = v,
        "desktop_entry" => s.linux.desktop_entry = v,
        "terminal" => s.linux.terminal = v,
        "appstream" => s.linux.appstream = v,
        "no_default_depends" => s.linux.no_default_depends = v,
        _ => {}
    }
}

/// What the empty box of field `key` stands for (its gray hint).
pub fn default_hint(r: &settings::Resolved, key: &str) -> String {
    match key {
        "app_name" => r.app_name.clone(),
        "version" => r.version.clone(),
        "publisher" => r.publisher.clone(),
        "website" => {
            if r.website.is_empty() {
                "https://...".into()
            } else {
                r.website.clone()
            }
        }
        "description" => r.description.clone(),
        "executable" => r.exe.clone(),
        "install_dir" => r.install_dir.clone(),
        "app_guid" => r.guid.clone(),
        "package_name" => r.package.clone(),
        "maintainer" => r.maintainer.clone(),
        "icon_png" => "(a plain icon)".into(),
        "signing_windows" => {
            "signtool sign /a /fd sha256 /tr http://timestamp.digicert.com /td sha256 {file}".into()
        }
        "signing_linux" => "rpm --addsign {file}".into(),
        "apk_rust_target" => "(built in Alpine)".into(),
        _ => String::new(),
    }
}

// ---------------------------------------------------------------------------
// The environment the dialog shows
// ---------------------------------------------------------------------------

/// The Linux tools last found, per distribution ("": the default one).
static LINUX_TOOLS: Mutex<Vec<(String, LinuxTools)>> = Mutex::new(Vec::new());

pub fn remember_linux(distro: &str, t: Option<&LinuxTools>) {
    let mut m = LINUX_TOOLS.lock().unwrap_or_else(|e| e.into_inner());
    m.retain(|(d, _)| d != distro);
    if let Some(t) = t {
        m.push((distro.to_string(), t.clone()));
    }
}

pub fn known_linux(distro: &str) -> Option<LinuxTools> {
    LINUX_TOOLS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|(d, _)| d == distro)
        .map(|(_, t)| t.clone())
}

/// What the machine has, without starting WSL (its tools as last found).
pub fn quick_environment(distro: &str) -> Environment {
    let env = ToolEnv::system();
    let host = Host::current();
    Environment {
        host,
        iscc: dtools::find_iscc(&env),
        wix: dtools::find_wix(&env),
        gtk_runtime: gtk_runtime::installed(),
        wsl: (host == Host::Windows)
            .then(crate::remote::wsl::wsl_exe)
            .flatten()
            .map(|exe| Wsl {
                exe,
                distro: distro.to_string(),
            }),
        linux: known_linux(distro),
    }
}

/// A target's row in the list: its label and how it is made here.
pub fn target_row(
    t: Target,
    env: &Environment,
    project: &ProjectInfo,
    s: &InstallerSettings,
    checking: bool,
) -> String {
    let note = if t.is_linux() && env.linux.is_none() && env.wsl.is_some() && checking {
        "asking WSL for its tools...".to_string()
    } else {
        match build::method(t, env, &project.language, s) {
            Method::Tool => "ready".into(),
            Method::Builtin => "ready (Final Forge writes it)".into(),
            Method::Missing { tool, .. } => format!("needs {tool}"),
            Method::Unsupported(why) => why,
        }
    };
    format!("{}   \u{2014} {note}", t.label())
}

// ---------------------------------------------------------------------------
// The dialog
// ---------------------------------------------------------------------------

/// What the dialog is left with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DialogResult {
    Closed,
    /// Build these (the settings are saved).
    Build(Vec<Target>, Box<InstallerSettings>),
}

/// The dialog's state behind its controls.
pub struct DialogState {
    pub project: ProjectInfo,
    /// The settings as last read from the controls (the lists are kept
    /// here as they are edited).
    pub settings: RefCell<InstallerSettings>,
    /// As saved (to know whether Close should ask).
    pub saved: RefCell<InstallerSettings>,
    loading: Cell<bool>,
    pub env: RefCell<Environment>,
    pub checking: Cell<bool>,
    pub action: RefCell<Option<Vec<Target>>>,
}

/// The dialog's controls (made by [`create_dialog`], not shown yet: the
/// tests drive it headless).
#[derive(Clone)]
pub struct DeploymentDialog {
    pub form: Handle<Form>,
    pub pages: Handle<PageControl>,
    pub edits: Vec<(&'static str, Handle<Edit>)>,
    pub flags: Vec<(&'static str, Handle<CheckBox>)>,
    pub scope: Handle<ComboBox>,
    pub arch: Handle<ComboBox>,
    pub distro: Handle<ComboBox>,
    pub targets: Handle<CheckListBox>,
    pub files: Handle<ListBox>,
    pub file_source: Handle<Edit>,
    pub file_dest: Handle<Edit>,
    pub assocs: Handle<ListBox>,
    pub assoc_ext: Handle<Edit>,
    pub assoc_desc: Handle<Edit>,
    pub assoc_mime: Handle<Edit>,
    pub problems: Handle<Label>,
    pub save: Handle<Button>,
    pub build_target: Handle<ComboBox>,
    pub build: Handle<Button>,
    pub build_all: Handle<Button>,
    pub close: Handle<Button>,
    pub state: Rc<DialogState>,
}

pub fn file_row(f: &ExtraFiles) -> String {
    format!(
        "{}  \u{2192}  {}",
        f.source,
        if f.dest.is_empty() {
            "(installation folder)"
        } else {
            f.dest.as_str()
        }
    )
}

pub fn assoc_row(a: &Association) -> String {
    format!(
        "{}  \u{2014}  {}{}",
        a.extension,
        if a.description.is_empty() {
            "(no description)"
        } else {
            a.description.as_str()
        },
        if a.mime_type.is_empty() {
            String::new()
        } else {
            format!("  [{}]", a.mime_type)
        }
    )
}

impl DeploymentDialog {
    /// The controls show `s`.
    pub fn load(&self, app: &mut App, s: &InstallerSettings) {
        self.state.loading.set(true);
        *self.state.settings.borrow_mut() = s.clone();
        for (key, e) in &self.edits {
            app[*e].set_text(field_text(s, key));
        }
        for (key, c) in &self.flags {
            app[*c].set_checked(flag(s, key));
        }
        app[self.scope]
            .set_item_index(Scope::ALL.iter().position(|x| *x == s.scope).unwrap_or(0) as i32);
        app[self.arch].set_item_index(
            Arch::ALL
                .iter()
                .position(|x| *x == s.architecture)
                .unwrap_or(0) as i32,
        );
        app[self.distro].set_text(s.linux.wsl_distro.clone());
        for (i, t) in Target::ALL.iter().enumerate() {
            app[self.targets].set_checked(i, s.targets.contains(t));
        }
        app[self.files]
            .items_mut()
            .set_from_vec(s.files.iter().map(file_row).collect());
        app[self.assocs]
            .items_mut()
            .set_from_vec(s.associations.iter().map(assoc_row).collect());
        self.state.loading.set(false);
        self.refresh(app);
    }

    /// The settings the controls show.
    pub fn read(&self, app: &App) -> InstallerSettings {
        let mut s = self.state.settings.borrow().clone();
        for (key, e) in &self.edits {
            set_field_text(&mut s, key, app[*e].text());
        }
        for (key, c) in &self.flags {
            set_flag(&mut s, key, app[*c].checked());
        }
        s.scope = usize::try_from(app[self.scope].item_index())
            .ok()
            .and_then(|i| Scope::ALL.get(i).copied())
            .unwrap_or_default();
        s.architecture = usize::try_from(app[self.arch].item_index())
            .ok()
            .and_then(|i| Arch::ALL.get(i).copied())
            .unwrap_or_default();
        s.linux.wsl_distro = app[self.distro].text().trim().to_string();
        s.targets = Target::ALL
            .iter()
            .enumerate()
            .filter(|(i, _)| app[self.targets].checked(*i))
            .map(|(_, t)| *t)
            .collect();
        s
    }

    /// The problems of the settings shown, the hints, the targets' notes,
    /// and whether Build is possible.
    pub fn refresh(&self, app: &mut App) {
        if self.state.loading.get() {
            return;
        }
        let s = self.read(app);
        *self.state.settings.borrow_mut() = s.clone();
        let r = settings::resolve(&self.state.project, &s);
        for (key, e) in &self.edits {
            let hint = default_hint(&r, key);
            if app[*e].text_hint != hint {
                app[*e].set_text_hint(hint);
            }
        }
        self.show_targets(app, &s);
        let problems = settings::validate(&self.state.project, &s);
        let errors = problems.iter().filter(|p| p.error).count();
        let text = if problems.is_empty() {
            format!(
                "Ready. Outputs go to {}.",
                build::default_out_dir(&self.state.project.dir).display()
            )
        } else {
            problems
                .iter()
                .take(4)
                .map(|p| {
                    format!(
                        "{} {} > {}: {}",
                        if p.error { "\u{2716}" } else { "\u{26a0}" },
                        p.tab,
                        p.field,
                        p.message
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
                + &if problems.len() > 4 {
                    format!("\n(and {} more)", problems.len() - 4)
                } else {
                    String::new()
                }
        };
        app[self.problems].set_caption(text);
        app[self.problems].ctl.font_mut().color = if errors > 0 {
            ccl::styles::adapt(Color::Rgb(176, 32, 32))
        } else {
            ccl::styles::adapt(Color::Rgb(96, 102, 112))
        };
        app[self.build].ctl.set_enabled(errors == 0);
        app[self.build_all]
            .ctl
            .set_enabled(errors == 0 && !s.targets.is_empty());
    }

    /// The targets' rows, with how each is made here (checks kept).
    pub fn show_targets(&self, app: &mut App, s: &InstallerSettings) {
        let env = self.state.env.borrow().clone();
        let rows: Vec<String> = Target::ALL
            .iter()
            .map(|t| target_row(*t, &env, &self.state.project, s, self.state.checking.get()))
            .collect();
        let list = &mut app[self.targets];
        let changed = (0..rows.len()).any(|i| list.items().get(i) != Some(rows[i].as_str()));
        if changed {
            let checks: Vec<bool> = (0..Target::ALL.len()).map(|i| list.checked(i)).collect();
            let index = list.item_index();
            list.set_items(rows);
            for (i, c) in checks.into_iter().enumerate() {
                list.set_checked(i, c);
            }
            list.set_item_index(index);
        }
    }

    /// Saves the settings shown in the project; the file written.
    pub fn save_settings(&self, app: &mut App) -> Result<PathBuf, String> {
        let s = self.read(app);
        let file = settings::save(&self.state.project.dir, &self.state.project.language, &s)?;
        *self.state.saved.borrow_mut() = s;
        Ok(file)
    }

    /// Whether the settings shown differ from the saved ones.
    pub fn changed(&self, app: &App) -> bool {
        self.read(app) != *self.state.saved.borrow()
    }

    /// The Build button: target chosen in its box.
    pub fn chosen_target(&self, app: &App) -> Option<Target> {
        usize::try_from(app[self.build_target].item_index())
            .ok()
            .and_then(|i| Target::ALL.get(i).copied())
    }

    /// Saves and asks the dialog to build `targets` (the form closes).
    fn request_build(&self, app: &mut App, targets: Vec<Target>) {
        if targets.is_empty() {
            return;
        }
        match self.save_settings(app) {
            Ok(_) => {
                *self.state.action.borrow_mut() = Some(targets);
                app[self.form].set_modal_result(ModalResult::Ok);
            }
            Err(e) => {
                app[self.problems].set_caption(format!("\u{2716} Could not save the settings: {e}"))
            }
        }
    }
}

/// The Add, Replace and Remove icon buttons under a list (`what`: the thing listed).
pub fn list_tools(
    app: &mut App,
    me: ComponentId,
    parent: ComponentId,
    prefix: &str,
    x: i32,
    y: i32,
    what: &str,
) -> [Handle<ccl::comctrls::ToolButton>; 3] {
    use super::iconbar::{self, tool};
    let bar = iconbar::icon_bar(
        app,
        me,
        parent,
        prefix,
        vec![
            tool(
                "add",
                "plus",
                "Add",
                "",
                format!("add the {what} typed above to the list"),
            ),
            tool(
                "replace",
                "replace",
                "Replace",
                "",
                format!("replace the selected {what} with the one typed above"),
            ),
            tool(
                "remove",
                "trash",
                "Remove",
                "",
                format!("remove the selected {what} from the list"),
            ),
        ],
    );
    bar.place(app, Rect::bounds(x, y, bar.width, 30));
    ["add", "replace", "remove"].map(|n| {
        bar.button(app, n)
            .expect("list tool")
            .typed::<ccl::comctrls::ToolButton>()
    })
}

/// Makes the dialog for `project` showing `s` (hidden: [`deployment_dialog`]
/// shows it).
pub fn create_dialog(
    app: &mut App,
    project: &ProjectInfo,
    s: &InstallerSettings,
    env: Environment,
) -> DeploymentDialog {
    let f = app.create_form::<Form>();
    let me = f.id();
    {
        let form = &mut app[f];
        form.form.set_caption(format!(
            "Deployment \u{2014} {}",
            settings::resolve(project, s).app_name
        ));
        form.form.ctl.set_size(780, 590);
        form.form.set_position(Position::MainFormCenter);
        form.form.set_border_style(FormBorderStyle::Dialog);
        form.form.set_key_preview(true);
    }
    let label = |app: &mut App, parent: ComponentId, text: &str, x: i32, y: i32, w: i32| {
        let l = app.create_control::<Label>(Some(me), parent);
        app[l].set_caption(text);
        app[l].ctl.set_bounds(x, y, w, 20);
        l
    };
    let button = |app: &mut App, parent: ComponentId, text: &str, x: i32, y: i32, w: i32| {
        let b = app.create_control::<Button>(Some(me), parent);
        app[b].ctl.set_caption(text);
        app[b].ctl.set_bounds(x, y, w, 26);
        b
    };

    // Bottom: the problems, then the buttons.
    let bottom = app.create_control::<Panel>(Some(me), me);
    app[bottom].ctl.set_align(Align::Bottom);
    app[bottom].ctl.set_height(104);
    app[bottom].bevel_outer = BevelKind::None;
    let problems = app.create_control::<Label>(Some(me), bottom.id());
    {
        let p = &mut app[problems];
        p.ctl.set_bounds(12, 6, 748, 58);
        p.set_word_wrap(true);
    }
    let save = button(app, bottom.id(), "&Save", 12, 70, 84);
    let build_target = app.create_control::<ComboBox>(Some(me), bottom.id());
    {
        let c = &mut app[build_target];
        c.set_style(ComboBoxStyle::DropDownList);
        c.items_mut()
            .set_from_vec(Target::ALL.iter().map(|t| t.label().to_string()).collect());
        c.set_item_index(0);
        c.ctl.set_bounds(112, 71, 250, 23);
        c.ctl.set_hint("The output the Build button makes.");
        c.ctl.set_show_hint(true);
    }
    let build_btn = button(app, bottom.id(), "&Build", 368, 70, 84);
    let build_all = button(app, bottom.id(), "Build A&ll Ticked", 458, 70, 130);
    let close = button(app, bottom.id(), "Close", 676, 70, 84);
    app[save].default = true;
    app[close].modal_result = ModalResult::Cancel;
    app[close].cancel = true;

    let pages = app.create_control::<PageControl>(Some(me), me);
    app[pages].ctl.set_align(Align::Client);
    let mut sheets = Vec::new();
    for t in TABS {
        let sheet = app.create_control::<TabSheet>(Some(me), pages.id());
        app[sheet].set_caption(t);
        sheets.push(sheet.id());
    }
    let sheet_of = |tab: &str| sheets[TABS.iter().position(|t| *t == tab).unwrap_or(0)];
    let mut rows = [0i32; 6];
    let step = |tab: &str| TABS.iter().position(|t| *t == tab).unwrap_or(0);
    // Rows of text boxes: the General tab's first, the others in order.
    let mut edits = Vec::new();
    let mut flags = Vec::new();
    let mut add_edit = |app: &mut App, tf: &'static TextField, rows: &mut [i32; 6]| {
        let tab = step(tf.tab);
        let gap = if tf.tab == "Linux" { 27 } else { 30 };
        let y = 12 + rows[tab] * gap;
        rows[tab] += 1;
        let parent = sheet_of(tf.tab);
        let l = label(app, parent, tf.caption, 12, y + 3, 150);
        let e = app.create_control::<Edit>(Some(me), parent);
        let width = if tf.browse.is_some() { 470 } else { 572 };
        app[e].ctl.set_bounds(168, y, width, 23);
        app[e].ctl.set_hint(tf.hint);
        app[e].ctl.set_show_hint(true);
        app[l].set_focus_control(Some(e.id()));
        if let Some(filter) = tf.browse {
            let b = button(app, parent, "Browse...", 646, y - 1, 94);
            let dir = project.dir.clone();
            let title = tf
                .caption
                .replace('&', "")
                .trim_end_matches(':')
                .to_string();
            app[b].ctl.on_click.set(move |app, _, _| {
                let dlg = app.create::<ccl::dialogs::OpenDialog>(None);
                {
                    let d = &mut app[dlg].dlg;
                    d.title = title.clone();
                    d.filter = filter.to_string();
                    d.initial_dir = dir.display().to_string();
                }
                let chosen = app
                    .with_taken_as::<ccl::dialogs::OpenDialog, _>(dlg, |app, d| {
                        d.execute(app).then(|| d.dlg.file_name.clone())
                    })
                    .flatten();
                app.destroy(dlg);
                if let Some(p) = chosen {
                    // Project files by their relative path.
                    let p = PathBuf::from(p);
                    let rel = p
                        .strip_prefix(&dir)
                        .map(|r| r.to_string_lossy().replace('\\', "/"))
                        .unwrap_or_else(|_| p.display().to_string());
                    app[e].set_text(rel);
                }
                app.set_focus(e.id());
            });
        }
        edits.push((tf.key, e));
    };
    for tf in TEXT_FIELDS.iter().filter(|t| t.tab == "General") {
        add_edit(app, tf, &mut rows);
    }

    // General: the outputs.
    let g = sheet_of("General");
    let tl = label(
        app,
        g,
        "&Outputs (ticked: Build All):",
        12,
        12 + 9 * 30 + 6,
        150,
    );
    app[tl].set_word_wrap(true);
    app[tl].ctl.set_height(40);
    let targets = app.create_control::<CheckListBox>(Some(me), g);
    app[targets].ctl.set_bounds(168, 12 + 9 * 30 + 4, 572, 136);
    app[targets].set_items(Target::ALL.iter().map(|t| t.label().to_string()).collect());
    app[tl].set_focus_control(Some(targets.id()));

    // Files.
    let fs = sheet_of("Files");
    let fl = label(
        app,
        fs,
        "&Extra files and folders installed with the program:",
        12,
        10,
        600,
    );
    let files = app.create_control::<ListBox>(Some(me), fs);
    app[files].ctl.set_bounds(12, 32, 728, 220);
    app[fl].set_focus_control(Some(files.id()));
    let l = label(app, fs, "S&ource:", 12, 267, 150);
    let file_source = app.create_control::<Edit>(Some(me), fs);
    app[file_source].ctl.set_bounds(168, 264, 572, 23);
    app[file_source].set_text_hint("assets/**/*.png, README.md, or a folder (data)");
    app[l].set_focus_control(Some(file_source.id()));
    let l = label(app, fs, "&Destination:", 12, 297, 150);
    let file_dest = app.create_control::<Edit>(Some(me), fs);
    app[file_dest].ctl.set_bounds(168, 294, 572, 23);
    app[file_dest].set_text_hint("(the installation folder; /usr/share/<package> on Linux)");
    app[l].set_focus_control(Some(file_dest.id()));
    let [file_add, file_replace, file_remove] =
        list_tools(app, me, fs, "InstFiles", 164, 322, "file");
    let note = label(
        app,
        fs,
        "A file goes in by its name, a folder with its files, a glob's matches keep their path below the glob's first folder (assets/**/*.png into \"assets\" keeps img/logo.png). ** crosses folders, * does not.",
        12,
        362,
        728,
    );
    app[note].set_word_wrap(true);
    app[note].ctl.set_height(60);

    // Shortcuts.
    let sc = sheet_of("Shortcuts");
    for tf in TEXT_FIELDS.iter().filter(|t| t.tab == "Shortcuts") {
        add_edit(app, tf, &mut rows);
    }
    let mut add_flag =
        |app: &mut App, key: &'static str, tab: &str, caption: &str, x: i32, y: i32| {
            let c = app.create_control::<CheckBox>(Some(me), sheet_of(tab));
            app[c].set_caption(caption);
            app[c].ctl.set_bounds(x, y, 360, 22);
            flags.push((key, c));
        };
    let mut y = 12 + rows[step("Shortcuts")] * 30 + 8;
    for (key, tab, caption) in FLAGS.iter().filter(|f| f.1 == "Shortcuts") {
        add_flag(app, key, tab, caption, 168, y);
        y += 28;
    }
    let n = label(
        app,
        sc,
        "Per-user installs put the shortcuts in the user's Start menu (%APPDATA%\\Microsoft\\Windows\\Start Menu\\Programs); Linux packages get a menu entry instead (Linux tab).",
        168,
        y + 10,
        572,
    );
    app[n].set_word_wrap(true);
    app[n].ctl.set_height(44);
    let _ = sc;

    // Associations.
    let asx = sheet_of("Associations");
    let al = label(
        app,
        asx,
        "&File types the program opens (it gets the file as its argument):",
        12,
        10,
        600,
    );
    let assocs = app.create_control::<ListBox>(Some(me), asx);
    app[assocs].ctl.set_bounds(12, 32, 728, 200);
    app[al].set_focus_control(Some(assocs.id()));
    let assoc_edit = |app: &mut App, caption: &str, hint: &str, y: i32| {
        let l = label(app, asx, caption, 12, y + 3, 150);
        let e = app.create_control::<Edit>(Some(me), asx);
        app[e].ctl.set_bounds(168, y, 572, 23);
        app[e].set_text_hint(hint);
        app[l].set_focus_control(Some(e.id()));
        e
    };
    let assoc_ext = assoc_edit(app, "E&xtension:", ".todo", 244);
    let assoc_desc = assoc_edit(app, "&Description:", "Todo list", 274);
    let assoc_mime = assoc_edit(
        app,
        "&MIME type (Linux):",
        "(application/x-<package>-<extension>)",
        304,
    );
    let [assoc_add, assoc_replace, assoc_remove] =
        list_tools(app, me, asx, "InstAssoc", 164, 332, "file type");

    // Windows.
    let ws = sheet_of("Windows");
    let l = label(app, ws, "&Install for:", 12, 15, 150);
    let scope = app.create_control::<ComboBox>(Some(me), ws);
    app[scope].set_style(ComboBoxStyle::DropDownList);
    app[scope]
        .items_mut()
        .set_from_vec(Scope::ALL.iter().map(|s| s.label().to_string()).collect());
    app[scope].ctl.set_bounds(168, 12, 360, 23);
    app[l].set_focus_control(Some(scope.id()));
    let l = label(app, ws, "&Architecture:", 12, 45, 150);
    let arch = app.create_control::<ComboBox>(Some(me), ws);
    app[arch].set_style(ComboBoxStyle::DropDownList);
    app[arch]
        .items_mut()
        .set_from_vec(Arch::ALL.iter().map(|a| a.label().to_string()).collect());
    app[arch].ctl.set_bounds(168, 42, 160, 23);
    app[l].set_focus_control(Some(arch.id()));
    rows[step("Windows")] = 2;
    for tf in TEXT_FIELDS.iter().filter(|t| t.tab == "Windows") {
        add_edit(app, tf, &mut rows);
    }
    let y = 12 + rows[step("Windows")] * 30 + 4;
    for (key, tab, caption) in FLAGS.iter().filter(|f| f.1 == "Windows") {
        add_flag(app, key, tab, caption, 168, y);
    }
    let n = label(
        app,
        ws,
        "The setup is made with Inno Setup (ISCC.exe), the .msi with WiX v4 when installed; the portable .zip always. Missing tools are offered after a build.",
        168,
        y + 34,
        572,
    );
    app[n].set_word_wrap(true);
    app[n].ctl.set_height(44);

    // Linux.
    let lx = sheet_of("Linux");
    let l = label(app, lx, "&WSL distribution:", 12, 15, 150);
    let distro = app.create_control::<ComboBox>(Some(me), lx);
    app[distro].set_style(ComboBoxStyle::DropDown);
    app[distro].ctl.set_bounds(168, 12, 260, 23);
    app[distro].set_text_hint("(the default distribution)");
    app[distro]
        .items_mut()
        .set_from_vec(crate::remote::wsl::distros_known().unwrap_or_default());
    app[distro]
        .ctl
        .set_hint("On Windows the Linux packages are built in this WSL distribution.");
    app[distro].ctl.set_show_hint(true);
    app[l].set_focus_control(Some(distro.id()));
    rows[step("Linux")] = 1;
    for tf in TEXT_FIELDS.iter().filter(|t| t.tab == "Linux") {
        add_edit(app, tf, &mut rows);
    }
    let y = 12 + rows[step("Linux")] * 27 + 4;
    for (i, (key, tab, caption)) in FLAGS.iter().filter(|f| f.1 == "Linux").enumerate() {
        add_flag(
            app,
            key,
            tab,
            caption,
            if i % 2 == 0 { 168 } else { 470 },
            y + (i as i32 / 2) * 24,
        );
    }

    let state = Rc::new(DialogState {
        project: project.clone(),
        settings: RefCell::new(s.clone()),
        saved: RefCell::new(s.clone()),
        loading: Cell::new(false),
        env: RefCell::new(env),
        checking: Cell::new(false),
        action: RefCell::new(None),
    });
    let d = DeploymentDialog {
        form: f,
        pages,
        edits,
        flags,
        scope,
        arch,
        distro,
        targets,
        files,
        file_source,
        file_dest,
        assocs,
        assoc_ext,
        assoc_desc,
        assoc_mime,
        problems,
        save,
        build_target,
        build: build_btn,
        build_all,
        close,
        state,
    };
    wire(
        app,
        &d,
        [file_add, file_replace, file_remove],
        [assoc_add, assoc_replace, assoc_remove],
    );
    d.load(app, s);
    d
}

/// The events: every change checks the settings again; the list buttons;
/// Save, Build, Close; Ctrl+Tab between the tabs.
pub fn wire(
    app: &mut App,
    d: &DeploymentDialog,
    file_buttons: [Handle<ccl::comctrls::ToolButton>; 3],
    assoc_buttons: [Handle<ccl::comctrls::ToolButton>; 3],
) {
    let later = |d: &DeploymentDialog| {
        let d = d.clone();
        move |app: &mut App, id: ComponentId| {
            let d = d.clone();
            app.defer_until_back(id, move |app| d.refresh(app));
        }
    };
    for (_, e) in d.edits.clone() {
        let f = later(d);
        app[e]
            .on_change
            .set(move |app, sender, _| f(app, sender.base().id()));
    }
    for (_, c) in d.flags.clone() {
        let f = later(d);
        app[c]
            .on_change
            .set(move |app, sender, _| f(app, sender.base().id()));
    }
    for c in [d.scope, d.arch, d.distro] {
        let f = later(d);
        app[c]
            .on_select
            .set(move |app, sender, _| f(app, sender.base().id()));
    }
    {
        let f = later(d);
        app[d.distro]
            .on_change
            .set(move |app, sender, _| f(app, sender.base().id()));
        let f = later(d);
        app[d.targets]
            .on_click_check
            .set(move |app, sender, _| f(app, sender.base().id()));
    }

    // Files: a row picked fills the boxes; Add, Replace, Remove.
    {
        let d2 = d.clone();
        app[d.files].on_selection_change.set(move |app, sender, _| {
            let i = sender
                .downcast_ref::<ListBox>()
                .map_or(-1, |l| l.item_index());
            let d = d2.clone();
            app.defer_until_back(sender.base().id(), move |app| {
                if let Some(f) = usize::try_from(i)
                    .ok()
                    .and_then(|i| d.state.settings.borrow().files.get(i).cloned())
                {
                    app[d.file_source].set_text(f.source);
                    app[d.file_dest].set_text(f.dest);
                }
            });
        });
    }
    for (n, b) in file_buttons.into_iter().enumerate() {
        let d2 = d.clone();
        app[b].ctl.on_click.set(move |app, sender, _| {
            let d = d2.clone();
            app.defer_until_back(sender.base().id(), move |app| {
                let entry = ExtraFiles {
                    source: app[d.file_source].text().trim().to_string(),
                    dest: app[d.file_dest].text().trim().to_string(),
                };
                let i = usize::try_from(app[d.files].item_index()).ok();
                {
                    let mut s = d.state.settings.borrow_mut();
                    match (n, i) {
                        (0, _) if !entry.source.is_empty() => s.files.push(entry),
                        (1, Some(i)) if i < s.files.len() && !entry.source.is_empty() => {
                            s.files[i] = entry
                        }
                        (2, Some(i)) if i < s.files.len() => {
                            s.files.remove(i);
                        }
                        _ => return,
                    }
                }
                let rows: Vec<String> = d
                    .state
                    .settings
                    .borrow()
                    .files
                    .iter()
                    .map(file_row)
                    .collect();
                let count = rows.len() as i32;
                app[d.files].items_mut().set_from_vec(rows);
                app[d.files].set_item_index(if n == 0 {
                    count - 1
                } else {
                    i.map_or(-1, |i| (i as i32).min(count - 1))
                });
                if n == 0 {
                    app[d.file_source].set_text("");
                    app[d.file_dest].set_text("");
                    app.set_focus(d.file_source.id());
                }
                d.refresh(app);
            });
        });
    }
    {
        let d2 = d.clone();
        app[d.assocs]
            .on_selection_change
            .set(move |app, sender, _| {
                let i = sender
                    .downcast_ref::<ListBox>()
                    .map_or(-1, |l| l.item_index());
                let d = d2.clone();
                app.defer_until_back(sender.base().id(), move |app| {
                    if let Some(a) = usize::try_from(i)
                        .ok()
                        .and_then(|i| d.state.settings.borrow().associations.get(i).cloned())
                    {
                        app[d.assoc_ext].set_text(a.extension);
                        app[d.assoc_desc].set_text(a.description);
                        app[d.assoc_mime].set_text(a.mime_type);
                    }
                });
            });
    }
    for (n, b) in assoc_buttons.into_iter().enumerate() {
        let d2 = d.clone();
        app[b].ctl.on_click.set(move |app, sender, _| {
            let d = d2.clone();
            app.defer_until_back(sender.base().id(), move |app| {
                let mut ext = app[d.assoc_ext].text().trim().to_string();
                if !ext.is_empty() && !ext.starts_with('.') {
                    ext.insert(0, '.');
                }
                let entry = Association {
                    extension: ext,
                    description: app[d.assoc_desc].text().trim().to_string(),
                    mime_type: app[d.assoc_mime].text().trim().to_string(),
                };
                let i = usize::try_from(app[d.assocs].item_index()).ok();
                {
                    let mut s = d.state.settings.borrow_mut();
                    match (n, i) {
                        (0, _) if entry.extension.len() > 1 => s.associations.push(entry),
                        (1, Some(i)) if i < s.associations.len() && entry.extension.len() > 1 => {
                            s.associations[i] = entry
                        }
                        (2, Some(i)) if i < s.associations.len() => {
                            s.associations.remove(i);
                        }
                        _ => return,
                    }
                }
                let rows: Vec<String> = d
                    .state
                    .settings
                    .borrow()
                    .associations
                    .iter()
                    .map(assoc_row)
                    .collect();
                let count = rows.len() as i32;
                app[d.assocs].items_mut().set_from_vec(rows);
                app[d.assocs].set_item_index(if n == 0 {
                    count - 1
                } else {
                    i.map_or(-1, |i| (i as i32).min(count - 1))
                });
                if n == 0 {
                    for e in [d.assoc_ext, d.assoc_desc, d.assoc_mime] {
                        app[e].set_text("");
                    }
                    app.set_focus(d.assoc_ext.id());
                }
                d.refresh(app);
            });
        });
    }

    // Save, Build, Build All.
    {
        let d2 = d.clone();
        app[d.save].ctl.on_click.set(move |app, sender, _| {
            let d = d2.clone();
            app.defer_until_back(sender.base().id(), move |app| match d.save_settings(app) {
                Ok(f) => {
                    d.refresh(app);
                    let text = app[d.problems].caption().to_string();
                    app[d.problems].set_caption(format!("Saved in {}.\n{text}", f.display()));
                }
                Err(e) => app[d.problems].set_caption(format!("\u{2716} Could not save: {e}")),
            });
        });
    }
    {
        let d2 = d.clone();
        app[d.build].ctl.on_click.set(move |app, sender, _| {
            let d = d2.clone();
            app.defer_until_back(sender.base().id(), move |app| {
                if let Some(t) = d.chosen_target(app) {
                    d.request_build(app, vec![t]);
                }
            });
        });
    }
    {
        let d2 = d.clone();
        app[d.build_all].ctl.on_click.set(move |app, sender, _| {
            let d = d2.clone();
            app.defer_until_back(sender.base().id(), move |app| {
                let t = d.read(app).targets;
                d.request_build(app, t);
            });
        });
    }
    // Ctrl+Tab and Ctrl+Shift+Tab: the next and previous tab.
    {
        let pages = d.pages;
        app[d.form].on_key_down.set(move |app, _, a| {
            if a.key == Some(VirtualKey::TAB) && a.shift.contains(ShiftKey::Ctrl) {
                a.key = None;
                let back = a.shift.contains(ShiftKey::Shift);
                app.with_taken_as::<PageControl, _>(pages, |app, pc| {
                    pc.select_next_page(app, !back)
                });
            }
        });
    }
}

/// Asks WSL for its tools in the background; the targets' notes change
/// when it answers.
pub fn detect_in_background(app: &mut App, d: &DeploymentDialog, distro: String) {
    if d.state.env.borrow().wsl.is_none()
        || cfg!(not(windows)) && d.state.env.borrow().linux.is_some()
    {
        return;
    }
    d.state.checking.set(true);
    let sender = app.sender();
    let list = d.targets.id();
    thread_local! {
        static OPEN: RefCell<Option<DeploymentDialog>> = const { RefCell::new(None) };
    }
    OPEN.with(|o| *o.borrow_mut() = Some(d.clone()));
    std::thread::spawn(move || {
        let env = Environment::detect(&distro);
        remember_linux(&distro, env.linux.as_ref());
        if !distro.is_empty() {
            // The distributions, for the combo box.
            let _ = crate::remote::wsl::distros();
        }
        sender.queue(move |app| {
            if app.get::<CheckListBox>(list).is_none() {
                return;
            }
            if let Some(d) = OPEN.with(|o| o.borrow_mut().take()) {
                d.state.checking.set(false);
                *d.state.env.borrow_mut() = env;
                d.refresh(app);
            }
        });
    });
}

/// Shows the dialog for the project; saves when asked; what to build.
pub fn deployment_dialog(
    app: &mut App,
    project: &ProjectInfo,
    s: InstallerSettings,
) -> DialogResult {
    let distro = s.linux.wsl_distro.clone();
    let d = create_dialog(app, project, &s, quick_environment(&distro));
    detect_in_background(app, &d, distro);
    app.sync();
    if let Some((_, e)) = d.edits.first() {
        app.set_focus(e.id());
    }
    loop {
        let r = app.show_modal(d.form.id());
        if r == ModalResult::Ok {
            break;
        }
        // Closing with changes: save them?
        if d.changed(app) {
            match app.message_dlg(
                "Deployment",
                "Save the changed installer settings in the project?",
                MsgDlgType::Confirmation,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No, MsgDlgBtn::Cancel]),
            ) {
                ModalResult::Yes => {
                    if let Err(e) = d.save_settings(app) {
                        app[d.problems].set_caption(format!("\u{2716} Could not save: {e}"));
                        continue;
                    }
                }
                ModalResult::No => {}
                _ => continue,
            }
        }
        break;
    }
    let action = d.state.action.borrow_mut().take();
    let settings = d.read(app);
    app.destroy(d.form);
    match action {
        Some(t) => DialogResult::Build(t, Box::new(settings)),
        None => DialogResult::Closed,
    }
}

// ---------------------------------------------------------------------------
// Building
// ---------------------------------------------------------------------------

thread_local! {
    /// The assistant's tools waiting for a deployment: (job, reply).
    static WAITERS: RefCell<Vec<(u64, ToolReply)>> = const { RefCell::new(Vec::new()) };
    static NEXT: Cell<u64> = const { Cell::new(1) };
}

static RUNNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether a deployment is running.
pub fn deploying() -> bool {
    RUNNING.load(std::sync::atomic::Ordering::SeqCst)
}

/// The end of a build, for the summary and the offers.
pub struct Ended {
    outcome: build::Outcome,
    unavailable: Vec<(Target, Method)>,
    errors: Vec<String>,
    out_dir: PathBuf,
    family: String,
    distro: String,
}

/// The summary of a build, for people and the assistant.
pub fn summary(e: &Ended) -> String {
    let mut s = String::new();
    if !e.errors.is_empty() {
        s.push_str(&format!(
            "The settings have errors, nothing was built:\n{}\n",
            e.errors.join("\n")
        ));
    }
    for (t, f) in &e.outcome.made {
        let size = std::fs::metadata(f).map(|m| m.len()).unwrap_or(0);
        s.push_str(&format!(
            "Made {}: {} ({})\n",
            t.key(),
            f.display(),
            build::human_size(size)
        ));
    }
    for (t, why) in &e.outcome.failed {
        s.push_str(&format!("Failed {}: {why}\n", t.key()));
    }
    for (t, m) in &e.unavailable {
        let why = match m {
            Method::Missing { tool, hint } => format!("{tool} is missing ({hint})"),
            Method::Unsupported(w) => w.clone(),
            _ => String::new(),
        };
        s.push_str(&format!("Skipped {}: {why}\n", t.key()));
    }
    if s.is_empty() {
        s.push_str("Nothing to build: no output is chosen.\n");
    }
    s
}

impl Ide {
    /// The project Deployment packages: the open project, else the
    /// designed form's.
    pub fn deployment_project(&self, app: &mut App) -> Option<PathBuf> {
        self.project_root
            .clone()
            .filter(|r| crate::lang::of_project(r).is_some())
            .or_else(|| self.current_project(app))
    }

    /// The project's facts and its installer settings (for the tools).
    pub fn deployment_settings(
        &self,
        app: &mut App,
    ) -> Result<(ProjectInfo, InstallerSettings), String> {
        let dir = self.deployment_project(app).ok_or("no project is open")?;
        let project = settings::project_info(&dir)?;
        let s = settings::load(&dir, &project.language)?;
        Ok((project, s))
    }

    /// Project > Deployment.
    pub fn build_installer(&mut self, app: &mut App) {
        let (project, s) = match self.deployment_settings(app) {
            Ok(x) => x,
            Err(e) if e == "no project is open" => {
                self.set_status(app, "Deployment packages a project: open one first.");
                return;
            }
            Err(e) => {
                self.set_status(
                    app,
                    format!("Could not read the project's installer settings: {e}"),
                );
                return;
            }
        };
        if let DialogResult::Build(targets, s) = deployment_dialog(app, &project, s) {
            self.start_deployment(app, project, *s, targets, None);
        }
    }

    /// Builds `targets` of `project` with `s` on a worker: every line in
    /// the Messages pane; at the end the output folder opens (not for the
    /// assistant, `reply`, which hears the summary) and missing tools are
    /// offered.  Whether it started.
    pub fn start_deployment(
        &mut self,
        app: &mut App,
        project: ProjectInfo,
        s: InstallerSettings,
        targets: Vec<Target>,
        reply: Option<ToolReply>,
    ) -> bool {
        if deploying() {
            let msg = "A deployment is running already (see Messages).";
            self.set_status(app, msg);
            if let Some(r) = reply {
                r(app, Err(msg.into()));
            }
            return false;
        }
        let windows = targets.iter().any(|t| !t.is_linux());
        if windows
            && cfg!(windows)
            && (project.gtk_on_windows || s.windows.gtk_runtime)
            && gtk_runtime::installed().is_none()
        {
            let msg = "This program uses GTK: Project > Fetch GTK Runtime first, so the Windows installers can carry it.";
            self.set_status(app, msg);
            if let Some(r) = reply {
                r(app, Err(msg.into()));
            }
            return false;
        }
        let form_in_project = !self.form_closed
            && self
                .with_surface_ref(app)
                .and_then(|path| crate::lang::form_project(std::path::Path::new(&path)))
                .is_some_and(|(dir, _)| crate::designer::workspace::same_path(&dir, &project.dir));
        let saved = if form_in_project {
            self.save_all_checked(app)
        } else {
            self.save_modified_docs(app)
        };
        if !saved {
            let msg = format!("Deployment stopped before packaging. {}", self.last_message);
            self.set_status(app, msg.clone());
            if let Some(r) = reply {
                r(app, Err(msg));
            }
            return false;
        }
        if RUNNING.swap(true, std::sync::atomic::Ordering::SeqCst) {
            let msg = "A deployment is running already (see Messages).";
            self.set_status(app, msg);
            if let Some(r) = reply {
                r(app, Err(msg.into()));
            }
            return false;
        }
        let job = NEXT.with(|n| {
            let id = n.get();
            n.set(id + 1);
            id
        });
        let interactive = reply.is_none();
        if let Some(r) = reply {
            WAITERS.with(|w| w.borrow_mut().push((job, r)));
        }
        self.show_bottom_page(app, self.messages_page);
        let r = settings::resolve(&project, &s);
        self.add_message(
            app,
            format!(
                "Deployment: {} {} \u{2014} {}",
                r.app_name,
                r.version,
                targets
                    .iter()
                    .map(|t| t.key())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            None,
        );
        let (sender, me) = (app.sender(), self.me());
        let distro = s.linux.wsl_distro.clone();
        std::thread::spawn(move || {
            let say = |line: String| {
                sender.queue(move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        ide.add_message(app, line.clone(), None);
                        ide.set_status(app, line);
                    });
                });
            };
            say("Looking for the installer tools...".into());
            let distro_again = distro.clone();
            // A panic on this thread must still clear RUNNING and answer the
            // waiting caller (PKG-21).
            let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                let env = Environment::detect(&distro);
                remember_linux(&distro, env.linux.as_ref());
                let family = env
                    .linux
                    .as_ref()
                    .map(|l| l.family().to_string())
                    .unwrap_or_default();
                let req = Request::new(project, s, targets);
                let out_dir = req.out_dir.clone();
                match build::plan(&req, &env) {
                    Err(errors) => {
                        for e in &errors {
                            say(format!("[Installer Error] {e}"));
                        }
                        Ended {
                            outcome: build::Outcome::default(),
                            unavailable: Vec::new(),
                            errors,
                            out_dir,
                            family,
                            distro,
                        }
                    }
                    Ok(plan) => {
                        let outcome =
                            build::execute(&req, &env, &plan, &mut build::SystemRunner, &mut |l| {
                                say(l.to_string())
                            });
                        Ended {
                            outcome,
                            unavailable: plan.unavailable.clone(),
                            errors: Vec::new(),
                            out_dir,
                            family,
                            distro,
                        }
                    }
                }
            }))
            .unwrap_or_else(|_| Ended {
                outcome: build::Outcome::default(),
                unavailable: Vec::new(),
                errors: vec!["the deployment stopped unexpectedly (internal error)".into()],
                out_dir: std::path::PathBuf::new(),
                family: String::new(),
                distro: distro_again,
            });
            let text = summary(&ended);
            sender.queue(move |app| {
                RUNNING.store(false, std::sync::atomic::Ordering::SeqCst);
                let waiter = WAITERS.with(|w| {
                    let mut w = w.borrow_mut();
                    let i = w.iter().position(|(j, _)| *j == job)?;
                    Some(w.remove(i).1)
                });
                let ok = ended.errors.is_empty()
                    && ended.outcome.failed.is_empty()
                    && !ended.outcome.made.is_empty();
                app.with_taken_as::<Ide, _>(me, |app, ide| {
                    let n = ended.outcome.made.len();
                    let status = if ok {
                        format!("Deployment done: {n} made, in {}.", ended.out_dir.display())
                    } else {
                        format!(
                            "Deployment ended: {n} made, {} failed, {} skipped (see Messages).",
                            ended.outcome.failed.len(),
                            ended.unavailable.len()
                        )
                    };
                    ide.add_message(app, status.clone(), None);
                    ide.set_status(app, status);
                    if interactive {
                        if n > 0
                            && std::env::var_os("FINAL_FORGE_NO_BROWSER").is_none()
                            && ide.settings_file.is_some()
                        {
                            ccl::utils::open_document(&ended.out_dir.to_string_lossy());
                        }
                        ide.offer_missing_tools(app, &ended);
                    }
                });
                if let Some(w) = waiter {
                    w(app, if ok { Ok(text) } else { Err(text) });
                }
            });
        });
        true
    }

    /// Offers the tools a build missed: Inno Setup and WiX by their
    /// recipes, the Linux tools by their install command in WSL.
    pub fn offer_missing_tools(&mut self, app: &mut App, e: &Ended) {
        for (t, m) in &e.unavailable {
            let Method::Missing { tool, hint } = m else {
                continue;
            };
            let intro = format!("{} needs {tool}.", t.label());
            match tool.as_str() {
                "Inno Setup" => {
                    self.install_recipe(app, "innosetup", &intro, Some(Box::new(|ide: &mut Ide, app: &mut App, ok| {
                        ide.set_status(app, if ok { "Inno Setup is installed: Project > Deployment builds the setup now." } else { "Inno Setup is still not found (see Output)." });
                    })));
                    return;
                }
                "WiX" => {
                    self.install_recipe(
                        app,
                        "wix",
                        &intro,
                        Some(Box::new(|ide: &mut Ide, app: &mut App, ok| {
                            ide.set_status(
                                app,
                                if ok {
                                    "WiX is installed: Project > Deployment builds the .msi now."
                                } else {
                                    "WiX is still not found (see Output; it needs the .NET SDK)."
                                },
                            );
                        })),
                    );
                    return;
                }
                _ => {
                    let Some(cmd) = dtools::linux_install_command(tool, &e.family) else {
                        self.add_message(app, format!("{intro} Install it: {hint}"), None);
                        continue;
                    };
                    let place = if cfg!(windows) {
                        if e.distro.is_empty() {
                            "WSL".to_string()
                        } else {
                            format!("WSL ({})", e.distro)
                        }
                    } else {
                        "Linux".to_string()
                    };
                    let r = app.message_dlg("Deployment", &format!("{intro}\n\nFinal Forge can install it in {place} by running:\n\n  {cmd}\n\nInstall now?"), MsgDlgType::Confirmation, MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]));
                    if r == ModalResult::Yes {
                        self.run_linux_install(app, cmd, e.distro.clone());
                    }
                    return;
                }
            }
        }
    }

    /// Runs a Linux tool's install command (in WSL on Windows) on a worker,
    /// its lines in the Messages pane.  `sudo` without a terminal fails:
    /// then the Terminal pane is the place, and the command is shown.
    pub fn run_linux_install(&mut self, app: &mut App, cmd: String, distro: String) {
        self.show_bottom_page(app, self.messages_page);
        self.add_message(app, format!("Installing: {cmd}"), None);
        let (sender, me) = (app.sender(), self.me());
        std::thread::spawn(move || {
            // sudo -n: never wait for a password nobody can type.
            let line = cmd.replace("sudo ", "sudo -n ");
            let (program, args) = match crate::remote::wsl::wsl_exe() {
                Some(w) => (w, build::wsl_args(&distro, &line)),
                None => (PathBuf::from("bash"), vec!["-lc".to_string(), line]),
            };
            let mut lines = Vec::new();
            let r = <build::SystemRunner as build::Runner>::run(
                &mut build::SystemRunner,
                Path::new(&program),
                &args,
                None,
                &[("MSYS_NO_PATHCONV".into(), "1".into())],
                &mut |l| lines.push(l.to_string()),
            );
            sender.queue(move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| {
                    for l in lines {
                        ide.add_message(app, format!("  {l}"), None);
                    }
                    let text = match r {
                        Ok(()) => "Installed: Project > Deployment builds with it now.".to_string(),
                        Err(_) if cmd.contains("sudo") => format!("It needs your password: run it in the Terminal pane (a WSL terminal): {cmd}"),
                        Err(e) => format!("Could not install it ({e}): {cmd}"),
                    };
                    ide.add_message(app, text.clone(), None);
                    ide.set_status(app, text);
                });
            });
        });
    }
}

/// `settings` with the JSON object `patch` merged in (objects key by key,
/// other values replaced): the assistant's `set_installer_settings`.
pub fn merge_settings(
    s: &InstallerSettings,
    patch: &serde_json::Value,
) -> Result<InstallerSettings, String> {
    fn merge(a: &mut serde_json::Value, b: &serde_json::Value) {
        match (a, b) {
            (serde_json::Value::Object(a), serde_json::Value::Object(b)) => {
                for (k, v) in b {
                    // snake_case keys too (app_name for app-name).
                    let key = k.replace('_', "-");
                    merge(a.entry(key).or_insert(serde_json::Value::Null), v);
                }
            }
            (a, b) => *a = b.clone(),
        }
    }
    let patch = match patch {
        serde_json::Value::String(t) => {
            serde_json::from_str(t).map_err(|e| format!("settings is not JSON: {e}"))?
        }
        v => v.clone(),
    };
    if !patch.is_object() {
        return Err("settings must be a JSON object (keys as in the TOML: app-name, targets, linux.categories...)".into());
    }
    let mut v = serde_json::to_value(s).map_err(|e| e.to_string())?;
    merge(&mut v, &patch);
    serde_json::from_value(v).map_err(|e| format!("the settings do not fit: {e}"))
}
