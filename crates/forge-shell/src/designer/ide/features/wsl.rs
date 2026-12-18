//! WSL as a run target (Windows host): Run > Select Target (Shift+Alt+F9)
//! makes the active run configuration build, run, test, debug and
//! profile inside a WSL distribution (`host = "wsl:Arch"` in its
//! `.rust-studio/run.toml` entry).  Then:
//!
//! * F9 / Run Active Configuration builds there (cargo's own target folder
//!   in the distribution) with the compiler messages in Messages and
//!   Problems at their Windows files, and runs the program there, in the
//!   Output pane or a terminal tab;
//! * the Test Explorer's runs go through `wsl.exe` ([`wrap_test_commands`]);
//! * Start Debugging builds there and debugs with GDB's DAP interpreter
//!   inside the distribution (breakpoints and stack frames path-mapped);
//! * Run > Profile records with `perf` there.
//!
//! Tools > WSL Toolchains lists what each distribution has (cargo, nim,
//! zig, gdb, perf, kcov...) with install hints; the Start page lists them
//! too.  The status bar shows the target.  Pure logic: `crate::remote`.

use std::path::{Path, PathBuf};
use std::time::Instant;

use super::*;
use crate::designer::build::BuildStep;
use crate::lang::Language;
use crate::remote::wsl::{self, Caught};
use crate::remote::{PathMap, Target};
use crate::workflow::runconfig::{self, Console, RunConfig, RunConfigs};

pub const SELECT_TARGET: &str = "Run.SelectTarget";
pub const BUILD: &str = "Wsl.Build";
pub const RUN: &str = "Wsl.Run";
pub const DEBUG: &str = "Wsl.Debug";
pub const TOOLCHAINS: &str = "Wsl.Toolchains";
pub const REFRESH: &str = "Wsl.RefreshToolchains";

/// Not a command of the menus: what runs once a refresh has the distributions again.
const DETECT_ALL: &str = "Wsl.DetectAll";
const STATUS: &str = "wsl-target";
const SET_DISTRO: &str = "wsl.distro";

/// What follows a WSL build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum After {
    Nothing,
    Run,
    Debug,
    Profile,
}

struct Pending {
    config: RunConfig,
    distro: String,
    dir: PathBuf,
    language: &'static dyn Language,
    caught: Caught,
    after: After,
}

#[derive(Default)]
pub struct WslFeature {
    /// The distributions (`None`: not looked for yet).
    distros: Option<Vec<String>>,
    pending: Option<Pending>,
    shown: String,
    last_check: Option<Instant>,
    /// Toolchain detection running for these distributions.
    detecting: Vec<String>,
    /// The worker that asks `wsl -l -q` is running (TRUST-29).
    looking: bool,
    /// The command to run again once the distributions are known.
    after_distros: Option<&'static str>,
}

impl IdeFeature for WslFeature {
    fn id(&self) -> &'static str {
        "wsl"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(SELECT_TARGET, "Select &Target (Local or WSL)...")
                .menu("&Run")
                .group(20)
                .key("Shift+Alt+F9"),
            CommandSpec::new(TOOLCHAINS, "&WSL Toolchains...")
                .menu("&Tools")
                .group(40),
            CommandSpec::new(BUILD, "WSL: Build the Project in WSL"),
            CommandSpec::new(RUN, "WSL: Build and Run in WSL"),
            CommandSpec::new(DEBUG, "WSL: Build and Debug in WSL"),
            CommandSpec::new(REFRESH, "WSL: Refresh the Toolchains"),
        ]
    }

    fn status_items(&self) -> Vec<StatusSpec> {
        if wsl::wsl_exe().is_some() {
            vec![StatusSpec {
                id: STATUS,
                width: 120,
            }]
        } else {
            Vec::new()
        }
    }

    fn options_pages(&self) -> Vec<Box<dyn OptionsPage>> {
        if wsl::wsl_exe().is_none() {
            return Vec::new();
        }
        vec![Box::new(WslOptions {
            distros: std::sync::Arc::new(std::sync::Mutex::new(
                self.distros.clone().unwrap_or_default(),
            )),
            combo: None,
        })]
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        self.update_status(ide, app);
        // The distributions are asked for once, off the UI thread (TRUST-29).
        if wsl::wsl_exe().is_some() {
            self.start_lookup(ide, app);
        }
        // Without wsl.exe (Linux, macOS, a Windows without WSL) the menus do not offer what
        // only says "No WSL distribution is installed".  The commands stay (the palette, keys
        // and tests name them), the menu items go.
        if wsl::wsl_exe().is_none() {
            for id in [SELECT_TARGET, TOOLCHAINS] {
                if let Some(item) = ide
                    .command_menu_item(IdeCommand::Ext(ExtCommand(id)))
                    .and_then(|i| app.get_mut::<ccl::menus::MenuItem>(i))
                {
                    item.set_visible(false);
                }
            }
        }
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        // These commands need the distributions: when they are not known yet, the worker
        // asks and the command runs again afterwards (TRUST-29).
        let again: Option<&'static str> = match cmd {
            SELECT_TARGET => Some(SELECT_TARGET),
            BUILD => Some(BUILD),
            RUN => Some(RUN),
            DEBUG => Some(DEBUG),
            _ => None,
        };
        if let Some(id) = again
            && !self.distros_ready(ide, app, id)
        {
            return;
        }
        match cmd {
            SELECT_TARGET => self.select_target(ide, app),
            TOOLCHAINS => self.show_toolchains(ide, app),
            DETECT_ALL => self.detect_all(ide, app),
            REFRESH => {
                self.forget(ide);
                // Ask again on the worker; the toolchains are looked for when it answers.
                self.after_distros = Some(DETECT_ALL);
                self.start_lookup(ide, app);
                ide.set_status(
                    app,
                    "Looking for the toolchains in each WSL distribution...",
                );
            }
            BUILD | RUN | DEBUG => {
                let after = match cmd {
                    BUILD => After::Nothing,
                    RUN => After::Run,
                    _ => After::Debug,
                };
                let config = match ide.active_run_config().filter(|c| c.wsl_distro().is_some()) {
                    Some(c) => c,
                    None => {
                        let Some(d) = self.default_distro(ide) else {
                            ide.set_status(
                                app,
                                "No WSL distribution was found (wsl --install installs one).",
                            );
                            return;
                        };
                        let mut c = RunConfig::new(&format!("WSL: {d}"));
                        c.host = Target::Wsl(d).id();
                        c
                    }
                };
                self.build_for(ide, app, config, after);
            }
            _ => {}
        }
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        if self
            .last_check
            .is_some_and(|t| t.elapsed().as_millis() < 700)
        {
            return;
        }
        self.last_check = Some(Instant::now());
        self.update_status(ide, app);
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::BuildFinished { success } => self.build_finished(ide, app, *success),
            IdeEvent::ProjectOpened(_)
            | IdeEvent::ActiveRootChanged(_)
            | IdeEvent::SettingsChanged => self.update_status(ide, app),
            _ => {}
        }
    }
}

impl WslFeature {
    /// The distributions known so far (never waits for WSL: TRUST-29).
    fn distros(&mut self) -> Vec<String> {
        if self.distros.is_none() {
            if wsl::wsl_exe().is_none() {
                self.distros = Some(Vec::new());
            } else {
                self.distros = wsl::distros_known();
            }
        }
        self.distros.clone().unwrap_or_default()
    }

    /// Whether the distributions are known; when not, a worker asks for them and `again` runs
    /// when it has the answer.
    fn distros_ready(&mut self, ide: &mut Ide, app: &mut App, again: &'static str) -> bool {
        self.distros();
        if self.distros.is_some() {
            return true;
        }
        self.after_distros = Some(again);
        ide.set_status(app, "Looking for WSL distributions...");
        self.start_lookup(ide, app);
        false
    }

    /// Asks `wsl -l -q` on a worker thread (once at a time).  A WSL that does not answer is
    /// reported and not remembered.
    fn start_lookup(&mut self, ide: &Ide, app: &mut App) {
        if self.looking {
            return;
        }
        self.looking = true;
        let (sender, me) = (app.sender(), ide.component_id());
        std::thread::spawn(move || {
            let found = wsl::distros();
            let answered = wsl::distros_known().is_some();
            sender.queue(move |app| {
                with_feature::<WslFeature, _>(app, me, |f, ide, app| {
                    f.looking = false;
                    if !answered {
                        f.after_distros = None;
                        ide.set_status(app, "WSL did not answer in time; try again.");
                        return;
                    }
                    f.distros = Some(found);
                    if let Some(cmd) = f.after_distros.take() {
                        f.execute(ide, app, cmd);
                    }
                });
            });
        });
    }

    fn default_distro(&mut self, ide: &Ide) -> Option<String> {
        let all = self.distros();
        ide.feature_setting(SET_DISTRO)
            .filter(|d| all.iter().any(|x| x == d))
            .map(str::to_string)
            .or_else(|| all.first().cloned())
    }

    fn update_status(&mut self, ide: &mut Ide, app: &mut App) {
        let t = ide
            .active_run_config()
            .map(|c| c.target_host())
            .unwrap_or_default();
        // Only a WSL target is worth the room: "Local" is what every project does by default
        // (an empty panel takes no space; the "Run:" panel names the run target anyway).
        let text = if t == Target::Local {
            String::new()
        } else {
            format!("Target: {}", t.label())
        };
        if text != self.shown {
            ide.set_status_item(app, STATUS, text.clone());
            self.shown = text;
        }
    }

    /// Looks for the toolchains of every distribution on a worker thread.
    fn detect_all(&mut self, ide: &mut Ide, app: &mut App) {
        for d in self.distros() {
            self.detect(ide, app, &d);
        }
    }

    fn detect(&mut self, ide: &mut Ide, app: &mut App, distro: &str) {
        if self.detecting.iter().any(|d| d == distro) || wsl::tools_known(distro).is_some() {
            return;
        }
        self.detecting.push(distro.to_string());
        let (sender, me, d) = (app.sender(), ide.component_id(), distro.to_string());
        std::thread::spawn(move || {
            let _ = wsl::tools_cached(&d);
            sender.queue(move |app| {
                with_feature::<WslFeature, _>(app, me, |f, _ide, _app| {
                    f.detecting.retain(|x| *x != d)
                });
            });
        });
    }

    /// Run > Select Target: Local or a WSL distribution for the active run
    /// configuration (the default run gets a "WSL: <distro>" one).
    fn select_target(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(root) = ide.project_root.clone() else {
            ide.set_status(
                app,
                "A target belongs to a project's run configuration: open a project first.",
            );
            return;
        };
        let distros = self.distros();
        if distros.is_empty() {
            let text = if cfg!(windows) {
                "No WSL distribution is installed.\n\nInstall one from an administrator PowerShell with:\n    wsl --install -d Ubuntu\n(or Arch Linux: wsl --install -d archlinux), then choose Run > Select Target again."
            } else {
                "WSL targets exist on Windows only: here, projects build and run locally."
            };
            app.message_dlg(
                "Select Target",
                text,
                MsgDlgType::Information,
                MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
            );
            return;
        }
        let current = ide
            .active_run_config()
            .map(|c| c.target_host())
            .unwrap_or_default();
        let mut rows = vec![format!(
            "Local    (this computer){}",
            if current == Target::Local {
                "   \u{2714} current"
            } else {
                ""
            }
        )];
        for d in &distros {
            let tools = match wsl::tools_known(d) {
                Some(t) if t.is_empty() => "no toolchain found".to_string(),
                Some(t) => t
                    .iter()
                    .map(|t| t.name.clone())
                    .collect::<Vec<_>>()
                    .join(", "),
                None => "toolchains not checked yet".to_string(),
            };
            let mark = if current == Target::Wsl(d.clone()) {
                "   \u{2714} current"
            } else {
                ""
            };
            rows.push(format!("WSL: {d}    ({tools}){mark}"));
        }
        self.detect_all(ide, app);
        let Some(i) = quick_pick_dialog(
            app,
            "Select Target",
            "Where the active run configuration builds, runs, tests, debugs and profiles",
            rows,
            false,
        ) else {
            return;
        };
        let target = if i == 0 {
            Target::Local
        } else {
            Target::Wsl(distros[i - 1].clone())
        };
        self.set_target(ide, app, &root, target);
    }

    /// Makes the active run configuration's target `target` (saved in
    /// `run.toml`).
    pub fn set_target(&mut self, ide: &mut Ide, app: &mut App, root: &Path, target: Target) {
        let mut set = RunConfigs {
            configs: runconfig::load(root).configs,
            active: String::new(),
            ..Default::default()
        };
        let active = ide.active_run_config();
        let name = match (&active, &target) {
            (Some(c), _) if !c.discovered => {
                if let Some(s) = set.configs.iter_mut().find(|s| s.name == c.name) {
                    s.host = target.id();
                }
                c.name.clone()
            }
            (_, Target::Local) => {
                // The default run (or a found binary) is local already.
                ide.set_status(
                    app,
                    "The active run configuration builds and runs on this computer.",
                );
                self.update_status(ide, app);
                return;
            }
            (found, Target::Wsl(d)) => {
                let name = format!("WSL: {d}");
                let mut c = found.clone().unwrap_or_else(|| RunConfig::new(&name));
                c.name = name.clone();
                c.discovered = false;
                c.host = target.id();
                set.configs.retain(|s| s.name != name);
                set.configs.push(c);
                name
            }
        };
        set.active = name.clone();
        if let Err(e) = runconfig::save(root, &set) {
            ide.set_status(app, format!("Could not save the run configurations: {e}"));
            return;
        }
        if let Some(d) = target.distro() {
            ide.set_feature_setting(app, SET_DISTRO, d.to_string());
        }
        ide.with_feature::<super::runcfg::RunConfigFeature, _>(app, |r, ide, app| {
            r.reload(ide, app);
            r.set_active(ide, app, &name);
        });
        self.update_status(ide, app);
        let s = match &target {
            Target::Local => format!("{name} now builds and runs on this computer."),
            Target::Wsl(d) => format!(
                "{name} now builds, runs, tests and debugs in WSL {d} (F9 runs it; Run > Select Target changes it)."
            ),
        };
        ide.set_status(app, s);
    }

    /// Forgets the distributions and their toolchains (found again on the
    /// next look: something was installed or fixed meanwhile).
    fn forget(&mut self, _ide: &mut Ide) {
        wsl::forget_tools();
        self.distros = None;
    }

    /// Tools > WSL Toolchains: what each distribution has, with install
    /// hints; Retry looks again (after installing or fixing something).
    fn show_toolchains(&mut self, ide: &mut Ide, app: &mut App) {
        let known = self
            .distros
            .clone()
            .filter(|d| d.iter().all(|d| wsl::tools_known(d).is_some()));
        let Some(distros) = known else {
            // Listing the distributions and the first look in each start
            // them (seconds): on a worker thread, the dialog once it is done.
            ide.set_status(
                app,
                "Looking for the toolchains in each WSL distribution (the first look starts it)...",
            );
            let (sender, me) = (app.sender(), ide.component_id());
            std::thread::spawn(move || {
                let distros = wsl::distros();
                for d in &distros {
                    let _ = wsl::tools_cached(d);
                }
                sender.queue(move |app| {
                    with_feature::<WslFeature, _>(app, me, |f, ide, app| {
                        f.distros = Some(distros);
                        f.show_toolchains(ide, app);
                    });
                });
            });
            return;
        };
        if distros.is_empty() {
            let r = app.message_dlg("WSL Toolchains", "No WSL distribution is installed (wsl --install installs one).\n\nRetry looks again.", MsgDlgType::Information, MsgDlgButtons::of(&[MsgDlgBtn::Retry, MsgDlgBtn::Ok]));
            if r == ModalResult::Retry {
                self.forget(ide);
                self.show_toolchains(ide, app);
            }
            return;
        }
        let mut text = String::new();
        for d in &distros {
            let tools = wsl::tools_known(d).unwrap_or_default();
            text.push_str(&format!("WSL: {d}\n"));
            for want in [
                "cargo",
                "nim",
                "zig",
                "gdb",
                "perf",
                "kcov",
                "cargo-llvm-cov",
                "samply",
            ] {
                match tools.iter().find(|t| t.name == want) {
                    Some(t) => text.push_str(&format!(
                        "   \u{2714} {want}: {}  ({})\n",
                        t.version, t.path
                    )),
                    None => text.push_str(&format!(
                        "   \u{2716} {want}: not found. {}\n",
                        wsl::install_hint(want)
                    )),
                }
            }
            text.push('\n');
        }
        text.push_str("Run > Select Target (Shift+Alt+F9) makes the active run configuration build, run, test, debug and profile in a distribution.\n\nInstalled or fixed something? Retry looks again.");
        ide.set_status(app, "WSL toolchains checked.");
        let r = app.message_dlg(
            "WSL Toolchains",
            &text,
            MsgDlgType::Information,
            MsgDlgButtons::of(&[MsgDlgBtn::Retry, MsgDlgBtn::Ok]),
        );
        if r == ModalResult::Retry {
            self.forget(ide);
            self.show_toolchains(ide, app);
        }
    }

    // ---- building and running ---------------------------------------------------------

    /// F9 with a WSL configuration (runcfg hands it here).
    pub fn run_config(&mut self, ide: &mut Ide, app: &mut App, config: RunConfig) {
        self.build_for(ide, app, config, After::Run);
    }

    /// Builds the project in the configuration's distribution, then does
    /// `after` with the program.
    pub fn build_for(&mut self, ide: &mut Ide, app: &mut App, config: RunConfig, after: After) {
        let Some(distro) = config.wsl_distro() else {
            return;
        };
        if wsl::wsl_exe().is_none() {
            ide.set_status(
                app,
                "WSL is not installed on this computer (wsl --install).",
            );
            return;
        }
        let Some(dir) = ide.project_root.clone() else {
            ide.set_status(app, "Open a project to build it in WSL.");
            return;
        };
        let Some(language) = crate::lang::of_project(&dir) else {
            ide.set_status(
                app,
                format!("{} is not a Rust, Nim or Zig project.", dir.display()),
            );
            return;
        };
        if ide.building {
            ide.set_status(
                app,
                "A build is running; try again when it is done (Ctrl+F2 stops it).",
            );
            return;
        }
        let tool = wsl::build_tool(language.id());
        if let Some(tools) = wsl::tools_known(&distro)
            && !tools.iter().any(|t| t.name == tool)
        {
            let text = format!(
                "{tool} was not found in WSL {distro}.\n\n{}\n\nInstall it there (a WSL terminal: Terminal > New Terminal With Shell), then WSL: Refresh the Toolchains.",
                wsl::install_hint(tool)
            );
            app.message_dlg(
                "Build in WSL",
                &text,
                MsgDlgType::Warning,
                MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
            );
            return;
        }
        self.detect(ide, app, &distro);
        let profile = if after == After::Profile {
            "release".to_string()
        } else {
            config.effective_profile(&ide.build_profile()).to_string()
        };
        let caught = Caught::default();
        let mut env: Vec<(String, String)> = Vec::new();
        let cargo_args = if after == After::Profile {
            let mut c = config.clone();
            c.profile = "release".into();
            c.cargo_build_args("release")
        } else {
            config.cargo_build_args(&profile)
        };
        if after == After::Profile {
            env.extend(crate::profile::profiling_env());
        }
        let mut tool_line = language.build_command_line(&profile);
        if after == After::Profile && language.id() == "nim" {
            tool_line.push_str(" --debugger:native");
        }
        let step: BuildStep = wsl::build_step(
            &distro,
            &dir,
            wsl::BuildCommand {
                language: language.id(),
                cargo_args: cargo_args.clone(),
                tool_line: &tool_line,
                wanted: config.wanted(),
                caught: &caught,
                extra_env: &env,
            },
        );
        let shown = if language.id() == "rust" {
            crate::workflow::command_line(
                "cargo",
                &cargo_args[..1]
                    .iter()
                    .cloned()
                    .chain(cargo_args[3..].iter().cloned())
                    .collect::<Vec<_>>(),
            )
        } else {
            tool_line.clone()
        };
        let what = format!("the build in WSL {distro}");
        if ide.run_steps_in_messages(app, &dir, &what, &shown, vec![step]) {
            ide.build_tool = tool;
            self.pending = Some(Pending {
                config,
                distro,
                dir,
                language,
                caught,
                after,
            });
        }
    }

    fn build_finished(&mut self, ide: &mut Ide, app: &mut App, success: bool) {
        let Some(p) = self.pending.take() else { return };
        if !success {
            ide.set_status(
                app,
                format!(
                    "The build in WSL {} failed: Problems lists the errors at their files.",
                    p.distro
                ),
            );
            return;
        }
        let exe = p
            .caught
            .executable()
            .or_else(|| wsl::guess_executable(&p.dir, p.language.id()));
        match p.after {
            After::Nothing => ide.set_status(
                app,
                format!(
                    "Built in WSL {}{}.",
                    p.distro,
                    exe.as_deref().map(|e| format!(": {e}")).unwrap_or_default()
                ),
            ),
            _ if exe.is_none() => ide.set_status(
                app,
                format!(
                    "Built in WSL {}, but there is no program to run (a library?).",
                    p.distro
                ),
            ),
            After::Run => self.launch(ide, app, &p, exe.as_deref().unwrap_or_default()),
            After::Debug => {
                let (d, e, dir, l) = (
                    p.distro.clone(),
                    exe.clone().unwrap_or_default(),
                    p.dir.clone(),
                    p.language,
                );
                if ide
                    .with_feature::<super::debug::DebugFeature, _>(app, |f, ide, app| {
                        f.launch_in_wsl(ide, app, &d, &e, &dir, l)
                    })
                    .is_none()
                {
                    ide.set_status(app, "The debugger is busy.");
                }
            }
            After::Profile => {
                let (d, e, dir, cfg) = (
                    p.distro.clone(),
                    exe.clone().unwrap_or_default(),
                    p.dir.clone(),
                    p.config.clone(),
                );
                ide.with_feature::<super::profiler::ProfilerFeature, _>(app, |f, ide, app| {
                    f.record_in_wsl(ide, app, &d, &e, &dir, &cfg)
                });
            }
        }
    }

    /// Runs the program built in WSL: in the Output pane, or a terminal
    /// tab when the configuration says so.
    fn launch(&mut self, ide: &mut Ide, app: &mut App, p: &Pending, exe: &str) {
        let map = PathMap::new(&p.distro);
        let l = p.config.launch(&p.dir);
        let program = l
            .program
            .as_deref()
            .map(|x| map.remote(x))
            .unwrap_or_else(|| exe.to_string());
        let cwd = map.remote(&l.cwd);
        let (wsl_exe, args, stop_args) =
            wsl::exec_command_tracked(&p.distro, Some(&cwd), &program, &l.args, &l.env);
        let label = program.rsplit('/').next().unwrap_or(&program).to_string();
        if p.config.console == Console::Terminal {
            let (dir, a) = (p.dir.clone(), args.clone());
            let done =
                ide.with_feature::<super::terminal::TerminalFeature, _>(app, |t, ide, app| {
                    t.run_program(
                        ide,
                        app,
                        &format!("{label} (WSL)"),
                        &wsl_exe,
                        a,
                        (&dir, &[]),
                    )
                });
            if done.is_some() {
                ide.set_status(
                    app,
                    format!("Running {label} in WSL {} in the terminal.", p.distro),
                );
                return;
            }
        }
        if let Some(job) = ide.run_job.take() {
            job.kill();
        }
        if let Some(lb) = ide.output {
            app[lb].items_mut().clear();
        }
        ide.add_output(
            app,
            format!(
                "Running {} in WSL {} ({}) in {cwd}",
                p.config.name,
                p.distro,
                wsl::sh_line(&program, &l.args)
            ),
        );
        ide.show_bottom_page(app, ide.output_page);
        let (sender, me) = (app.sender(), ide.me());
        let job = crate::designer::build::start_run_with_env(
            &wsl_exe,
            &p.dir,
            &args,
            &[("MSYS_NO_PATHCONV".into(), "1".into())],
            move |ev| {
                sender.queue(move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.run_event(app, ev));
                });
            },
        );
        // Stop ends the Linux program too (TRUST-36).
        let stopper = wsl_exe.clone();
        job.on_kill(move || {
            let mut c = std::process::Command::new(&stopper);
            c.args(&stop_args)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            crate::workflow::hide_console(&mut c);
            let _ = c.status();
        });
        ide.run_job = Some(job);
        ide.set_status(
            app,
            format!("Running {label} in WSL {}. Ctrl+F2 stops it.", p.distro),
        );
    }
}

/// The Test Explorer's commands, made to run in WSL when the active run
/// configuration's target is a distribution.
pub fn wrap_test_commands(
    ide: &Ide,
    cmds: Vec<crate::lang::testing::TestCommand>,
) -> Vec<crate::lang::testing::TestCommand> {
    match ide.active_run_config().and_then(|c| c.wsl_distro()) {
        Some(d) => cmds.iter().map(|c| wsl::wrap_test_command(&d, c)).collect(),
        None => cmds,
    }
}

impl Ide {
    /// The target of the active run configuration (`Local` without one).
    pub fn active_target(&self) -> Target {
        self.active_run_config()
            .map(|c| c.target_host())
            .unwrap_or_default()
    }
}

struct WslOptions {
    /// The distributions (filled in by a worker when WSL was not asked
    /// yet).
    distros: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    combo: Option<Handle<ComboBox>>,
}

/// Each distribution's toolchains found, a line each.
pub fn toolchain_lines(distros: &[String]) -> String {
    if distros.is_empty() {
        return "No distribution installed (wsl --install installs one).".into();
    }
    distros
        .iter()
        .map(|d| {
            let found = match wsl::tools_known(d) {
                Some(t) if !t.is_empty() => t
                    .iter()
                    .map(|t| format!("{} {}", t.name, wsl::version_number(&t.version)))
                    .collect::<Vec<_>>()
                    .join(", "),
                Some(_) => "none".to_string(),
                None => "not checked yet".to_string(),
            };
            format!("{d}: {found}")
        })
        .collect::<Vec<_>>()
        .join(
            "
",
        )
}

impl OptionsPage for WslOptions {
    fn caption(&self) -> &str {
        "WSL"
    }

    fn build(&mut self, app: &mut App, page: &mut OptionsPageBuilder, values: &FeatureSettings) {
        // `wsl -l` can wait seconds for a distribution that is starting:
        // the page shows at once and a worker fills it in.
        let known = Some(
            self.distros
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone(),
        )
        .filter(|d| !d.is_empty())
        .or_else(wsl::distros_known);
        if let Some(d) = &known {
            *self
                .distros
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = d.clone();
        }
        let saved = values.get(SET_DISTRO).unwrap_or_default().to_string();
        page.group(app, "Distribution");
        let distros = self
            .distros
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let at = distros
            .iter()
            .position(|x| *x == saved)
            .map_or(if distros.is_empty() { -1 } else { 0 }, |i| i as i32);
        let combo = page.combo(
            app,
            "Default distribution:",
            distros.clone(),
            at,
            Width::Fixed(240),
        );
        self.combo = Some(combo);
        page.group(app, "Toolchains found");
        let lines = page.text(
            app,
            &if known.is_some() {
                toolchain_lines(&distros)
            } else {
                "Looking for the distributions...".to_string()
            },
        );
        page.note(app, "Tools > WSL Toolchains > Retry checks again.");
        page.group(app, "Running in WSL");
        page.text(app, "Run > Select Target (Shift+Alt+F9) makes a run configuration build, run, test, debug (GDB inside the distribution) and profile (perf) in WSL.");
        page.text(app, "Commands run as `wsl -d <distro> --exec bash -lc ...`: your login shell (fish, zsh) is not used.");
        if known.is_none() {
            let (sender, store, layout_page) = (app.sender(), self.distros.clone(), page.page());
            std::thread::spawn(move || {
                let found = wsl::distros();
                sender.queue(move |app| {
                    *store
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) = found.clone();
                    if let Some(c) = app.get_mut::<ComboBox>(combo.id()) {
                        c.items_mut().set_from_vec(found.clone());
                        let at = found
                            .iter()
                            .position(|x| *x == saved)
                            .map_or(if found.is_empty() { -1 } else { 0 }, |i| i as i32);
                        c.set_item_index(at);
                    }
                    if let Some(l) = app.get_mut::<ccl::stdctrls::Label>(lines.id()) {
                        l.set_caption(toolchain_lines(&found));
                    }
                    crate::designer::ide::options_layout::relayout_page(app, layout_page);
                });
            });
        }
    }

    fn apply(&mut self, app: &App, values: &mut FeatureSettings) {
        if let Some(c) = self.combo
            && let Some(d) = usize::try_from(app[c].item_index()).ok().and_then(|i| {
                self.distros
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .get(i)
                    .cloned()
            })
        {
            values.set(SET_DISTRO, d.clone());
        }
    }
}
