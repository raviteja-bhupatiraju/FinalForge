//! The health of the Rust installation: what to do when rust-analyzer (or
//! rustfmt, clippy) is not installed, or the installed Rust is older than
//! the project needs.
//!
//! The commonest case is rustup's proxy `rust-analyzer.exe` being there
//! while the component is not (`Unknown binary 'rust-analyzer.exe' in
//! official toolchain ...`).  The IDE says so in plain words, once, with a
//! button that fixes it: Tools > Install rust-analyzer (also what a click
//! on the status bar's "rust-analyzer missing" does) runs `rustup
//! component add` in the Messages pane and starts the server again.  A
//! build that fails because the compiler is too old gets Tools > Update
//! Rust Toolchain (`rustup update stable`) the same way.  Every message
//! also gives the command to run by hand.

use std::cell::RefCell;

use super::*;
use crate::designer::build::BuildStep;
use crate::designer::toolchain::{self, Problem, Version};

/// Tools > Install rust-analyzer: adds what is missing (rust-analyzer,
/// rustfmt, clippy) to the Rust toolchain.
pub const INSTALL: &str = "Toolchain.InstallAnalyzer";
/// Tools > Update Rust Toolchain: `rustup update stable`.
pub const UPDATE: &str = "Toolchain.Update";
/// The components missing when the user was last asked (so that the question
/// comes once, not at every start).
const PROMPTED: &str = "toolchain.prompted";
/// What the status bar says while rust-analyzer is missing (a click installs it).
pub const MISSING_PANEL: &str = "rust-analyzer missing - click to install";

type RunHook = Box<dyn Fn(&[(&'static str, Vec<String>)])>;

thread_local! {
    /// Tests: sees the commands instead of running them.
    static HOOK: RefCell<Option<RunHook>> = const { RefCell::new(None) };
}

/// Makes the fix report its commands to `hook` instead of running rustup (tests).
pub fn set_run_hook(hook: Option<RunHook>) {
    HOOK.with(|h| *h.borrow_mut() = hook);
}

#[derive(Default)]
pub struct ToolchainFeature {
    /// The components found missing (`rust-analyzer`, `rustfmt`, `clippy`).
    pub missing: Vec<&'static str>,
    /// A build said the Rust is too old.
    pub old: Option<Problem>,
    /// The fix runs: restart the language server when it is done.
    after_fix: bool,
    /// The question was asked this session.
    asked_missing: bool,
    asked_old: bool,
    /// The explanation was written this session.
    explained: bool,
    checking: bool,
}

/// Whether to ask about `missing` now: not when the set was asked about before (the setting
/// `asked` holds it) or this session.
pub fn should_ask(missing: &[&str], asked: Option<&str>, asked_this_session: bool) -> bool {
    !missing.is_empty() && !asked_this_session && asked != Some(missing.join(",").as_str())
}

impl ToolchainFeature {
    /// What the install command adds: the missing components, else all three.
    fn components(&self) -> Vec<&'static str> {
        if self.missing.is_empty() {
            vec!["rust-analyzer", "rustfmt", "clippy"]
        } else {
            self.missing.clone()
        }
    }

    /// Confirms, then runs the fix in the Messages pane.  `update`: the toolchain too.
    fn fix(&mut self, ide: &mut Ide, app: &mut App, update: bool, confirmed: bool) {
        let components = if update {
            vec!["rust-analyzer", "rustfmt", "clippy"]
        } else {
            self.components()
        };
        let steps = toolchain::fix_commands(update, &components);
        let shown = steps
            .iter()
            .map(|(p, a)| crate::workflow::command_line(p, a))
            .collect::<Vec<_>>()
            .join(" && ");
        if !confirmed {
            let what = if update {
                "update the installed Rust to the latest stable release".to_string()
            } else {
                format!("install {} for the installed Rust", components.join(", "))
            };
            let text = format!(
                "This will {what}.\n\nIt runs: {shown}\n\nIt changes the Rust on this computer (for a WSL distribution use Tools > WSL Toolchains). The output shows in the Messages pane, and rust-analyzer starts again when it is done."
            );
            let title = if update {
                "Update Rust Toolchain"
            } else {
                "Install rust-analyzer"
            };
            if app.message_dlg(
                title,
                &text,
                MsgDlgType::Confirmation,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
            ) != ModalResult::Yes
            {
                return;
            }
        }
        self.after_fix = true;
        if HOOK.with(|h| h.borrow().as_ref().map(|h| h(&steps)).is_some()) {
            return;
        }
        let Some(rustup) = toolchain::rustup() else {
            self.after_fix = false;
            // Rust was not installed with rustup: the existing offer installs it.
            ide.offer_toolchain_install(app, crate::lang::rust(), false);
            return;
        };
        let dir = ide
            .project_root
            .clone()
            .or_else(crate::lang::home_dir)
            .unwrap_or_else(std::env::temp_dir);
        let read = || crate::workflow::tasks::line_reader(crate::workflow::tasks::Matcher::None);
        let steps: Vec<BuildStep> = steps
            .into_iter()
            .map(|(_, args)| BuildStep::Run {
                program: rustup.clone(),
                args,
                dir: dir.clone(),
                env: vec![],
                read: read(),
                on_line: None,
            })
            .collect();
        let what = if update {
            "the Rust update"
        } else {
            "the rust-analyzer installation"
        };
        if !ide.run_steps_in_messages(app, &dir, what, &shown, steps) {
            self.after_fix = false;
        }
    }

    /// Asks (once) whether to install what is missing.
    fn ask_missing(&mut self, ide: &mut Ide, app: &mut App) {
        if !should_ask(
            &self.missing,
            ide.feature_setting(PROMPTED),
            self.asked_missing,
        ) {
            return;
        }
        self.asked_missing = true;
        ide.set_feature_setting(app, PROMPTED, self.missing.join(","));
        let names = self.missing.join(", ");
        let what = if self.missing.contains(&"rust-analyzer") {
            "rust-analyzer gives completion, go to definition and error marks while you type; until it is installed Rust files are only colored."
        } else {
            "Without them Format Source and the lint warnings do not work."
        };
        let text = format!(
            "{names} {} not installed for the Rust toolchain on this computer.\n\n{what}\n\nInstall now? (It runs: rustup component add {names}. Later: Tools > Install rust-analyzer.)",
            if self.missing.len() == 1 { "is" } else { "are" }
        );
        if app.message_dlg(
            "Final Forge",
            &text,
            MsgDlgType::Confirmation,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
        ) == ModalResult::Yes
        {
            self.fix(ide, app, false, true);
        }
    }

    /// Asks (once a session) whether to update the Rust after a build failed for being too old.
    fn ask_old(&mut self, ide: &mut Ide, app: &mut App) {
        if self.asked_old {
            return;
        }
        self.asked_old = true;
        let text = "The installed Rust is older than this project needs, so it cannot be built.\n\nUpdate it now? (It runs: rustup update stable. Later: Tools > Update Rust Toolchain.)";
        if app.message_dlg(
            "Final Forge",
            text,
            MsgDlgType::Confirmation,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
        ) == ModalResult::Yes
        {
            self.fix(ide, app, true, true);
        }
    }

    /// Looks for the missing components (on a worker thread) once a Rust project is open.
    fn check(&mut self, ide: &mut Ide, app: &mut App) {
        if self.checking
            || crate::lang::of_project(
                ide.project_root
                    .as_deref()
                    .unwrap_or(std::path::Path::new("")),
            )
            .is_none_or(|l| l.id() != "rust")
        {
            return;
        }
        let Some(cargo) = toolchain::cargo() else {
            return;
        };
        self.checking = true;
        let analyzer = crate::lsp::rust_analyzer_path();
        let (sender, me) = (app.sender(), ide.component_id());
        std::thread::spawn(move || {
            let missing = toolchain::missing_components(analyzer.as_deref(), &cargo);
            sender.queue(move |app| {
                with_feature::<ToolchainFeature, _>(app, me, |f, ide, app| {
                    f.checked(ide, app, missing)
                });
            });
        });
    }

    /// The worker found these components missing.
    pub fn checked(&mut self, ide: &mut Ide, app: &mut App, missing: Vec<&'static str>) {
        self.checking = false;
        self.missing = missing;
        if self.missing.contains(&"rust-analyzer") {
            ide.set_lsp_status(app, MISSING_PANEL);
        }
        // The explanation in Output, where the failed server's messages are.
        if !self.missing.is_empty() && !self.explained {
            self.explained = true;
            let problem = Problem::ComponentMissing {
                component: self.missing[0].to_string(),
                toolchain: None,
            };
            for line in toolchain::explain(&problem, None, None) {
                ide.add_output(app, line);
            }
        }
        self.ask_missing(ide, app);
    }
}

impl IdeFeature for ToolchainFeature {
    fn id(&self) -> &'static str {
        "toolchain"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(INSTALL, "Install &rust-analyzer")
                .menu("&Tools")
                .group(41),
            CommandSpec::new(UPDATE, "Update &Rust Toolchain...")
                .menu("&Tools")
                .group(42),
        ]
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            INSTALL => self.fix(ide, app, false, false),
            UPDATE => self.fix(ide, app, true, false),
            _ => {}
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::ProjectOpened(_) | IdeEvent::ActiveRootChanged(_) => self.check(ide, app),
            IdeEvent::BuildFinished { success } if std::mem::take(&mut self.after_fix) => {
                if *success {
                    self.missing.clear();
                    self.old = None;
                    ide.add_message_line(app, "Done. Starting rust-analyzer again...");
                    ide.restart_server(app);
                } else {
                    // Failed: nothing stays "asked": the question comes again, and Tools > Install rust-analyzer retries.
                    self.asked_missing = false;
                    self.asked_old = false;
                    ide.set_feature_setting(app, PROMPTED, String::new());
                    for line in [
                        "The fix did not finish. Tools > Install rust-analyzer (or Update Rust Toolchain) tries again, or run it by hand in a terminal:",
                        "    rustup update stable",
                        "    rustup component add rust-analyzer rustfmt clippy",
                    ] {
                        ide.add_message_line(app, line);
                    }
                }
            }
            _ => {}
        }
    }
}

impl Ide {
    /// The language server could not start for this reason: said in plain words in the Output
    /// pane (once), in the status bar and the server's panel, and the question is asked (once).
    pub fn toolchain_problem(&mut self, app: &mut App, problem: Problem) {
        let component = match &problem {
            Problem::ComponentMissing { component, .. } => Some(component.clone()),
            _ => None,
        };
        if let Some(c) = component.as_deref().and_then(|c| {
            ["rust-analyzer", "rustfmt", "clippy"]
                .into_iter()
                .find(|k| *k == c)
        }) {
            self.set_lsp_status(app, MISSING_PANEL);
            self.set_status(app, toolchain::status_line(&problem));
            let lines = toolchain::explain(&problem, None, None);
            // Deferred: the question is a dialog, and this may run inside a project opening.
            let (sender, me) = (app.sender(), self.component_id());
            sender.queue(move |app| {
                with_feature::<ToolchainFeature, _>(app, me, |f, ide, app| {
                    if !f.missing.contains(&c) {
                        f.missing.push(c);
                    }
                    if !f.explained {
                        f.explained = true;
                        for line in lines {
                            ide.add_output(app, line);
                        }
                    }
                    f.ask_missing(ide, app);
                });
            });
        }
    }

    /// A line of a build's output: remembers that the Rust is too old.
    pub fn toolchain_note_line(&mut self, app: &mut App, line: &str) {
        if let Some(p @ Problem::TooOld { .. }) = toolchain::diagnose(line) {
            self.with_feature::<ToolchainFeature, _>(app, |f, _, _| {
                if f.old.is_none() {
                    f.old = Some(p);
                }
            });
        }
    }

    /// Before a Rust build: says so when the installed cargo is older than the project needs.
    pub fn toolchain_check_version(
        &mut self,
        app: &mut App,
        cargo: &std::path::Path,
        dir: &std::path::Path,
    ) {
        let ccl = std::path::PathBuf::from(crate::designer::codegen::ccl_path());
        let Some(need) = toolchain::need_of_project(dir, Some(&ccl)) else {
            return;
        };
        let Some(installed) = crate::lang::program_version(cargo, &["--version"])
            .as_deref()
            .and_then(Version::parse)
        else {
            return;
        };
        if installed < need.version {
            let problem = Problem::TooOld {
                needed: Some(need.version),
                installed: Some(installed),
            };
            for line in toolchain::explain(&problem, Some(installed), Some(&need)) {
                self.add_message_line(app, &line);
            }
            self.with_feature::<ToolchainFeature, _>(app, |f, _, _| f.old = Some(problem));
        }
    }

    /// A build failed: when it was for an old Rust, says so in plain words, and asks about updating.
    pub fn toolchain_build_failed(&mut self, app: &mut App) {
        let Some(problem) = self
            .with_feature::<ToolchainFeature, _>(app, |f, _, _| f.old.take())
            .flatten()
        else {
            return;
        };
        let installed = self
            .build_dir
            .as_deref()
            .and_then(|_| toolchain::cargo())
            .and_then(|c| crate::lang::program_version(&c, &["--version"]))
            .as_deref()
            .and_then(Version::parse);
        let need = self.build_dir.as_deref().and_then(|d| {
            toolchain::need_of_project(
                d,
                Some(&std::path::PathBuf::from(
                    crate::designer::codegen::ccl_path(),
                )),
            )
        });
        for line in toolchain::explain(&problem, installed, need.as_ref()) {
            self.add_message_line(app, &line);
        }
        self.set_status(app, toolchain::status_line(&problem));
        let (sender, me) = (app.sender(), self.component_id());
        sender.queue(move |app| {
            with_feature::<ToolchainFeature, _>(app, me, |f, ide, app| f.ask_old(ide, app));
        });
    }

    /// The status bar's language server panel was clicked: installs rust-analyzer when it is missing.
    pub fn lsp_panel_clicked(&mut self, app: &mut App) -> bool {
        if self
            .feature::<ToolchainFeature>()
            .is_some_and(|f| f.missing.contains(&"rust-analyzer"))
        {
            self.run_feature_command(app, INSTALL);
            return true;
        }
        if self.nim_cc_panel_clicked(app) {
            return true;
        }
        if self.lsp_panel_clicked_other(app) {
            return true;
        }
        // rust-analyzer's panel pauses and resumes it.
        if self.project_root.is_some() {
            self.toggle_analyzer(app);
            return true;
        }
        false
    }

    /// A plain line in the Messages pane.
    pub fn add_message_line(&mut self, app: &mut App, text: &str) {
        self.add_message(app, text.to_string(), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_question_comes_once() {
        assert!(should_ask(&["rust-analyzer"], None, false));
        // Asked in an earlier run: not again, unless something else is missing too.
        assert!(!should_ask(
            &["rust-analyzer"],
            Some("rust-analyzer"),
            false
        ));
        assert!(should_ask(
            &["rust-analyzer", "clippy"],
            Some("rust-analyzer"),
            false
        ));
        assert!(!should_ask(&["rust-analyzer"], None, true));
        assert!(!should_ask(&[], None, false));
    }
}
