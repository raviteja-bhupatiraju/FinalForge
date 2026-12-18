//! Run configurations and tasks.
//!
//! * **Run configurations** (`workflow::runconfig`): a box beside the build
//!   configuration in the status bar picks the active one; F9 (and Run >
//!   Run Configuration) builds with its build configuration, features,
//!   target and binary or example, then runs its program with its
//!   arguments, working folder and environment in the Output pane or a
//!   terminal.  Run > Edit Configurations edits them (kept in the
//!   project's `.rust-studio/run.toml`); Shift+Alt+F10 picks one from a
//!   list.  The debugger reads the active one with
//!   [`Ide::active_run_config`] / [`Ide::active_launch`].
//! * **Tasks** (`workflow::tasks`): Run > Run Task (Shift+Ctrl+B) lists the
//!   project's tasks (cargo commands and aliases, xtask, nimble tasks, `zig
//!   build` steps, justfile recipes, the user's `.rust-studio/tasks.toml`)
//!   and runs the chosen one with its output in Messages and its compiler
//!   messages in Problems.

mod dialog;
mod sequence;

use std::path::{Path, PathBuf};

use super::*;
use crate::designer::build::{BuildEvent, BuildStep};
use crate::lang::Language;
use crate::workflow::cargo::Caught;
use crate::workflow::runconfig::{self, Console, Launch, RunConfig, RunConfigs};
use crate::workflow::tasks::{self, Task};

pub const RUN: &str = "Run.RunConfiguration";
pub const SELECT: &str = "Run.SelectConfiguration";
pub const EDIT: &str = "Run.EditConfigurations";
pub const RUN_TASK: &str = "Run.RunTask";
pub const RERUN_TASK: &str = "Run.RerunTask";
pub const CONFIGURE_TASKS: &str = "Run.ConfigureTasks";
pub const STOP_ALL: &str = "Run.StopAllLaunched";
pub const SHOW_PLAN: &str = "Run.ShowLaunchSteps";

const M: &str = "&Run";
/// The combo's first item: F9 as it is.
pub const DEFAULT_ITEM: &str = "Default run";
pub const EDIT_ITEM: &str = "Edit Configurations...";

pub fn active_key(root: &Path) -> String {
    format!(
        "runcfg.active.{}",
        root.to_string_lossy().replace('\\', "/").to_lowercase()
    )
}

/// The launch waiting for its build.
struct Pending {
    config: RunConfig,
    dir: PathBuf,
    caught: Caught,
    /// A before-launch `config:` step: build only, launch nothing (`sequence.rs`).
    build_only: bool,
    /// A member of a compound: its program runs beside the others (`sequence.rs`).
    member: bool,
}

#[derive(Default)]
pub struct RunConfigFeature {
    /// The before-launch steps and compound members being run (`sequence.rs`).
    seq: Option<sequence::Seq>,
    build_only_next: bool,
    member_next: bool,
    stepping: bool,
    sync_result: Option<bool>,
    /// The programs a compound started (Stop All kills them).
    extra_jobs: Vec<crate::designer::build::Job>,
    /// The project's configurations (saved and discovered).
    pub configs: RunConfigs,
    root: Option<PathBuf>,
    combo: Option<Handle<ComboBox>>,
    /// The combo's items after the default: configuration names.
    combo_names: Vec<String>,
    pending: Option<Pending>,
    /// F9's own build is running; the active configuration runs after it.
    chained: bool,
    /// What runs after the chained build (`None`: the active one).
    chained_config: Option<RunConfig>,
    /// The chained build prepared the project (the form saved, its
    /// handlers written).
    prepared: bool,
    /// The task running (its label).
    task_running: Option<String>,
    last_task: Option<Task>,
    /// Programs launched (tests): `(configuration, program, args, cwd)`.
    pub launches: Vec<(String, PathBuf, Vec<String>, PathBuf)>,
}

impl IdeFeature for RunConfigFeature {
    fn id(&self) -> &'static str {
        "runcfg"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(RUN, "Run Active &Configuration")
                .menu(M)
                .group(20),
            CommandSpec::new(SELECT, "&Select Run Configuration...")
                .menu(M)
                .group(20)
                .key("Shift+Alt+F10"),
            CommandSpec::new(EDIT, "&Edit Configurations...")
                .menu(M)
                .group(20),
            CommandSpec::new(RUN_TASK, "Run &Task...")
                .menu(M)
                .group(30)
                .key("Shift+Ctrl+B"),
            CommandSpec::new(RERUN_TASK, "Rerun &Last Task")
                .menu(M)
                .group(30),
            CommandSpec::new(CONFIGURE_TASKS, "Con&figure Tasks...")
                .menu(M)
                .group(30),
            // Palette only: no menu access keys to spend.
            CommandSpec::new(STOP_ALL, "Run: Stop All Launched Configurations"),
            CommandSpec::new(
                SHOW_PLAN,
                "Run: Show Launch Steps of the Active Configuration",
            ),
        ]
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        let me = ide.component_id();
        // The box goes beside the build configuration's.
        let Some(bc) = ide.build_config else { return };
        let Some(parent) = app[bc].ctl.parent() else {
            return;
        };
        let c = app.create_control::<ComboBox>(Some(me), parent);
        {
            let cb = &mut app[c];
            cb.ctl.set_bounds(
                520,
                0,
                170,
                crate::designer::ide::core_construct::STATUS_ROW,
            );
            cb.ctl.set_align(Align::Right);
            cb.set_style(ComboBoxStyle::DropDownList);
            cb.ctl.set_hint("Run configuration: what F9 runs (program, arguments, environment, features...). Shift+Alt+F10 picks one; Run > Edit Configurations edits them.");
            cb.ctl.set_show_hint(true);
            cb.on_select.set(move |app, sender, _| {
                let i = sender
                    .downcast_ref::<ComboBox>()
                    .map_or(-1, |c| c.item_index());
                app.defer_until_back(sender.base().id(), move |app| {
                    with_feature::<RunConfigFeature, _>(app, me, |f, ide, app| {
                        f.combo_selected(ide, app, i)
                    });
                });
            });
        }
        self.combo = Some(c);
        self.reload(ide, app);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            RUN => match self.active_config() {
                Some(c) => {
                    let c = c.clone();
                    self.run_config(ide, app, c);
                }
                None => ide.execute(app, IdeCommand::RunApp),
            },
            SELECT => self.select_dialog(ide, app),
            EDIT => self.edit_dialog(ide, app),
            RUN_TASK => self.pick_task(ide, app),
            RERUN_TASK => match self.last_task.clone() {
                Some(t) => self.run_task(ide, app, t),
                None => self.pick_task(ide, app),
            },
            CONFIGURE_TASKS => self.configure_tasks(ide, app),
            STOP_ALL => self.stop_all_command(ide, app),
            SHOW_PLAN => self.show_plan(ide, app),
            _ => {}
        }
    }

    /// F9 (Run > Run) with a configuration active runs it: one build with
    /// its flags, then its program (a Python file in the editor still runs
    /// as Python).
    fn claim_command(&mut self, ide: &mut Ide, app: &mut App, cmd: IdeCommand) -> bool {
        // Stop (Ctrl+F2) ends the programs of a compound too.
        if cmd == IdeCommand::ProgramReset {
            return self.stop_for_program_reset(ide, app);
        }
        if cmd != IdeCommand::RunApp
            || ide
                .active_path(app)
                .and_then(|p| crate::lang::for_path(&p))
                .is_some_and(|l| l.runs_files_directly())
        {
            return false;
        }
        let Some(c) = self.active_config().cloned() else {
            return false;
        };
        self.run_config(ide, app, c);
        true
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::ProjectOpened(_) | IdeEvent::ActiveRootChanged(_) => {
                self.seq = None;
                self.reload(ide, app)
            }
            // The programs a compound started end with the project and with the IDE (TRUST-19).
            IdeEvent::ProjectClosed(_) => {
                self.seq = None;
                self.kill_members();
                self.reload(ide, app)
            }
            IdeEvent::Shutdown => {
                self.seq = None;
                self.kill_members();
            }
            IdeEvent::FileSaved(p)
                if p.file_name().is_some_and(|n| {
                    n == runconfig::FILE || n.eq_ignore_ascii_case("Cargo.toml")
                }) =>
            {
                self.reload(ide, app)
            }
            // F9 with a configuration active: Run's own build (and the
            // form's preparation) first, then the configuration's.
            IdeEvent::BuildStarted(_)
                if ide.run_after_build
                    && self.pending.is_none()
                    && self.active_config().is_some() =>
            {
                ide.run_after_build = false;
                self.chained = true;
            }
            IdeEvent::BuildFinished { success } => self.build_finished(ide, app, *success),
            _ => {}
        }
    }
}

impl RunConfigFeature {
    /// The active configuration (`None`: the default run).
    pub fn active_config(&self) -> Option<&RunConfig> {
        self.configs.active()
    }

    /// The project folder and its language: the form's project, else the
    /// folder's.
    fn project(ide: &Ide, app: &mut App) -> Option<(PathBuf, &'static dyn Language)> {
        let file = ide
            .with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten()
            .filter(|_| !ide.form_closed);
        let form = file
            .as_deref()
            .and_then(|p| crate::lang::form_project(Path::new(p)));
        form.or_else(|| {
            ide.project_root
                .clone()
                .and_then(|r| crate::lang::of_project(&r).map(|l| (r, l)))
        })
    }

    /// Reads the project's configurations again and fills the box.
    pub fn reload(&mut self, ide: &mut Ide, app: &mut App) {
        let root = Self::project(ide, app).map(|(r, _)| r);
        let mut configs = root
            .as_deref()
            .map(runconfig::load_reporting)
            .unwrap_or_default();
        // A file that cannot be read is said so, not shown as "no configurations" (KIT-11).
        let task_error = root.as_deref().and_then(tasks::user_tasks_error);
        if let Some(e) = configs.load_error.clone() {
            ide.set_status(
                app,
                format!("run.toml could not be read ({e}); the configurations in it are not shown. Fix the file or it will be replaced (a copy is kept as run.toml.bak) when configurations are saved."),
            );
        } else if let Some(e) = task_error {
            ide.set_status(
                app,
                format!("tasks.toml could not be read ({e}); its tasks are not shown."),
            );
        }
        if let Some(r) = &root {
            configs.merge_discovered(runconfig::discover(r));
            if let Some(a) = ide.feature_setting(&active_key(r)) {
                configs.active = if a == "-" {
                    String::new()
                } else {
                    a.to_string()
                };
            }
        }
        if configs.active().is_none() {
            configs.active.clear();
        }
        self.configs = configs;
        self.root = root;
        // The build configuration follows the active run configuration's.
        if let Some(p) = self
            .active_config()
            .map(|c| c.profile.trim().to_string())
            .filter(|p| !p.is_empty())
            && p != ide.build_profile()
        {
            ide.set_build_config(app, &p);
        }
        self.fill_combo(app);
    }

    fn fill_combo(&mut self, app: &mut App) {
        let Some(c) = self.combo else { return };
        self.combo_names = self
            .configs
            .configs
            .iter()
            .map(|c| c.name.clone())
            .collect();
        let mut items = vec![DEFAULT_ITEM.to_string()];
        items.extend(self.combo_names.iter().cloned());
        items.push(EDIT_ITEM.to_string());
        let at = self
            .combo_names
            .iter()
            .position(|n| *n == self.configs.active)
            .map_or(0, |i| i + 1);
        let cb = &mut app[c];
        cb.items_mut().set_from_vec(items);
        cb.set_item_index(at as i32);
        let hint = match self.configs.active() {
            Some(a) => format!("Run configuration {}: {}. Shift+Alt+F10 picks another; Run > Edit Configurations edits them.", a.name, a.summary()),
            None => "Run configuration: F9 runs the project as it is. Pick or make a configuration for arguments, environment, features, a binary or an example (Run > Edit Configurations).".to_string(),
        };
        cb.ctl.set_hint(hint);
        cb.ctl.set_enabled(self.root.is_some());
    }

    fn combo_selected(&mut self, ide: &mut Ide, app: &mut App, i: i32) {
        let Ok(i) = usize::try_from(i) else { return };
        if i == self.combo_names.len() + 1 {
            self.fill_combo(app);
            self.edit_dialog(ide, app);
            return;
        }
        let name = if i == 0 {
            String::new()
        } else {
            self.combo_names.get(i - 1).cloned().unwrap_or_default()
        };
        self.set_active(ide, app, &name);
    }

    /// Makes `name` the active configuration (empty: the default run).
    pub fn set_active(&mut self, ide: &mut Ide, app: &mut App, name: &str) {
        self.configs.active = if self.configs.by_name(name).is_some() {
            name.to_string()
        } else {
            String::new()
        };
        if let Some(r) = self.root.clone() {
            let v = if self.configs.active.is_empty() {
                "-".to_string()
            } else {
                self.configs.active.clone()
            };
            ide.set_feature_setting(app, &active_key(&r), v);
        }
        // The build configuration follows the run configuration's.
        if let Some(p) = self
            .active_config()
            .map(|c| c.profile.trim().to_string())
            .filter(|p| !p.is_empty())
            && p != ide.build_profile()
        {
            ide.set_build_config(app, &p);
        }
        self.fill_combo(app);
        match self.active_config() {
            Some(c) => {
                let s = format!("F9 now runs {}: {}.", c.name, c.summary());
                ide.set_status(app, s);
            }
            None => ide.set_status(app, "F9 runs the project as it is."),
        }
    }

    /// A workspace: `Run: <root> / <configuration>` for every root's configurations (each root keeps its own), and
    /// the choice makes that root the active one, so F9 and Build act on it.
    fn select_root_dialog(&mut self, ide: &mut Ide, app: &mut App) {
        let mut rows: Vec<String> = Vec::new();
        let mut targets: Vec<(PathBuf, String)> = Vec::new();
        let roots: Vec<(String, PathBuf)> = ide
            .roots()
            .iter()
            .filter(|r| !r.is_missing())
            .map(|r| (r.display_name(), r.path.clone()))
            .collect();
        for (name, root) in roots {
            if crate::lang::of_project(&root).is_none() {
                continue;
            }
            let mut configs = runconfig::load(&root);
            configs.merge_discovered(runconfig::discover(&root));
            rows.push(format!("Run: {name} / {DEFAULT_ITEM}"));
            targets.push((root.clone(), String::new()));
            for c in &configs.configs {
                rows.push(format!("Run: {name} / {}    ({})", c.name, c.summary()));
                targets.push((root.clone(), c.name.clone()));
            }
        }
        if rows.is_empty() {
            ide.set_status(
                app,
                "No root of the workspace is a project with run configurations.",
            );
            return;
        }
        let Some(i) = quick_pick_dialog(
            app,
            "Select Root and Run Configuration",
            "Root / configuration",
            rows,
            false,
        ) else {
            return;
        };
        let (root, config) = targets[i].clone();
        ide.set_active_root(app, &root);
        self.reload(ide, app);
        self.set_active(ide, app, &config);
    }

    fn select_dialog(&mut self, ide: &mut Ide, app: &mut App) {
        if ide.workspace().is_multi() {
            return self.select_root_dialog(ide, app);
        }
        self.reload(ide, app);
        if self.root.is_none() {
            ide.set_status(
                app,
                "Run configurations belong to a project: open or create one first.",
            );
            return;
        }
        let mut rows = vec![format!("{DEFAULT_ITEM}    (F9 runs the project as it is)")];
        rows.extend(
            self.configs
                .configs
                .iter()
                .map(|c| format!("{}    ({})", c.name, c.summary())),
        );
        rows.push(EDIT_ITEM.to_string());
        let Some(i) = quick_pick_dialog(
            app,
            "Select Run Configuration",
            "Configuration",
            rows,
            false,
        ) else {
            return;
        };
        self.combo_selected(ide, app, i as i32);
    }

    fn edit_dialog(&mut self, ide: &mut Ide, app: &mut App) {
        self.reload(ide, app);
        let Some(root) = self.root.clone() else {
            ide.set_status(
                app,
                "Run configurations belong to a project: open or create one first.",
            );
            return;
        };
        let language = crate::lang::of_project(&root).map_or("rust", |l| l.id());
        let mut saved = self.configs.saved();
        // A discovered configuration that is active gets a saved copy to edit.
        let mut select = saved
            .iter()
            .position(|c| c.name == self.configs.active)
            .unwrap_or(0);
        if let Some(a) = self.active_config().filter(|c| c.discovered).cloned() {
            let mut c = a;
            c.discovered = false;
            c.name = c.name.replace(": ", " ");
            if !saved.iter().any(|s| s.name == c.name) {
                saved.push(c);
            }
            select = saved.len() - 1;
        }
        let profiles: Vec<String> = ide
            .build_configs(app)
            .iter()
            .map(|c| c.profile.clone())
            .collect();
        let (bins, examples) = if language == "rust" {
            runconfig::cargo_targets(
                &root,
                &std::fs::read_to_string(root.join("Cargo.toml")).unwrap_or_default(),
            )
        } else {
            (Vec::new(), Vec::new())
        };
        let Some((edited, chosen)) = dialog::edit_configurations(
            app,
            saved,
            select,
            &profiles,
            &bins,
            &examples,
            language == "rust",
        ) else {
            return;
        };
        let mut set = RunConfigs {
            configs: edited,
            active: chosen.unwrap_or_default(),
            ..Default::default()
        };
        match runconfig::save(&root, &set) {
            Ok(f) => ide.set_status(
                app,
                format!("Saved the run configurations in {}.", f.display()),
            ),
            Err(e) => {
                ide.set_status(app, format!("Could not save the run configurations: {e}"));
                return;
            }
        }
        set.merge_discovered(runconfig::discover(&root));
        let active = set.active.clone();
        self.configs = set;
        self.set_active(ide, app, &active);
    }

    // ---- running ------------------------------------------------------------------------

    /// Builds (when the configuration asks) and runs `config`.
    pub fn run_config(&mut self, ide: &mut Ide, app: &mut App, config: RunConfig) {
        if !ide.require_workspace_trust(app, "Running a run configuration") {
            return;
        }
        // Before-launch steps or a compound: `sequence.rs` runs the steps, each member
        // reaches here again without them.
        if sequence::needs_sequence(&config) {
            return self.start_sequence(ide, app, config);
        }
        // A configuration that runs in WSL builds and runs there.
        if config.wsl_distro().is_some()
            && ide
                .with_feature::<super::wsl::WslFeature, _>(app, |w, ide, app| {
                    w.run_config(ide, app, config.clone())
                })
                .is_some()
        {
            return;
        }
        let Some((dir, language)) = Self::project(ide, app) else {
            ide.set_status(app, "Open a project to run a configuration.");
            return;
        };
        // The folder that runs may be another project than the open one (TRUST-04).
        if !ide.require_trust_for(app, &dir, "Running a run configuration") {
            return;
        }
        if ide.building {
            ide.set_status(
                app,
                "A build is running; run when it is done (Ctrl+F2 stops it).",
            );
            return;
        }
        // A form project: Run's own preparation (handler stubs, the form
        // saved) and build first.
        let form_open = ide
            .with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten()
            .filter(|_| !ide.form_closed)
            .is_some();
        if form_open && !self.prepared && config.build {
            ide.start_build(app, false);
            if ide.building {
                self.chained = true;
                self.chained_config = Some(config);
            }
            return;
        }
        if !config.build && !config.program.trim().is_empty() {
            let caught = Caught::default();
            let member = std::mem::take(&mut self.member_next);
            self.launch(
                ide,
                app,
                Pending {
                    config,
                    dir,
                    caught,
                    build_only: false,
                    member,
                },
            );
            return;
        }
        let Some(program) = ide.toolchain_of(language) else {
            ide.toolchain_missing(app, language, true);
            return;
        };
        if !ide.save_modified_docs(app) {
            return;
        }
        if let Some(job) = ide.run_job.take() {
            job.kill();
        }
        let profile = config.effective_profile(&ide.build_profile()).to_string();
        let caught = Caught::default();
        let me = ide.me();
        let sender = app.sender();
        let (how, job) = if language.id() == "rust" {
            let args = config.cargo_build_args(&ide.build_profile());
            let how = crate::workflow::command_line(
                "cargo",
                &args[..1]
                    .iter()
                    .cloned()
                    .chain(args[3..].iter().cloned())
                    .collect::<Vec<_>>(),
            );
            let step = crate::workflow::cargo::json_step(
                &program,
                args,
                &dir,
                Vec::new(),
                config.wanted(),
                &caught,
                false,
            );
            let job = crate::designer::build::start_steps(vec![step], None, move |ev| {
                sender.queue(move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.build_event(app, ev));
                });
            });
            (how, Some(job))
        } else {
            let exe = caught.executable.clone();
            let cb: crate::lang::BuildCallback = Box::new(move |ev| {
                if let BuildEvent::Finished { executable, .. } = &ev {
                    *exe.lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) = executable.clone();
                }
                sender.queue(move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.build_event(app, ev));
                });
            });
            (
                language.build_command_line(&profile),
                language.build(&dir, &profile, &program, cb),
            )
        };
        let Some(job) = job else {
            ide.set_status(
                app,
                format!("{} projects are not built by Final Forge.", language.name()),
            );
            return;
        };
        let tool = language.toolchain().map_or("the build", |t| t.program());
        let build_only = std::mem::take(&mut self.build_only_next);
        let member = std::mem::take(&mut self.member_next);
        self.start_pending(
            ide,
            app,
            job,
            &how,
            tool,
            Pending {
                config,
                dir,
                caught,
                build_only,
                member,
            },
        );
    }

    /// The build `job` (shown as `how`, by `tool`) is running for `p`:
    /// its lines go to Messages, and `p` launches when it succeeds.
    fn start_pending(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        job: crate::designer::build::Job,
        how: &str,
        tool: &'static str,
        p: Pending,
    ) {
        let name = crate::designer::codegen::package_name(&p.dir);
        let dir = p.dir.clone();
        ide.clear_messages(app);
        ide.add_message(
            app,
            format!(
                "Building {name} for {} ({how}) in {}",
                p.config.name,
                dir.display()
            ),
            None,
        );
        ide.show_bottom_page(app, ide.messages_page);
        ide.building = true;
        ide.toolchain_missing = false;
        ide.run_after_build = false;
        ide.build_dir = Some(dir.clone());
        ide.build_tool = tool;
        ide.build_job = Some(job);
        ide.set_status(app, format!("Building {name} for {}...", p.config.name));
        self.pending = Some(p);
        ide.feature_event(app, &IdeEvent::BuildStarted(&dir));
    }

    /// Builds the project in `dir` with `steps` (by `tool`, shown as
    /// `how`), then runs the program of `config` (relative to `dir`) in it
    /// as F9 runs it: a lesson of a language tour (`zig build
    /// lesson05_functions`, then `zig-out/bin/lesson05_functions`).
    pub fn build_steps_and_run(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        dir: &Path,
        config: RunConfig,
        how: &str,
        (tool, steps): (&'static str, Vec<BuildStep>),
    ) {
        if ide.building {
            ide.set_status(
                app,
                "A build is running; run when it is done (Ctrl+F2 stops it).",
            );
            return;
        }
        if !ide.save_modified_docs(app) {
            return;
        }
        if let Some(job) = ide.run_job.take() {
            job.kill();
        }
        let (sender, me) = (app.sender(), ide.me());
        let job = crate::designer::build::start_steps(steps, None, move |ev| {
            sender.queue(move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.build_event(app, ev));
            });
        });
        self.start_pending(
            ide,
            app,
            job,
            how,
            tool,
            Pending {
                config,
                dir: dir.to_path_buf(),
                caught: Caught::default(),
                build_only: false,
                member: false,
            },
        );
    }

    fn build_finished(&mut self, ide: &mut Ide, app: &mut App, success: bool) {
        if let Some(label) = self.task_running.take() {
            let errors = ide
                .build_messages
                .iter()
                .flatten()
                .filter(|m| m.is_error())
                .count();
            let warnings = ide
                .build_messages
                .iter()
                .flatten()
                .filter(|m| m.level.starts_with("warning"))
                .count();
            let verdict = if success { "finished" } else { "failed" };
            let more = if errors + warnings > 0 {
                " (Problems lists them; double-click one in Messages to go to it)"
            } else {
                ""
            };
            ide.set_status(
                app,
                format!("Task {label} {verdict}: {errors} error(s), {warnings} warning(s){more}."),
            );
            self.seq_continue(ide, app, success);
            return;
        }
        if std::mem::take(&mut self.chained) {
            let config = self
                .chained_config
                .take()
                .or_else(|| self.active_config().cloned());
            if success && let Some(c) = config {
                self.prepared = true;
                self.run_config(ide, app, c);
                self.prepared = false;
            } else if !success {
                self.seq_continue(ide, app, false);
            }
            return;
        }
        let Some(p) = self.pending.take() else { return };
        if success && p.build_only {
            self.seq_continue(ide, app, true);
        } else if success {
            self.launch(ide, app, p);
        } else {
            self.seq_continue(ide, app, false);
        }
    }

    /// Runs the program of `p` (built, or named by the configuration); a sequence goes on
    /// (or stops) with the outcome.
    fn launch(&mut self, ide: &mut Ide, app: &mut App, p: Pending) {
        let ok = self.launch_program(ide, app, p);
        self.seq_launched(ide, app, ok);
    }

    fn launch_program(&mut self, ide: &mut Ide, app: &mut App, p: Pending) -> bool {
        let Launch {
            program,
            args,
            cwd,
            env,
        } = p.config.launch(&p.dir);
        let Some(exe) = program.or_else(|| p.caught.executable()) else {
            ide.set_status(app, format!("Built, but there is no program to run for {} (a library? set its Program in Run > Edit Configurations).", p.config.name));
            return false;
        };
        if !cwd.is_dir() {
            ide.set_status(
                app,
                format!(
                    "The working folder of {} does not exist: {}",
                    p.config.name,
                    cwd.display()
                ),
            );
            return false;
        }
        self.launches.push((
            p.config.name.clone(),
            exe.clone(),
            args.clone(),
            cwd.clone(),
        ));
        let label = exe
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        if p.config.console == Console::Terminal {
            let done = ide
                .with_feature::<super::terminal::TerminalFeature, _>(app, |t, ide, app| {
                    t.run_program(ide, app, &label, &exe, args.clone(), (&cwd, &env))
                });
            if done.is_some() {
                ide.set_status(
                    app,
                    format!(
                        "Running {} ({}) in the terminal.",
                        p.config.name,
                        exe.display()
                    ),
                );
                return true;
            }
        }
        if p.member {
            self.launch_member(ide, app, &p.config.name, (&exe, &args), (&cwd, &env));
            return true;
        }
        if let Some(job) = ide.run_job.take() {
            job.kill();
        }
        if let Some(lb) = ide.output {
            app[lb].items_mut().clear();
        }
        let shown = crate::workflow::command_line(&exe.display().to_string(), &args);
        ide.add_output(
            app,
            format!("Running {} ({shown}) in {}", p.config.name, cwd.display()),
        );
        for (k, v) in &env {
            ide.add_output(app, format!("  {k}={v}"));
        }
        ide.show_bottom_page(app, ide.output_page);
        let (sender, me) = (app.sender(), ide.me());
        ide.run_job = Some(crate::designer::build::start_run_with_env(
            &exe,
            &cwd,
            &args,
            &env,
            move |ev| {
                sender.queue(move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.run_event(app, ev));
                });
            },
        ));
        ide.set_status(
            app,
            format!("Running {} ({label}). Ctrl+F2 stops it.", p.config.name),
        );
        true
    }

    // ---- tasks ------------------------------------------------------------------------------

    /// The project's tasks.
    pub fn tasks(&self, ide: &Ide) -> Vec<Task> {
        let Some(root) = self.root.clone().or_else(|| ide.project_root.clone()) else {
            return Vec::new();
        };
        let language = crate::lang::of_project(&root).map_or("", |l| l.id());
        tasks::discover(&root, language)
    }

    fn pick_task(&mut self, ide: &mut Ide, app: &mut App) {
        self.reload(ide, app);
        if self.root.is_none() {
            ide.set_status(
                app,
                "Tasks belong to a project: open one first (Run > Configure Tasks adds your own).",
            );
            return;
        }
        let list = self.tasks(ide);
        let mut rows: Vec<String> = list.iter().map(Task::row).collect();
        rows.push("Configure Tasks...    (add your own in .rust-studio/tasks.toml)".into());
        let Some(i) = quick_pick_dialog(app, "Run Task", "Task", rows, false) else {
            return;
        };
        match list.get(i) {
            Some(t) => self.run_task(ide, app, t.clone()),
            None => self.configure_tasks(ide, app),
        }
    }

    /// Runs `task` with its output in Messages and its compiler messages
    /// in Problems.
    pub fn run_task(&mut self, ide: &mut Ide, app: &mut App, task: Task) {
        if !ide.require_workspace_trust(app, "Running a task") {
            return;
        }
        let Some(root) = self.root.clone().or_else(|| ide.project_root.clone()) else {
            ide.set_status(app, "Open a project to run its tasks.");
            return;
        };
        if !ide.require_trust_for(app, &root, "Running a task") {
            return;
        }
        let Some((program, args)) = task.program_and_args() else {
            return;
        };
        let dir = crate::workflow::resolve(&root, &task.cwd);
        let program = resolve_tool(ide, &program);
        let mut env = task.env.clone();
        // The task's own PATH wins (TRUST-22).
        if !env.iter().any(|(k, _)| k.eq_ignore_ascii_case("PATH"))
            && let Some(p) = crate::designer::toolchain::path_with_cargo_bin()
        {
            env.push(("PATH".into(), p.to_string_lossy().into_owned()));
        }
        let step = BuildStep::Run {
            program,
            args,
            dir: dir.clone(),
            env,
            read: tasks::line_reader(task.matcher),
            on_line: None,
        };
        let what = format!("task {}", task.label);
        if ide.run_steps_in_messages(app, &dir, &what, &task.command, vec![step]) {
            self.task_running = Some(task.label.clone());
            self.last_task = Some(task);
        }
    }

    fn configure_tasks(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(root) = self.root.clone().or_else(|| ide.project_root.clone()) else {
            ide.set_status(app, "Tasks belong to a project: open one first.");
            return;
        };
        let file = tasks::file_of(&root);
        if !file.exists() {
            let language = crate::lang::of_project(&root).map_or("rust", |l| l.id());
            let made = file
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|_| std::fs::write(&file, tasks::template(language)));
            if let Err(e) = made {
                ide.set_status(app, format!("Could not create {}: {e}", file.display()));
                return;
            }
        }
        ide.open_file(app, &file, None);
        ide.set_status(app, "Your tasks: each [[task]] has a name and a command. Run > Run Task (Shift+Ctrl+B) lists them.");
    }
}

/// `cargo`, `nim`, `nimble`, `zig`: the ones the IDE builds with.
pub fn resolve_tool(ide: &Ide, program: &str) -> PathBuf {
    let bare = program.trim_end_matches(".exe");
    if bare == "cargo" {
        return crate::designer::toolchain::cargo_command();
    }
    for l in crate::lang::all() {
        if let Some(t) = l.toolchain()
            && t.program().trim_end_matches(".exe") == bare
            && let Some(p) = ide.toolchain_of(*l)
        {
            return p;
        }
    }
    PathBuf::from(program)
}

impl Ide {
    /// Runs `steps` in `dir` the way a build runs: their lines in
    /// Messages, compiler messages in Problems, Ctrl+F2 stops them.
    /// `false` when a build is running already.
    pub fn run_steps_in_messages(
        &mut self,
        app: &mut App,
        dir: &Path,
        what: &str,
        command: &str,
        steps: Vec<BuildStep>,
    ) -> bool {
        if !self.require_trust_for(app, dir, "Running a task") {
            return false;
        }
        if self.building {
            self.set_status(
                app,
                "A build is running; try again when it is done (Ctrl+F2 stops it).",
            );
            return false;
        }
        if !self.save_modified_docs(app) {
            return false;
        }
        self.clear_messages(app);
        self.add_message(
            app,
            format!("Running {what} ({command}) in {}", dir.display()),
            None,
        );
        self.show_bottom_page(app, self.messages_page);
        self.building = true;
        self.toolchain_missing = false;
        self.run_after_build = false;
        self.build_dir = Some(dir.to_path_buf());
        self.build_tool = "the tool";
        let (sender, me) = (app.sender(), self.me());
        self.build_job = Some(crate::designer::build::start_steps(
            steps,
            None,
            move |ev| {
                sender.queue(move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.build_event(app, ev));
                });
            },
        ));
        self.set_status(app, format!("Running {what}..."));
        self.feature_event(app, &IdeEvent::BuildStarted(dir));
        true
    }

    /// The active run configuration of the project (`None`: the default
    /// run).  The debugger launches with it: [`Ide::active_launch`].
    pub fn active_run_config(&self) -> Option<RunConfig> {
        self.feature::<RunConfigFeature>()?.active_config().cloned()
    }

    /// How the active run configuration launches in project `dir`: the
    /// program (`None`: the build's), arguments, working folder and
    /// environment.
    pub fn active_launch(&self, dir: &Path) -> Option<Launch> {
        self.active_run_config().map(|c| c.launch(dir))
    }
}
