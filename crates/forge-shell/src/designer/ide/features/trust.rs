//! Workspace trust: Restricted Mode for folders the user has not trusted.
//!
//! A folder the IDE opens is *restricted* until it is trusted (rules in
//! `workflow::trust`).  In Restricted Mode the IDE edits, searches and navigates, but runs
//! nothing a project's own files define.  Refused: Run (F9, F7 builds, release builds), run
//! configurations, tasks, debugging, test runs and coverage, Clippy, profiling, dev
//! containers and remote builds, installers, `go generate`, Run in Terminal.  rust-analyzer
//! keeps working with build scripts and proc macros turned off (both run project code) and
//! is restarted with them on when the folder is trusted.
//!
//! The user sees a banner at the top of the editor area (Trust Folder & Continue, Trust
//! Parent Folder, Stay in Restricted Mode, Learn more) when the folder holds executable
//! project configuration or when a command was refused, and a "Restricted Mode" status bar
//! item.  File > Workspace Trust... lists the trusted folders and removes them.  A refusal
//! says so in the status line and Messages; it never fails silently.
//!
//! Trusted without asking: folders under a trusted folder, the scratch project, projects the
//! IDE just made, every folder when `security.workspace_trust.enabled` is `false` (Tools >
//! Options > Security), and, for tests and tools in debug builds, every folder when
//! `FINAL_FORGE_TRUST_ALL=1` ([`Ide::set_trust_all`]).

use std::path::{Path, PathBuf};

use super::*;
use crate::workflow::trust as rules;
use ccl::stdctrls::Label;

pub const MANAGE: &str = "Trust.Manage";
pub const TRUST_FOLDER: &str = "Trust.TrustFolder";
pub const TRUST_PARENT: &str = "Trust.TrustParent";
pub const STAY: &str = "Trust.StayRestricted";
pub const LEARN: &str = "Trust.LearnMore";
const STATUS: &str = "trust";

/// What an agent that tries to change trust is told.
pub const USER_ONLY: &str = "Only the user can change which folders are trusted: ask the user to click Trust in the banner, or to use File > Workspace Trust.";

/// Refuses the commands that change trust to an agent, before the user is asked about them.
pub fn refuse_agent_command(cmd: IdeCommand) -> Result<(), String> {
    match cmd {
        IdeCommand::Ext(ExtCommand(TRUST_FOLDER | TRUST_PARENT | MANAGE)) => Err(USER_ONLY.into()),
        _ => Ok(()),
    }
}
const BANNER_HEIGHT: i32 = 62;
const BANNER_TEXT: i32 = 26;

/// What a command id does that Restricted Mode refuses (`None`: allowed).
pub fn restricted_command(id: &str) -> Option<&'static str> {
    Some(match id {
        "Run.RunConfiguration" | "Run.Profile" | "Run.ProfileSamply" => {
            "Running a run configuration"
        }
        "Run.RunTask" | "Run.RerunTask" => "Running a task",
        "Debug.Start"
        | "Debug.Attach"
        | "Debug.RunWithoutDebugging"
        | "Debug.Restart"
        | "Test.DebugAtCursor"
        | "Test.DebugSelected" => "Debugging",
        "Test.RunAll"
        | "Test.RunAtCursor"
        | "Test.RunFailed"
        | "Test.RunFile"
        | "Test.RunSelected"
        | "Test.RunWithCoverage"
        | "Test.RerunOnSave" => "Running tests",
        "Lint.RunClippy" | "Lint.FixAll" | "Lint.FixFile" => "Running Clippy",
        "Remote.ReopenInContainer" | "Remote.RebuildContainer" => "Opening the dev container",
        "Remote.Build" | "Remote.Run" | "Remote.Debug" | "Wsl.Build" | "Wsl.Run" | "Wsl.Debug" => {
            "Building and running remotely"
        }
        "Terminal.RunProject" | "Terminal.RunSelection" => "Running the project in a terminal",
        "Tour.RunLesson" | "Tour.CheckLesson" => "Running a lesson",
        "Help.Rebuild" => "Building the help",
        "Problems.AnalyzeProject" => "Analyzing the whole project",
        "Go.Generate" => "Running go generate",
        "Haskell.Repl" | "Haskell.Bench" | "Haskell.BuildAll" | "Haskell.TestAll"
        | "Haskell.Update" => "Running Cabal or Stack",
        "OCaml.DuneBuild"
        | "OCaml.DuneBuildAll"
        | "OCaml.DuneExec"
        | "OCaml.DuneTest"
        | "OCaml.DuneTestWatch"
        | "OCaml.OpamDeps" => "Running dune or opam",
        "Cpp.CMakeConfigure" | "Cpp.CTest" => "Running CMake",
        "Craw.RunInterpreted" | "Craw.DebugFile" | "Craw.Repl" => "Running Craw code",
        "Docs.Project" => "Building the documentation",
        "Go.Profile" => "Profiling",
        "RunTarget.RunOnEmulator" => "Running on the emulator",
        _ => return None,
    })
}

/// The built-in commands Restricted Mode refuses.
pub fn restricted_builtin(cmd: IdeCommand) -> Option<&'static str> {
    match cmd {
        IdeCommand::RunApp | IdeCommand::Compile => Some("Building and running the project"),
        IdeCommand::BuildInstaller => Some("Building the installer"),
        _ => None,
    }
}

#[derive(Clone, Copy)]
struct Banner {
    panel: Handle<Panel>,
    text: Handle<Label>,
    trust: Handle<Button>,
    parent: Handle<Button>,
}

/// Whether `dir` does not exist or holds nothing (TRUST-27: a project the IDE makes there is
/// trusted without a question only then).
pub fn folder_is_empty(dir: &Path) -> bool {
    !dir.exists() || std::fs::read_dir(dir).is_ok_and(|mut d| d.next().is_none())
}

/// Places "Trust Parent Folder" must never trust: the home folder and the usual landing
/// places of downloads and temporary projects (TRUST-23).
fn never_trust_as_parent() -> Vec<PathBuf> {
    let mut v = vec![
        std::env::temp_dir(),
        PathBuf::from("/tmp"),
        PathBuf::from("/var/tmp"),
    ];
    let mut homes = Vec::new();
    if let Some(h) = crate::lang::home_dir() {
        homes.push(h);
    }
    for var in ["USERPROFILE", "PUBLIC"] {
        if let Some(p) = std::env::var_os(var) {
            homes.push(PathBuf::from(p));
        }
    }
    for h in homes {
        for sub in ["Downloads", "Desktop", "Documents"] {
            v.push(h.join(sub));
        }
        v.push(h);
    }
    v
}

/// Tests and tools: every folder counts as trusted unless [`Ide::set_trust_all`] says otherwise.
fn default_trust_all() -> bool {
    cfg!(test)
        || (cfg!(debug_assertions)
            && std::env::var("FINAL_FORGE_TRUST_ALL").is_ok_and(|v| v == "1"))
}

/// Trust is off altogether (tests and tools, or the setting): every folder counts as trusted.
/// Needs no feature slot (TRUST-25): a feature's slot is empty while the feature runs.
fn bypass(ide: &Ide) -> bool {
    ide.trust_all.unwrap_or_else(default_trust_all)
        || ide.feature_setting(rules::SETTING_ENABLED) == Some("false")
}

/// Whether `dir` is under a trusted folder or the IDE's scratch project.
fn covered(ide: &Ide, dir: &Path) -> bool {
    let scratch = Ide::scratch_dir();
    rules::covers_resolved(&trusted_folders(ide), dir, rules::CASE_INSENSITIVE)
        || rules::covers_resolved(
            &[scratch.to_string_lossy().into_owned()],
            dir,
            rules::CASE_INSENSITIVE,
        )
}

/// Whether the IDE's open folder may run what it defines.
fn evaluate(ide: &Ide) -> bool {
    if bypass(ide) {
        return true;
    }
    match ide.project_root.as_deref() {
        None => true,
        Some(root) => covered(ide, root),
    }
}

#[derive(Default)]
pub struct TrustFeature {
    /// The folder a refusal was for when it is not the open project (a form of another
    /// project, TRUST-04): "Trust Folder & Continue" trusts it.
    refused_dir: Option<PathBuf>,
    /// What the last evaluation said about trust as a whole (to notice a change and send
    /// [`IdeEvent::TrustChanged`]).
    last_state: Option<(bool, Vec<String>)>,
    banner: Option<Banner>,
    /// "Stay in Restricted Mode" hides the banner until the next refusal or project.
    dismissed: bool,
    /// What the last evaluation said (to notice a change).
    was_trusted: Option<bool>,
    /// What the last evaluation said about each root of the window (TRUST-26), to stop the
    /// parked language servers of a root whose trust changed.
    root_trust: std::collections::HashMap<PathBuf, bool>,
    /// The executable configuration found in the folder.
    found: Vec<&'static str>,
    /// The banner's full text (its tooltip and accessible name).
    detail: String,
    /// What was refused, newest last (tests read it).
    pub refusals: Vec<String>,
}

impl TrustFeature {
    pub fn new() -> Self {
        TrustFeature::default()
    }

    /// The state changed (a project opened, a decision made, a setting changed): status item,
    /// banner, the analysis restriction and rust-analyzer follow.
    fn apply(&mut self, ide: &mut Ide, app: &mut App, new_project: bool) {
        let trusted = evaluate(ide);
        rules::set_restricted(!trusted);
        let flipped = self.was_trusted.is_some_and(|w| w != trusted);
        self.was_trusted = Some(trusted);
        let has_root = ide.project_root.is_some();
        ide.set_status_item(
            app,
            STATUS,
            if trusted || !has_root {
                ""
            } else {
                "Restricted Mode"
            },
        );
        if new_project {
            self.dismissed = false;
            self.refused_dir = None;
            self.found = ide
                .project_root
                .as_deref()
                .map(rules::executable_config)
                .unwrap_or_default();
            self.add_workspace_tool_paths(ide);
        }
        let show = !trusted && has_root && !self.dismissed && !self.found.is_empty();
        self.show_banner(ide, app, show);
        if !trusted && has_root && new_project && !self.found.is_empty() {
            ide.set_status(
                app,
                "Restricted Mode: this folder defines tasks or build steps; nothing runs until you trust it (the banner above the editor).",
            );
        }
        self.parked_servers_follow_trust(ide, app);
        let state = (bypass(ide), trusted_folders(ide));
        let changed = self
            .last_state
            .as_ref()
            .is_some_and(|(b, f)| *b != state.0 || *f != state.1)
            // A project switch is not a trust change: its own opening starts what it needs.
            || (flipped && !new_project);
        self.last_state = Some(state);
        if changed {
            // The one trust-change event (TRUST-03, FEATA-01, LANG-01): features start or
            // stop what depends on trust.
            ide.feature_event(app, &IdeEvent::TrustChanged);
            // DB-04: live data follows trust.
            ide.apply_live_data(app);
            if flipped && !new_project {
                // Language servers start (trusted) or stop (restricted) for the folder.
                ide.project_changed(app);
            } else {
                ide.lsp_trust_changed();
            }
        }
    }

    /// TRUST-26: a root whose trust changed stops its parked language servers (they start
    /// again with the right mode when next needed); a mere change of the active root, or a
    /// root whose trust did not change, restarts nothing.
    fn parked_servers_follow_trust(&mut self, ide: &mut Ide, app: &mut App) {
        let now: std::collections::HashMap<PathBuf, bool> = ide
            .roots()
            .iter()
            .map(|r| (r.path.clone(), ide.path_trusted(&r.path)))
            .collect();
        let before = std::mem::replace(&mut self.root_trust, now.clone());
        let changed: Vec<PathBuf> = now
            .into_iter()
            .filter(|(p, t)| before.get(p).is_some_and(|b| b != t))
            .map(|(p, _)| p)
            .collect();
        if !changed.is_empty() {
            let stopped = ide.lsp_roots_trust_changed(&changed);
            ide.fail_replies(app, stopped);
        }
    }

    /// TRUST-03: a workspace file that names language-server or toolchain programs is a reason
    /// for the banner.
    fn add_workspace_tool_paths(&mut self, ide: &Ide) {
        if ide.workspace().file.is_some() && ide.workspace_names_tool_paths() {
            self.found.push("workspace tool paths");
        }
    }

    fn ensure_banner(&mut self, ide: &Ide, app: &mut App) -> Option<Banner> {
        if let Some(b) = self.banner.filter(|b| app.exists(b.panel.id())) {
            return Some(b);
        }
        let editor = ide.editor_pages?;
        let centre = app.control(editor.id())?.ctl().parent()?;
        let me = ide.me();
        let panel = app.create_control::<Panel>(Some(me), centre);
        {
            let p = &mut app[panel];
            p.ctl.set_align(Align::Top);
            p.ctl.set_bounds(0, 0, 600, BANNER_HEIGHT);
            p.bevel_outer = BevelKind::None;
            // The system notice colors follow the theme (a fixed cream was unreadable in dark).
            p.ctl.set_color(Color::System(SystemColor::InfoBk));
            p.ctl.set_visible(false);
            p.ctl.set_accessible_name("Restricted Mode notice");
        }
        let ide_id = ide.component_id();
        // The message on top, the buttons in a row under it (a narrow window never cuts the text).
        let text = app.create_control::<Label>(Some(me), panel.id());
        app[text].ctl.set_align(Align::Top);
        app[text].ctl.set_height(BANNER_TEXT);
        app[text].set_caption("");
        let notice_font = Font {
            color: Color::System(SystemColor::InfoText),
            ..app[text].ctl.font().clone()
        };
        app[text].ctl.set_font(notice_font);
        let row = app.create_control::<Panel>(Some(me), panel.id());
        app[row].ctl.set_align(Align::Client);
        app[row].bevel_outer = BevelKind::None;
        app[row].ctl.set_color(Color::System(SystemColor::InfoBk));
        let make = |app: &mut App, caption: &str, width: i32, cmd: &'static str| {
            let b = app.create_control::<Button>(Some(me), row.id());
            // `&&` shows one ampersand (a single one would be a mnemonic).
            app[b].ctl.set_caption(caption.replace('&', "&&"));
            app[b].ctl.set_align(Align::Left);
            // (A terminal's cells are wider than the designed widths: the caption must still fit.)
            let width = width.max(app.metrics().text_width(caption, &Font::default()) + 24);
            app[b]
                .ctl
                .set_bounds(0, 0, width, BANNER_HEIGHT - BANNER_TEXT);
            app[b].ctl.set_accessible_name(caption);
            app[b].on_click.set(move |app, sender, _| {
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    features::with_feature::<TrustFeature, _>(app, ide_id, |f, ide, app| {
                        f.run_command(ide, app, cmd)
                    });
                });
            });
            b
        };
        let trust = make(app, "Trust Folder & Continue", 180, TRUST_FOLDER);
        let parent = make(app, "Trust Parent Folder", 150, TRUST_PARENT);
        make(app, "Stay in Restricted Mode", 180, STAY);
        make(app, "Learn more", 100, LEARN);
        let b = Banner {
            panel,
            text,
            trust,
            parent,
        };
        self.banner = Some(b);
        Some(b)
    }

    fn show_banner(&mut self, ide: &Ide, app: &mut App, show: bool) {
        if !show && self.banner.is_none() {
            return;
        }
        let Some(b) = self.ensure_banner(ide, app) else {
            return;
        };
        if show {
            let shown_dir = self.refused_dir.as_deref().or(ide.project_root.as_deref());
            let folder = match (self.refused_dir.as_deref(), shown_dir) {
                (Some(d), _) => d.display().to_string(),
                (None, Some(r)) => r
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                _ => String::new(),
            };
            app[b.trust].ctl.set_hint(match shown_dir {
                Some(d) => format!("Trust {}", d.display()),
                None => String::new(),
            });
            app[b.trust].ctl.set_show_hint(true);
            // The parent button says which folder it trusts, and is off when that would be
            // the home folder, Downloads, the temp folder or a root (TRUST-23).
            let parent_dir =
                shown_dir.and_then(|d| rules::parent_to_trust(d, &never_trust_as_parent()));
            app[b.parent].ctl.set_enabled(parent_dir.is_some());
            let parent_hint = match &parent_dir {
                Some(p) => format!("Trust {} and every folder in it", p.display()),
                None => "This folder has no parent that is safe to trust".to_string(),
            };
            app[b.parent].ctl.set_hint(parent_hint.clone());
            app[b.parent].ctl.set_show_hint(true);
            app[b.parent].ctl.set_accessible_name(&parent_hint);
            let found = if self.found.is_empty() {
                String::new()
            } else {
                format!(" It defines: {}.", self.found.join(", "))
            };
            let text = format!(
                "  Restricted Mode: \"{folder}\" is not trusted, so builds, runs, tasks and dev containers are off."
            );
            let full = format!("{}{found}", text.trim());
            self.detail = full.clone();
            app[b.text].set_caption(&text);
            app[b.text].ctl.set_hint(full.clone());
            app[b.text].ctl.set_show_hint(true);
            app[b.text].ctl.set_accessible_name(&full);
        }
        app[b.panel].ctl.set_visible(show);
    }

    /// Whether the banner shows (tests).
    pub fn banner_visible(&self, app: &App) -> bool {
        self.banner.is_some_and(|b| {
            app.get::<Panel>(b.panel.id())
                .is_some_and(|p| p.ctl.visible())
        })
    }

    /// The banner's full text (tests).
    pub fn banner_text(&self, _app: &App) -> String {
        self.detail.clone()
    }

    /// The banner's Trust Folder & Continue button (tests click it).
    pub fn trust_button(&self) -> Option<ComponentId> {
        self.banner.map(|b| b.trust.id())
    }

    /// The command was refused: say so, and show the banner with its Trust action.
    fn refuse(&mut self, ide: &mut Ide, app: &mut App, what: &str, dir: Option<&Path>) {
        self.refusals.push(what.to_string());
        // A refusal for another folder than the open project (a form of another project).
        self.refused_dir = dir
            .filter(|d| {
                ide.project_root
                    .as_deref()
                    .is_none_or(|r| !crate::designer::workspace::same_path(r, d))
            })
            .map(Path::to_path_buf);
        let text = match &self.refused_dir {
            Some(d) => format!(
                "Restricted Mode: {what} is off until you trust {}. Choose Trust Folder & Continue in the banner, or File > Workspace Trust.",
                d.display()
            ),
            None => format!(
                "Restricted Mode: {what} is off until you trust this folder. Choose Trust Folder & Continue in the banner, or File > Workspace Trust."
            ),
        };
        ide.set_status(app, text.clone());
        ide.add_message(app, format!("[Trust] {text}"), None);
        self.dismissed = false;
        if self.found.is_empty()
            && let Some(root) = self.refused_dir.as_deref().or(ide.project_root.as_deref())
        {
            self.found = rules::executable_config(root);
        }
        self.show_banner(ide, app, true);
    }

    /// Whether the user, not an agent, set off what runs now; when not, says so.  Every change of
    /// trust passes here, whatever led to it: a button, a key, a menu, the palette, a dialog.
    fn user_acts(&self, ide: &mut Ide, app: &mut App) -> bool {
        let gate = ide.assistant.gate.clone();
        if !crate::designer::ide::mcp_tools::is_agent_input(app, &gate) {
            return true;
        }
        gate.trust_refused
            .store(true, std::sync::atomic::Ordering::SeqCst);
        ide.set_status(app, USER_ONLY);
        ide.add_message(
            app,
            format!("[Trust] Refused to an agent. {USER_ONLY}"),
            None,
        );
        false
    }

    fn run_command(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        if matches!(cmd, TRUST_FOLDER | TRUST_PARENT | MANAGE) && !self.user_acts(ide, app) {
            return;
        }
        match cmd {
            TRUST_FOLDER => {
                if let Some(root) = self.refused_dir.take().or_else(|| ide.project_root.clone())
                    && self.trust(ide, app, &root)
                {
                    ide.set_status(
                        app,
                        format!("Trusted {}: running and building are on.", root.display()),
                    );
                }
            }
            TRUST_PARENT => {
                let never = never_trust_as_parent();
                let parent = self
                    .refused_dir
                    .as_deref()
                    .or(ide.project_root.as_deref())
                    .and_then(|d| rules::parent_to_trust(d, &never));
                match parent {
                    Some(p) => {
                        let r = app.message_dlg(
                            "Workspace Trust",
                            &format!(
                                "Trust {} and every folder in it? Projects you put there later will run without asking.",
                                p.display()
                            ),
                            MsgDlgType::Confirmation,
                            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
                        );
                        if r != ModalResult::Yes {
                            return;
                        }
                        if !self.trust(ide, app, &p) {
                            return;
                        }
                        self.refused_dir = None;
                        ide.set_status(
                            app,
                            format!("Trusted {} and every folder in it.", p.display()),
                        );
                    }
                    None => ide.set_status(
                        app,
                        "This folder has no parent that is safe to trust; use Trust Folder & Continue.",
                    ),
                }
            }
            STAY => {
                self.dismissed = true;
                self.apply(ide, app, false);
                ide.set_status(
                    app,
                    "Staying in Restricted Mode: editing works, nothing from the project runs.",
                );
            }
            LEARN => ide.open_help_page(app, "settings"),
            MANAGE => self.manage(ide, app),
            _ => {}
        }
    }

    /// Trusts `path`; whether it did (an agent's input never does).
    fn trust(&mut self, ide: &mut Ide, app: &mut App, path: &Path) -> bool {
        if !self.user_acts(ide, app) {
            return false;
        }
        let shown = path.to_string_lossy().into_owned();
        ide.set_feature_setting(
            app,
            &rules::entry_key(&shown, rules::CASE_INSENSITIVE),
            shown,
        );
        self.apply(ide, app, false);
        true
    }

    /// File > Workspace Trust...: the trusted folders, removable.
    fn manage(&mut self, ide: &mut Ide, app: &mut App) {
        let before = trusted_folders(ide);
        let current = match ide.project_root.as_deref() {
            None => "No folder is open.".to_string(),
            Some(r) if evaluate(ide) => format!("{} is trusted.", r.display()),
            Some(r) => format!("{} is in Restricted Mode.", r.display()),
        };
        let Some(after) = manage_dialog(app, before.clone(), &current) else {
            return;
        };
        for gone in before.iter().filter(|b| !after.contains(b)) {
            self.untrust(ide, app, gone);
        }
        self.apply(ide, app, false);
    }

    fn untrust(&mut self, ide: &mut Ide, app: &mut App, path: &str) {
        if !self.user_acts(ide, app) {
            return;
        }
        ide.set_feature_setting(app, &rules::entry_key(path, rules::CASE_INSENSITIVE), "");
    }
}

/// The folders the user trusted, as shown (settings `trust.folder.*`).
pub fn trusted_folders(ide: &Ide) -> Vec<String> {
    let mut v: Vec<String> = ide
        .settings
        .features
        .0
        .iter()
        .filter(|(k, _)| k.starts_with(rules::FOLDER_PREFIX))
        .map(|(_, v)| v.clone())
        .collect();
    v.sort();
    v
}

impl Ide {
    /// Whether the open folder may run what its files define (it is trusted, or trust is off).
    pub fn workspace_trusted(&self) -> bool {
        evaluate(self)
    }

    /// Whether `dir` may run what its files define, whatever folder is open (TRUST-04): trust
    /// is off, or `dir` is under a trusted folder or the scratch project.  A folder that is
    /// under no trusted folder is not trusted, also when no project is open.
    pub fn path_trusted(&self, dir: &Path) -> bool {
        bypass(self) || covered(self, dir)
    }

    /// Like [`Ide::require_workspace_trust`], for the folder that is about to run: `true` to
    /// go on; `false`: Restricted Mode refused (status, Messages line, banner naming `dir`).
    pub fn require_trust_for(&mut self, app: &mut App, dir: &Path, what: &str) -> bool {
        if self.path_trusted(dir) {
            return true;
        }
        let shown = self
            .with_feature::<TrustFeature, _>(app, |f, ide, app| f.refuse(ide, app, what, Some(dir)))
            .is_some();
        if !shown {
            self.set_status(
                app,
                format!(
                    "Restricted Mode: {what} is off until you trust {}.",
                    dir.display()
                ),
            );
        }
        false
    }

    /// Whether the workspace file names language-server or toolchain programs (TRUST-03).
    pub(crate) fn workspace_names_tool_paths(&self) -> bool {
        use forge_core::designer::roots::{EXTRAS_KEY, LEGACY_EXTRAS_KEY};
        let prefixes = [
            format!("{EXTRAS_KEY}.server."),
            format!("{EXTRAS_KEY}.toolchain."),
            format!("{LEGACY_EXTRAS_KEY}.server."),
            format!("{LEGACY_EXTRAS_KEY}.toolchain."),
        ];
        let named = |m: &std::collections::BTreeMap<String, serde_json::Value>| {
            m.keys()
                .any(|k| prefixes.iter().any(|p| k.starts_with(p.as_str())))
        };
        named(&self.workspace.settings) || self.workspace.roots.iter().any(|r| named(&r.settings))
    }

    /// The gate every action that runs project-defined content passes: `true` to go on;
    /// `false`: Restricted Mode refused (`what` says what), with the status line, a Messages
    /// line and the banner's Trust action shown.
    pub fn require_workspace_trust(&mut self, app: &mut App, what: &str) -> bool {
        if self.workspace_trusted() {
            return true;
        }
        let shown = self
            .with_feature::<TrustFeature, _>(app, |f, ide, app| f.refuse(ide, app, what, None))
            .is_some();
        if !shown {
            self.set_status(
                app,
                format!("Restricted Mode: {what} is off until you trust this folder."),
            );
        }
        false
    }

    /// Tests and tools: with `all` every folder counts as trusted (the default of
    /// `final_forge::open_ide` in debug builds); without it trust is enforced as in the product.
    pub fn set_trust_all(&mut self, app: &mut App, all: bool) {
        self.trust_all = Some(all);
        self.with_feature::<TrustFeature, _>(app, |f, ide, app| f.apply(ide, app, false));
    }

    /// A project the IDE just made: its folder is trusted without asking.
    pub fn trust_created_folder(&mut self, app: &mut App, dir: &Path) {
        if rules::covers_resolved(&trusted_folders(self), dir, rules::CASE_INSENSITIVE) {
            return;
        }
        let shown = dir.to_string_lossy().into_owned();
        self.set_feature_setting(
            app,
            &rules::entry_key(&shown, rules::CASE_INSENSITIVE),
            shown,
        );
    }

    /// Before a project is shown (`set_project_root`): the analysis restriction is right when
    /// its language server starts.
    pub(crate) fn trust_prepare(&self) {
        rules::set_restricted(!self.workspace_trusted());
    }

    /// The trusted folders and the removal of one (the Trust Manager's model).
    pub fn trusted_folders(&self) -> Vec<String> {
        trusted_folders(self)
    }

    /// Removes the trust of `path` (as `trusted_folders` lists it).
    pub fn untrust_folder(&mut self, app: &mut App, path: &str) {
        self.with_feature::<TrustFeature, _>(app, |f, ide, app| {
            f.untrust(ide, app, path);
            f.apply(ide, app, false);
        });
    }
}

impl IdeFeature for TrustFeature {
    fn id(&self) -> &'static str {
        "trust"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(MANAGE, "&Workspace Trust...")
                .menu("&File")
                .group(900),
            CommandSpec::new(TRUST_FOLDER, "Workspace Trust: Trust This Folder"),
            CommandSpec::new(TRUST_PARENT, "Workspace Trust: Trust the Parent Folder"),
            CommandSpec::new(STAY, "Workspace Trust: Stay in Restricted Mode"),
            CommandSpec::new(LEARN, "Workspace Trust: Learn More"),
        ]
    }

    fn status_items(&self) -> Vec<StatusSpec> {
        vec![StatusSpec {
            id: STATUS,
            width: 125,
        }]
    }

    fn status_clicked(&mut self, ide: &mut Ide, app: &mut App, _id: &str) {
        self.dismissed = false;
        if self.found.is_empty()
            && let Some(root) = ide.project_root.as_deref()
        {
            self.found = rules::executable_config(root);
        }
        self.show_banner(ide, app, true);
        if let Some(b) = self.banner {
            app.set_focus(b.trust.id());
        }
    }

    fn options_pages(&self) -> Vec<Box<dyn OptionsPage>> {
        vec![Box::<SecurityOptions>::default()]
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        self.run_command(ide, app, cmd);
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::ProjectOpened(_) | IdeEvent::ActiveRootChanged(_) => {
                self.apply(ide, app, true)
            }
            IdeEvent::ProjectClosed(_) => {
                rules::set_restricted(false);
                self.was_trusted = None;
                self.root_trust.clear();
                self.show_banner(ide, app, false);
                ide.set_status_item(app, STATUS, "");
            }
            IdeEvent::SettingsFileAttached | IdeEvent::SettingsChanged => {
                self.apply(ide, app, false)
            }
            _ => {}
        }
    }
}

#[derive(Default)]
struct SecurityOptions {
    enabled: Option<Handle<ccl::stdctrls::CheckBox>>,
}

impl OptionsPage for SecurityOptions {
    fn caption(&self) -> &str {
        "Security"
    }

    fn build(&mut self, app: &mut App, page: &mut OptionsPageBuilder, values: &FeatureSettings) {
        page.group(app, "Workspace trust");
        self.enabled = Some(page.check(
            app,
            "Ask before running what a folder defines (Restricted Mode)",
            values.get(rules::SETTING_ENABLED) != Some("false"),
        ));
        page.note(
            app,
            "Off, every folder counts as trusted. On, a folder you have not trusted can be edited but its run configurations, tasks, builds, tests, debugging and dev containers are off. File > Workspace Trust lists the trusted folders.",
        );
    }

    fn apply(&mut self, app: &App, values: &mut FeatureSettings) {
        if let Some(c) = self.enabled {
            values.set(
                rules::SETTING_ENABLED,
                if app[c].checked() { "" } else { "false" },
            );
        }
    }
}

/// The Trust Manager: the trusted folders with Remove; the folders left, or `None` when
/// canceled.
fn manage_dialog(app: &mut App, entries: Vec<String>, current: &str) -> Option<Vec<String>> {
    use std::cell::RefCell;
    use std::rc::Rc;
    let left = Rc::new(RefCell::new(entries));
    let f = app.create_form::<Form>();
    {
        let form = &mut app[f];
        form.form.set_caption("Workspace Trust");
        form.form.ctl.set_size(620, 380);
        form.form.set_position(Position::MainFormCenter);
        form.form.set_border_style(FormBorderStyle::Dialog);
    }
    let me = f.id();
    let status = app.create_control::<Label>(Some(me), me);
    // Two leading spaces: a label has no margin of its own (the banner does the same).
    app[status].set_caption(format!("  {current}"));
    app[status].ctl.set_align(Align::Top);
    app[status].ctl.set_height(26);
    let heading = app.create_control::<Label>(Some(me), me);
    app[heading].set_caption("  Trusted folders (a trusted folder trusts everything inside it):");
    app[heading].ctl.set_align(Align::Top);
    app[heading].ctl.set_height(26);
    if left.borrow().is_empty() {
        app[heading].set_caption("  No folder is trusted yet. The banner's Trust buttons add one.");
    }
    let bottom = app.create_control::<Panel>(Some(me), me);
    app[bottom].ctl.set_align(Align::Bottom);
    app[bottom].ctl.set_height(44);
    app[bottom].bevel_outer = BevelKind::None;
    let button = |app: &mut App, text: &str, x: i32| {
        let b = app.create_control::<Button>(Some(me), bottom.id());
        app[b].ctl.set_caption(text);
        app[b].ctl.set_accessible_name(text);
        app[b].ctl.set_bounds(x, 9, 96, 26);
        b
    };
    let remove = button(app, "Remove", 10);
    let ok = button(app, "OK", 420);
    let cancel = button(app, "Cancel", 518);
    app[ok].modal_result = ModalResult::Ok;
    app[ok].default = true;
    app[cancel].modal_result = ModalResult::Cancel;
    app[cancel].cancel = true;
    let list = app.create_control::<ListBox>(Some(me), me);
    app[list].ctl.set_align(Align::Client);
    app[list].ctl.set_accessible_name("Trusted folders");
    app[list].items_mut().set_from_vec(left.borrow().clone());
    app[remove].ctl.set_enabled(!left.borrow().is_empty());
    {
        let left = left.clone();
        app[remove].on_click.set(move |app, _, _| {
            let i = app[list].item_index();
            if i < 0 || i as usize >= left.borrow().len() {
                return;
            }
            left.borrow_mut().remove(i as usize);
            let rows = left.borrow().clone();
            app[list].items_mut().set_from_vec(rows.clone());
            app[remove].ctl.set_enabled(!rows.is_empty());
        });
    }
    app.sync();
    let r = app.show_modal(me);
    app.destroy(f);
    (r == ModalResult::Ok).then(|| left.take())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restricted_commands_name_what_they_do() {
        assert_eq!(restricted_command("Run.RunTask"), Some("Running a task"));
        assert!(restricted_command("Remote.ReopenInContainer").is_some());
        assert!(restricted_command("Debug.Start").is_some());
        assert!(restricted_command("Test.RunAll").is_some());
        // FEATB-03
        assert_eq!(
            restricted_command("Tour.RunLesson"),
            Some("Running a lesson")
        );
        assert_eq!(
            restricted_command("Tour.CheckLesson"),
            Some("Running a lesson")
        );
        assert_eq!(
            restricted_command("Help.Rebuild"),
            Some("Building the help")
        );
        // Editing, navigation and source control stay available.
        for id in [
            "Git.Commit",
            "Debug.StepOver",
            "Terminal.New",
            "Remote.Show",
            "Run.EditConfigurations",
        ] {
            assert_eq!(restricted_command(id), None, "{id}");
        }
        assert!(restricted_builtin(IdeCommand::RunApp).is_some());
        assert!(restricted_builtin(IdeCommand::Save).is_none());
    }
}
