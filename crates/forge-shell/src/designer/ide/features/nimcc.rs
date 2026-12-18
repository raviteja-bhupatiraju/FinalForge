//! What to do when Nim has no C compiler.
//!
//! Nim builds through C, and its installers (winget, the zip) bring no
//! compiler: on Windows `nimble install nimlangserver` and every Nim
//! build then fail with `invocation of external compiler program failed
//! ... Requested command not found: 'gcc.exe ...'`.  The IDE looks for the
//! compiler when a Nim project opens, recognizes the failure in the output
//! of a build or of an installation ([`crate::lang::nim_cc`]), says in
//! plain words what is wrong and what to do (once a session, in the Output
//! pane, with the manual command), and fixes it with one click: Tools >
//! Install C Compiler for Nim (also what a click on the status bar's
//! "needs a C compiler" does) installs MinGW-w64's gcc with winget, then
//! does again what had failed.

use super::*;
use crate::lang::{install::Platform, nim_cc};

/// Tools > Install C Compiler for Nim.
pub const INSTALL: &str = "Toolchain.InstallNimCompiler";
/// The question was asked in an earlier run (so that it comes once, not at every start).
const PROMPTED: &str = "nimcc.prompted";

/// What to do again when the compiler is installed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum After {
    #[default]
    Nothing,
    /// The build (`true`: with Run).
    Build(bool),
    /// The installation of nimlangserver.
    Server,
}

#[derive(Default)]
pub struct NimCompilerFeature {
    /// The compiler is missing.
    pub missing: bool,
    after: After,
    /// A line of the build said so.
    build_saw: bool,
    /// The explanation was written, the question asked, this session.
    explained: bool,
    asked: bool,
    /// Linux: the commands were shown.
    shown_manual: bool,
}

impl NimCompilerFeature {
    /// Installs the compiler (after the confirmation of the installer), then redoes `after`.
    fn install(&mut self, ide: &mut Ide, app: &mut App) {
        let intro = self_intro(self.after).unwrap_or(
            "Nim turns your program into C and needs a C compiler to build it; none is installed.",
        );
        // Linux: the distribution's package, installed with administrator rights after the dialog's click.
        if Platform::current() == Platform::Linux {
            // A compiler the system already has is not "installed" now: Nim still failed with it, and
            // doing the work again would only repeat the failure (and wipe the explanation).
            let had = crate::sysdeps::detect::present(
                crate::sysdeps::Dep::Compiler,
                &crate::sysdeps::detect::CurrentProbe,
            );
            if had {
                ide.set_status(
                    app,
                    "A C compiler is installed, but Nim could not use it: see Output.",
                );
            } else if ide.install_missing_tools(app, &[crate::sysdeps::Dep::Compiler], intro) {
                self.shown_manual = false;
                ide.nim_cc_installed(app, true, self.after);
            }
            return;
        }
        let after = self.after;
        let then: setup::Then = Box::new(move |ide, app, ok| {
            ide.nim_cc_installed(app, ok, after);
        });
        ide.install_recipe(app, "nim-cc", intro, Some(then));
    }
}

pub fn self_intro(after: After) -> Option<&'static str> {
    match after {
        After::Build(_) => Some(
            "The Nim build failed because no C compiler is installed (Nim turns your program into C and needs one).",
        ),
        After::Server => Some(
            "nimlangserver could not be installed because no C compiler is installed (it is built from source).",
        ),
        After::Nothing => None,
    }
}

impl IdeFeature for NimCompilerFeature {
    fn id(&self) -> &'static str {
        "nimcc"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(INSTALL, "Install &C Compiler for Nim...")
                .menu("&Tools")
                .group(43),
        ]
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        if cmd == INSTALL {
            if nim_cc::available() {
                ide.set_status(app, "Nim has a C compiler already.");
                self.missing = false;
                return;
            }
            self.install(ide, app);
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        if let IdeEvent::ProjectOpened(_) | IdeEvent::ActiveRootChanged(_) = ev {
            self.check(ide, app);
        }
    }
}

impl NimCompilerFeature {
    /// A Nim project opened: puts a compiler found off the `PATH` on it, or says there is none
    /// (the question comes once, not at every start).
    fn check(&mut self, ide: &mut Ide, app: &mut App) {
        if ide
            .project_root
            .as_deref()
            .and_then(crate::lang::of_project)
            .is_none_or(|l| l.id() != "nim")
        {
            return;
        }
        match nim_cc::find() {
            Some(found) => {
                nim_cc::put_on_path(&found);
                self.missing = false;
            }
            None => {
                self.missing = true;
                let asked_before = ide.feature_setting(PROMPTED) == Some("1");
                if !asked_before {
                    ide.set_feature_setting(app, PROMPTED, "1");
                }
                self.say(ide, app, After::Nothing, !asked_before);
            }
        }
    }

    /// The explanation (once a session), the status, and the question (`ask`, once a session).
    fn say(&mut self, ide: &mut Ide, app: &mut App, after: After, ask: bool) {
        self.missing = true;
        if after != After::Nothing {
            self.after = after;
        }
        let platform = Platform::current();
        ide.set_status(app, nim_cc::status_line(platform));
        ide.set_lsp_status(app, nim_cc::MISSING_PANEL);
        if !self.explained {
            self.explained = true;
            for line in nim_cc::explain(platform) {
                ide.add_output(app, line);
            }
        }
        if ask && !self.asked {
            self.asked = true;
            // Deferred: the question is a dialog, and this may run inside a project opening.
            let (sender, me) = (app.sender(), ide.component_id());
            sender.queue(move |app| {
                with_feature::<NimCompilerFeature, _>(app, me, |f, ide, app| f.install(ide, app));
            });
        }
    }
}

impl Ide {
    /// A tool failed for lack of a C compiler: the explanation, and the question; the failed
    /// work is done again when the compiler is installed.
    pub fn nim_cc_problem(&mut self, app: &mut App, after: After) {
        self.with_feature::<NimCompilerFeature, _>(app, |f, ide, app| f.say(ide, app, after, true));
    }

    /// A line of a build's output: remembers that Nim found no compiler.
    pub fn nim_cc_note_line(&mut self, app: &mut App, line: &str) {
        if nim_cc::means_no_c_compiler(line) {
            self.with_feature::<NimCompilerFeature, _>(app, |f, _, _| f.build_saw = true);
        }
    }

    /// A build failed: when it was for the missing compiler, says so in plain words.
    pub fn nim_cc_build_failed(&mut self, app: &mut App, run: bool) {
        let saw = self
            .with_feature::<NimCompilerFeature, _>(app, |f, _, _| std::mem::take(&mut f.build_saw))
            .unwrap_or(false);
        if saw {
            for line in nim_cc::explain(Platform::current()) {
                self.add_message(app, line, None);
            }
            self.nim_cc_problem(app, After::Build(run));
        }
    }

    /// The installation of the compiler ended: the compiler goes on the `PATH`, and what had
    /// failed is done again.
    pub fn nim_cc_installed(&mut self, app: &mut App, ok: bool, after: After) {
        let found = nim_cc::find();
        if let Some(f) = &found {
            nim_cc::put_on_path(f);
        }
        if !ok && found.is_none() {
            // Failed: the question may be asked again by the next failing build.
            self.with_feature::<NimCompilerFeature, _>(app, |f, _, _| f.asked = false);
            self.add_output(app, "The C compiler is still not found. Run it by hand in a terminal, then start Final Forge again:".to_string());
            for c in nim_cc::manual_commands(Platform::current()) {
                self.add_output(app, format!("    {c}"));
            }
            return;
        }
        self.with_feature::<NimCompilerFeature, _>(app, |f, _, _| {
            f.missing = false;
            f.after = After::Nothing;
        });
        match after {
            After::Build(run) => {
                self.add_output(
                    app,
                    "The C compiler is installed. Building again...".to_string(),
                );
                self.start_build(app, run);
            }
            After::Server => {
                self.add_output(
                    app,
                    "The C compiler is installed. Installing nimlangserver...".to_string(),
                );
                self.install_language_part(
                    app,
                    "nim",
                    crate::lang::install::Part::Server,
                    "",
                    None,
                    None,
                );
            }
            After::Nothing => {
                self.set_status(app, "The C compiler is installed.");
            }
        }
    }

    /// The status bar's language server panel was clicked while Nim has no compiler: installs it.
    pub fn nim_cc_panel_clicked(&mut self, app: &mut App) -> bool {
        let nim = self
            .project_root
            .as_deref()
            .and_then(crate::lang::of_project)
            .is_some_and(|l| l.id() == "nim");
        if nim
            && self
                .feature::<NimCompilerFeature>()
                .is_some_and(|f| f.missing)
        {
            self.run_feature_command(app, INSTALL);
            return true;
        }
        false
    }
}
