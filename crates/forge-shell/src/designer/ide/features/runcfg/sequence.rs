//! Before-launch steps and compound run configurations.
//!
//! A configuration may list `before = ["task:fmt", "config:codegen"]` and a compound lists the
//! configurations it starts together (`compound = ["server", "client"]`); both are kept in
//! `.rust-studio/run.toml` (`workflow::runconfig`, which also makes the plan: the ordered steps).
//! The steps run one after the other, each after the previous one succeeded:
//!
//! * `task:<name>` runs a task (Run > Run Task) and waits for it;
//! * `config:<name>` builds that configuration (after its own steps) and waits;
//! * a member of a compound is built and launched; its program keeps running while the next
//!   member starts, its lines carry a `[name]` prefix in the Output pane (a member that asks for
//!   the terminal gets a terminal tab), and Ctrl+F2 or Run: Stop All Launched Configurations
//!   ends them all.
//!
//! A step that fails stops the launch: Messages and the status line name the step.  Workspace
//! trust applies to the whole chain: `run_config` asks before it starts.

use std::collections::VecDeque;
use std::path::Path;

use super::*;
use crate::designer::ide::notifications::Severity;
use crate::workflow::runconfig::PlanStep;

/// The steps still to run.
pub(super) struct Seq {
    origin: RunConfig,
    queue: VecDeque<PlanStep>,
    current: Option<PlanStep>,
    started: Vec<String>,
}

pub(super) fn needs_sequence(c: &RunConfig) -> bool {
    !c.before.is_empty() || !c.compound.is_empty()
}

/// `c` without its steps and members: what one step of the plan runs.
fn plain(c: &RunConfig) -> RunConfig {
    let mut c = c.clone();
    c.before.clear();
    c.compound.clear();
    c
}

/// The task `name` stands for: its label, or `cargo <name>`.
fn find_task(tasks: Vec<Task>, name: &str) -> Option<Task> {
    let cargo = format!("cargo {name}");
    tasks
        .into_iter()
        .find(|t| t.label.eq_ignore_ascii_case(name) || t.label.eq_ignore_ascii_case(&cargo))
}

impl RunConfigFeature {
    /// Whether a sequence is running (tests).
    pub fn sequence_running(&self) -> bool {
        self.seq.is_some()
    }

    /// How many programs a compound started that still run (tests).
    pub fn running_members(&self) -> usize {
        self.extra_jobs.iter().filter(|j| j.is_running()).count()
    }

    pub(super) fn start_sequence(&mut self, ide: &mut Ide, app: &mut App, config: RunConfig) {
        if self.seq.is_some() {
            ide.set_status(
                app,
                "Another launch is still running its steps; wait for it or press Ctrl+F2.",
            );
            return;
        }
        if ide.building {
            ide.set_status(
                app,
                "A build is running; run when it is done (Ctrl+F2 stops it).",
            );
            return;
        }
        let plan = match self.configs.plan(&config) {
            Ok(p) => p,
            Err(e) => {
                let text = format!("Cannot run {}: {e}.", config.name);
                self.report_failure(ide, app, text);
                return;
            }
        };
        self.extra_jobs.retain(|j| j.is_running());
        if !config.compound.is_empty() {
            self.kill_members();
            if let Some(lb) = ide.output {
                app[lb].items_mut().clear();
            }
        }
        self.seq = Some(Seq {
            origin: config,
            queue: plan.into(),
            current: None,
            started: Vec::new(),
        });
        self.seq_advance(ide, app);
    }

    /// Starts the next step, and the ones after it while they finish at once.
    fn seq_advance(&mut self, ide: &mut Ide, app: &mut App) {
        loop {
            let Some(seq) = self.seq.as_mut() else { return };
            let Some(step) = seq.queue.pop_front() else {
                self.seq_done(ide, app);
                return;
            };
            seq.current = Some(step.clone());
            self.sync_result = None;
            self.stepping = true;
            let started = self.start_step(ide, app, &step);
            self.stepping = false;
            if let Err(why) = started {
                self.seq_abort(ide, app, &step, &why);
                return;
            }
            match self.sync_result.take() {
                Some(true) => continue,
                Some(false) => {
                    self.seq_abort(ide, app, &step, "it did not start");
                    return;
                }
                None => {
                    if ide.building || self.pending.is_some() || self.chained {
                        return;
                    }
                    self.seq_abort(ide, app, &step, "it did not start");
                    return;
                }
            }
        }
    }

    fn start_step(&mut self, ide: &mut Ide, app: &mut App, step: &PlanStep) -> Result<(), String> {
        match step {
            PlanStep::Task(name) => {
                let task = find_task(self.tasks(ide), name)
                    .ok_or_else(|| format!("there is no task named {name}"))?;
                self.run_task(ide, app, task);
                Ok(())
            }
            PlanStep::Build(name) => {
                let cfg = self
                    .configs
                    .by_name(name)
                    .cloned()
                    .ok_or_else(|| format!("there is no configuration named {name}"))?;
                if !cfg.build {
                    self.sync_result = Some(true);
                    return Ok(());
                }
                self.build_only_next = true;
                self.run_config(ide, app, plain(&cfg));
                self.build_only_next = false;
                Ok(())
            }
            PlanStep::Launch(name) => {
                let seq = self.seq.as_ref().ok_or("the launch was stopped")?;
                let member = !seq.origin.compound.is_empty();
                let cfg = if *name == seq.origin.name {
                    seq.origin.clone()
                } else {
                    self.configs
                        .by_name(name)
                        .cloned()
                        .ok_or_else(|| format!("there is no configuration named {name}"))?
                };
                self.member_next = member;
                self.run_config(ide, app, plain(&cfg));
                self.member_next = false;
                Ok(())
            }
        }
    }

    /// A task or a build of the sequence ended.
    pub(super) fn seq_continue(&mut self, ide: &mut Ide, app: &mut App, ok: bool) {
        let Some(step) = self.seq.as_ref().and_then(|s| s.current.clone()) else {
            return;
        };
        if ok {
            self.seq_advance(ide, app);
        } else {
            self.seq_abort(ide, app, &step, "it failed");
        }
    }

    /// A program was launched (or could not be).
    pub(super) fn seq_launched(&mut self, ide: &mut Ide, app: &mut App, ok: bool) {
        if self.stepping {
            self.sync_result = Some(ok);
            if ok && let Some(s) = self.seq.as_mut() {
                s.started
                    .push(s.current.as_ref().map(PlanStep::label).unwrap_or_default());
            }
            return;
        }
        if self.seq.is_none() {
            return;
        }
        if ok && let Some(s) = self.seq.as_mut() {
            s.started
                .push(s.current.as_ref().map(PlanStep::label).unwrap_or_default());
        }
        self.seq_continue(ide, app, ok);
    }

    fn seq_done(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(seq) = self.seq.take() else { return };
        if !seq.origin.compound.is_empty() {
            ide.set_status(
                app,
                format!(
                    "Started {}: {}. Ctrl+F2 stops them all.",
                    seq.origin.name,
                    seq.origin.compound.join(", ")
                ),
            );
        }
    }

    /// A step failed: the launch stops, the step is named in Messages and the status line.
    fn seq_abort(&mut self, ide: &mut Ide, app: &mut App, step: &PlanStep, why: &str) {
        let Some(seq) = self.seq.take() else { return };
        let mut text = format!(
            "Before-launch step {} of {} failed ({why}); {} was not started.",
            step.label(),
            seq.origin.name,
            if seq.origin.compound.is_empty() {
                "the program"
            } else {
                "the compound"
            }
        );
        if matches!(step, PlanStep::Launch(_)) {
            text = format!(
                "Launching {} for {} failed ({why}); the compound stops.",
                step.label().trim_start_matches("launch "),
                seq.origin.name
            );
        }
        if !seq.origin.compound.is_empty() && self.kill_members() > 0 {
            text.push_str(" The programs it had started were stopped.");
        }
        self.report_failure(ide, app, text);
    }

    fn report_failure(&mut self, ide: &mut Ide, app: &mut App, text: String) {
        ide.add_message(app, text.clone(), None);
        ide.show_bottom_page(app, ide.messages_page);
        ide.set_status_as(
            app,
            Severity::Error,
            "Run",
            Some(crate::designer::ide::notifications::Action::open_pane(
                "Open Messages",
                "messages",
            )),
            text,
        );
    }

    /// Runs a compound member's program beside the others: its output carries `[name]`.
    pub(super) fn launch_member(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        name: &str,
        (exe, args): (&Path, &[String]),
        (cwd, env): (&Path, &[(String, String)]),
    ) {
        use crate::designer::build::RunEvent;
        let shown = crate::workflow::command_line(&exe.display().to_string(), args);
        ide.add_output(
            app,
            format!("[{name}] Running ({shown}) in {}", cwd.display()),
        );
        ide.show_bottom_page(app, ide.output_page);
        let (sender, me, tag) = (app.sender(), ide.me(), name.to_string());
        let job = crate::designer::build::start_run_with_env(exe, cwd, args, env, move |ev| {
            let tag = tag.clone();
            sender.queue(move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| match ev {
                    RunEvent::Stdout(l) | RunEvent::Stderr(l) => {
                        ide.add_output(app, format!("[{tag}] {l}"))
                    }
                    RunEvent::Exited(code) => {
                        let text = match code {
                            Some(c) => format!("[{tag}] Process exited with code {c}."),
                            None => format!("[{tag}] Process stopped."),
                        };
                        ide.add_output(app, text);
                    }
                });
            });
        });
        self.extra_jobs.push(job);
        ide.set_status(app, format!("Running {name}. Ctrl+F2 stops all."));
    }

    /// Kills the compound's programs; how many were running.
    pub(super) fn kill_members(&mut self) -> usize {
        let n = self.extra_jobs.iter().filter(|j| j.is_running()).count();
        // A finished member's process id may belong to anyone now (TRUST-18).
        for j in self.extra_jobs.iter().filter(|j| j.is_running()) {
            j.kill();
        }
        self.extra_jobs.clear();
        n
    }

    pub(super) fn stop_all_command(&mut self, ide: &mut Ide, app: &mut App) {
        let mut n = self.kill_members();
        if let Some(job) = ide.run_job.as_ref() {
            if job.is_running() {
                n += 1;
            }
            job.kill();
        }
        self.seq = None;
        ide.set_status(
            app,
            if n > 0 {
                format!("Stopped {n} launched program(s).")
            } else {
                "No program is running.".to_string()
            },
        );
    }

    /// Ctrl+F2: ends the compound's programs; true when that was all there was to stop.
    pub(super) fn stop_for_program_reset(&mut self, ide: &mut Ide, app: &mut App) -> bool {
        let n = self.kill_members();
        if n == 0 {
            return false;
        }
        ide.set_status(app, format!("Stopped {n} launched program(s)."));
        ide.run_job.is_none() && !ide.building
    }

    pub(super) fn show_plan(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(c) = self.active_config().cloned() else {
            ide.set_status(
                app,
                "No run configuration is active (Shift+Alt+F10 picks one).",
            );
            return;
        };
        ide.clear_messages(app);
        match self.configs.plan(&c) {
            Ok(plan) => {
                ide.add_message(app, format!("Steps of {}:", c.name), None);
                for (i, s) in plan.iter().enumerate() {
                    ide.add_message(app, format!("  {}. {}", i + 1, s.label()), None);
                }
                ide.set_status(
                    app,
                    format!(
                        "{} has {} step(s); Messages lists them.",
                        c.name,
                        plan.len()
                    ),
                );
            }
            Err(e) => {
                ide.add_message(app, format!("Cannot run {}: {e}.", c.name), None);
                ide.set_status(app, format!("Cannot run {}: {e}.", c.name));
            }
        }
        ide.show_bottom_page(app, ide.messages_page);
    }
}
