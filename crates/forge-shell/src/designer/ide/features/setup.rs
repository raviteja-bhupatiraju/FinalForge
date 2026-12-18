//! Setting up the languages: installing a missing toolchain or language
//! server (the recipes are `crate::lang::install`), always after the user
//! agreed to the exact commands, with what they print in the Output pane.
//!
//! * Opening a file whose language server is missing shows a bar over the
//!   editor (not a dialog): Install, Don't Ask Again (for that language),
//!   or close it.  Once a session per language.
//! * Compile and Run offer the missing build tool ([`Ide::offer_toolchain_install`]),
//!   and build when it is installed.
//! * Tools > Options > Languages and Python have an Install button beside
//!   each missing program ([`options_hook`]).
//! * Tools > Set Up Languages lists every language's programs, found or
//!   missing, and installs the ones ticked.
//!
//! A failed installation is reported in the Messages pane (the failing
//! command, its exit code, the end of its output, a hint for the usual
//! causes and the actions Retry, Open a terminal, Copy command, Show full
//! output: double-click one), and every flag it set is reset, so that
//! Retry, Tools > Set Up Languages and the offers work again.
//!
//! An installation is a job that runs on a worker; it does not need the
//! IDE while it runs (Tools > Options is modal), so its lines wait here
//! until the IDE takes them ([`deliver`]).  At the end the IDE's `PATH`
//! takes the new folders, each program is looked for again and the
//! language servers start for the open files.  Nothing is installed by a
//! test: without a stand-in runner ([`set_install_runner`]) only a real
//! session (one with a settings file) installs.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use super::*;
use crate::lang::install::{self, Failure, Part, Plan, Recipe};
use ccl::stdctrls::{CheckBox, Label};

pub const SET_UP: &str = "Setup.Languages";
pub const CANCEL_INSTALL: &str = "Setup.CancelInstall";

/// The feature setting (plus the language id) that turns the offer off.
const NO_OFFER: &str = "setup.no_offer.";

/// What a job tells its watcher.
pub enum JobNews<'a> {
    Line(&'a str),
    /// The end: the programs still not found, or why it failed.
    Done(&'a Result<Vec<String>, String>),
}

type Watch = Rc<dyn Fn(&mut App, JobNews<'_>)>;
/// What the IDE does when a job ends (whether it succeeded).
pub type Then = Box<dyn FnOnce(&mut Ide, &mut App, bool)>;

struct Job {
    id: u64,
    ide: ComponentId,
    plan: Plan,
    lines: Vec<String>,
    /// The lines the Output pane has.
    shown: usize,
    result: Option<Result<Vec<String>, String>>,
    watch: Option<Watch>,
    then: Option<Then>,
    /// Why it failed, in detail (the Messages pane shows it).
    failure: Option<install::Failure>,
    /// Set by Tools > Cancel Installation (PKG-12): the running step and its children end.
    cancel: Arc<std::sync::atomic::AtomicBool>,
}

/// The last failed installation: what Retry and the other actions of the Messages pane work on.
#[derive(Clone)]
struct LastFailure {
    /// The recipes a retry installs (the failed one and what comes after it).
    keys: Vec<&'static str>,
    names: String,
    failure: install::Failure,
}

/// The prefix of the `detail` of a Messages row that runs an action when double-clicked.
pub const ACTION: &str = "action:";

type Ended = (Result<Vec<String>, String>, Option<install::Failure>);

thread_local! {
    /// A job printed that Nim found no C compiler (the job's end then offers to install one).
    static NO_C_COMPILER: Cell<bool> = const { Cell::new(false) };
    static RUNNER: RefCell<Option<Arc<dyn install::Runner>>> = const { RefCell::new(None) };
    static JOBS: RefCell<Vec<Job>> = const { RefCell::new(Vec::new()) };
    static NEXT_JOB: Cell<u64> = const { Cell::new(1) };
    static LAST_FAILURE: RefCell<Option<LastFailure>> = const { RefCell::new(None) };
}

/// The recipes the last failed installation would install again (tests).
pub fn retry_keys() -> Vec<&'static str> {
    LAST_FAILURE.with(|l| {
        l.borrow()
            .as_ref()
            .map(|l| l.keys.clone())
            .unwrap_or_default()
    })
}

/// A stand-in for the installers (tests); `None`: the real ones.
pub fn set_install_runner(runner: Option<Arc<dyn install::Runner>>) {
    RUNNER.with(|r| *r.borrow_mut() = runner);
}

/// What runs installations here: the stand-in, else the system's in a
/// real session (`None` in tests, or with `FINAL_FORGE_NO_INSTALL`).
pub fn runner(ide: &Ide) -> Option<Arc<dyn install::Runner>> {
    RUNNER.with(|r| r.borrow().clone()).or_else(|| {
        (ide.settings_file.is_some() && std::env::var_os("FINAL_FORGE_NO_INSTALL").is_none())
            .then(|| Arc::new(install::SystemRunner) as Arc<dyn install::Runner>)
    })
}

/// Whether this IDE installs programs (see [`runner`]).
pub fn can_install(ide: &Ide) -> bool {
    runner(ide).is_some()
}

/// Whether recipe `key` is being installed.
pub fn installing(key: &str) -> bool {
    JOBS.with(|j| {
        j.borrow()
            .iter()
            .any(|j| j.result.is_none() && j.plan.recipes.iter().any(|r| r.key == key))
    })
}

/// Asks every running installation to stop; how many there were.
pub fn cancel_installations() -> usize {
    JOBS.with(|j| {
        let jobs = j.borrow();
        let running: Vec<_> = jobs.iter().filter(|j| j.result.is_none()).collect();
        for job in &running {
            job.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        running.len()
    })
}

/// The name of a recipe of `plan` that another job is installing right now.
fn busy_recipe(plan: &Plan) -> Option<&'static str> {
    plan.recipes
        .iter()
        .find(|r| installing(r.key))
        .map(|r| install::short_name(r))
}

/// Every language's paths of Tools > Options > Languages, for the
/// workers that look for programs.
pub fn paths_snapshot(ide: &Ide) -> Vec<(&'static str, crate::lang::ToolPaths)> {
    crate::lang::all()
        .iter()
        .map(|l| (l.id(), ide.settings.tool_paths(l.id())))
        .collect()
}

pub fn paths_in(
    snapshot: &[(&'static str, crate::lang::ToolPaths)],
    id: &str,
) -> crate::lang::ToolPaths {
    snapshot
        .iter()
        .find(|(l, _)| *l == id)
        .map(|(_, p)| p.clone())
        .unwrap_or_default()
}

/// The plan that installs `wanted` with what is missing before them.
pub fn plan_with(
    snapshot: &[(&'static str, crate::lang::ToolPaths)],
    wanted: &[&'static Recipe],
) -> Plan {
    install::plan(
        wanted,
        &|key| install::found(key, &|id| paths_in(snapshot, id)),
        install::Platform::current(),
        &|p| crate::lang::find_on_path(p).is_some(),
    )
}

/// Asks before installing: `intro`, then what the plan runs and where it
/// installs.  A plan of manual recipes only offers their download pages.
pub fn confirm(app: &mut App, intro: &str, plan: &Plan) -> bool {
    let text = install::confirmation(plan);
    let intro = if intro.is_empty() {
        String::new()
    } else {
        format!("{intro}\n\n")
    };
    if plan.recipes.is_empty() {
        let pages = plan.manual.iter().map(|r| r.page).collect::<Vec<_>>();
        if pages.is_empty() {
            return false;
        }
        let r = app.message_dlg(
            "Install",
            &format!(
                "{intro}{text}\n\nOpen the download page{}?",
                if pages.len() > 1 { "s" } else { "" }
            ),
            MsgDlgType::Information,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
        );
        if r == ModalResult::Yes && std::env::var_os("FINAL_FORGE_NO_BROWSER").is_none() {
            for p in pages {
                ccl::utils::open_url(p);
            }
        }
        return false;
    }
    let r = app.message_dlg(
        &format!("Install {}", plan.names()),
        &format!("{intro}{text}\n\nInstall now?"),
        MsgDlgType::Confirmation,
        MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
    );
    r == ModalResult::Yes
}

/// Starts installing `plan` with `runner` for IDE `ide` (it need not be
/// free: Tools > Options is modal); `watch` hears each line and the end,
/// `then` runs in the IDE when it ends.
pub fn start(
    app: &mut App,
    ide: ComponentId,
    snapshot: Vec<(&'static str, crate::lang::ToolPaths)>,
    runner: Arc<dyn install::Runner>,
    plan: Plan,
    watch: Option<Watch>,
    then: Option<Then>,
) -> u64 {
    let id = NEXT_JOB.with(|n| {
        let id = n.get();
        n.set(id + 1);
        id
    });
    let steps = plan.steps();
    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let worker_cancel = cancel.clone();
    let keys: Vec<&'static str> = plan.recipes.iter().map(|r| r.key).collect();
    let header = format!("Installing {}...", plan.names());
    JOBS.with(|j| {
        j.borrow_mut().push(Job {
            id,
            ide,
            plan,
            lines: vec![header],
            shown: 0,
            result: None,
            watch,
            then,
            failure: None,
            cancel,
        })
    });
    let sender = app.sender();
    std::thread::spawn(move || {
        let s = sender.clone();
        let report = move |line: String| {
            s.queue(move |app| news(app, id, Some(line), None));
        };
        let work = std::panic::AssertUnwindSafe(|| {
            install::run_steps_cancelable(&steps, runner.as_ref(), &report, &worker_cancel).map(
                |()| {
                    // The new folders, then each program looked for again.
                    runner.refresh();
                    keys.iter()
                        .filter(|k| !install::found(k, &|l| paths_in(&snapshot, l)))
                        .filter_map(|k| install::recipe(k))
                        .map(|r| install::short_name(r).to_string())
                        .collect::<Vec<String>>()
                },
            )
        });
        // A panic on the worker must still end the job: else the recipe would stay "being installed" for good.
        let outcome = std::panic::catch_unwind(work).unwrap_or_else(|p| {
            let why = p
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| p.downcast_ref::<String>().cloned())
                .unwrap_or_default();
            Err(install::Failure {
                error: format!("the installer stopped unexpectedly ({why})"),
                ..install::Failure::default()
            })
        });
        let ended: Ended = match outcome {
            Ok(missing) => (Ok(missing), None),
            Err(f) => (Err(f.error.clone()), Some(f)),
        };
        sender.queue(move |app| news(app, id, None, Some(ended)));
    });
    deliver_to(app, ide);
    id
}

/// A line or the end of job `id`, on the UI thread.
pub fn news(app: &mut App, id: u64, line: Option<String>, ended: Option<Ended>) {
    let found = JOBS.with(|j| {
        let mut jobs = j.borrow_mut();
        let job = jobs.iter_mut().find(|j| j.id == id)?;
        if let Some(l) = &line {
            job.lines.push(l.clone());
        }
        if let Some((r, f)) = &ended {
            job.result = Some(r.clone());
            job.failure = f.clone();
        }
        Some((job.ide, job.watch.clone()))
    });
    let Some((ide, watch)) = found else { return };
    if let Some(w) = watch {
        match (&line, &ended) {
            (Some(l), _) => w(app, JobNews::Line(l)),
            (_, Some((r, _))) => w(app, JobNews::Done(r)),
            _ => {}
        }
    }
    deliver_to(app, ide);
}

pub fn deliver_to(app: &mut App, ide: ComponentId) {
    app.with_taken_as::<Ide, _>(ide, |app, ide| deliver(ide, app));
}

/// The jobs' news the IDE has not had: their lines into the Output pane,
/// and for a job that ended the programs looked for again, the language
/// servers started again for the open files, and its `then`.
pub fn deliver(ide: &mut Ide, app: &mut App) {
    let me = ide.component_id();
    loop {
        let next = JOBS.with(|j| {
            let mut jobs = j.borrow_mut();
            let job = jobs
                .iter_mut()
                .find(|j| j.ide == me && (j.shown < j.lines.len() || j.result.is_some()))?;
            let first = job.shown == 0;
            let lines = job.lines[job.shown..].to_vec();
            job.shown = job.lines.len();
            let ended = job
                .result
                .clone()
                .map(|r| (r, job.plan.clone(), job.then.take(), job.failure.take()));
            let id = job.id;
            if ended.is_some() {
                jobs.retain(|j| j.id != id);
            }
            Some((first, lines, ended))
        });
        let Some((first, lines, ended)) = next else {
            return;
        };
        if first {
            if let Some(lb) = ide.output {
                app[lb].items_mut().clear();
            }
            ide.show_bottom_page(app, ide.output_page);
        }
        for l in lines {
            if crate::lang::nim_cc::means_no_c_compiler(&l) {
                NO_C_COMPILER.with(|c| c.set(true));
            }
            ide.add_output(app, l);
        }
        if let Some((result, plan, then, failure)) = ended {
            finished(ide, app, &plan, &result, failure);
            if let Some(then) = then {
                then(
                    ide,
                    app,
                    matches!(&result, Ok(missing) if missing.is_empty()),
                );
            }
        }
    }
}

/// A job ended: the servers of its languages again, then what it did (the
/// status says it, not a server's start).
pub fn finished(
    ide: &mut Ide,
    app: &mut App,
    plan: &Plan,
    result: &Result<Vec<String>, String>,
    failure: Option<install::Failure>,
) {
    let langs = plan.languages();
    for id in &langs {
        ide.language_options_changed(app, id);
    }
    for i in 0..ide.docs.len() {
        let path = ide.docs[i].path.clone();
        if crate::lang::for_path(&path).is_some_and(|l| langs.contains(&l.id())) {
            ide.doc_opened(app, i);
        }
    }
    let names = plan.names();
    match result {
        Ok(missing) if missing.is_empty() => {
            // Done: what a retry would have done is done.
            LAST_FAILURE.with(|l| {
                let mut l = l.borrow_mut();
                if l.as_ref().is_some_and(|f| {
                    f.keys
                        .iter()
                        .any(|k| plan.recipes.iter().any(|r| r.key == *k))
                }) {
                    *l = None;
                }
            });
            ide.add_output(app, format!("Installed {names}."));
            ide.set_status(app, format!("Installed {names}."));
        }
        Ok(missing) => {
            let text = format!(
                "The installation finished, but {} still cannot be found: see Output (a new PATH may need Final Forge to start again), or set the path in Tools > Options > Languages.",
                missing.join(", ")
            );
            ide.add_output(app, text.clone());
            ide.set_status(app, text.clone());
            ide.add_message(
                app,
                text.clone(),
                Some(crate::lang::BuildMessage {
                    level: "warning".into(),
                    text,
                    file: None,
                    line: 0,
                    column: 0,
                    detail: String::new(),
                }),
            );
            ide.show_bottom_page(app, ide.messages_page);
        }
        Err(e) => {
            ide.add_output(app, format!("Could not install {names}: {e}"));
            ide.set_status(app, format!("Could not install {names}. The Messages pane has the details; double-click Retry there to try again."));
            let failure = failure.unwrap_or_else(|| install::Failure {
                error: e.clone(),
                ..install::Failure::default()
            });
            ide.report_install_failure(app, plan, &failure);
            // nimble builds nimlangserver: no C compiler is the usual reason it fails.
            if NO_C_COMPILER.with(|c| c.replace(false)) {
                ide.nim_cc_problem(app, super::nimcc::After::Server);
            }
        }
    }
    NO_C_COMPILER.with(|c| c.set(false));
}

impl Ide {
    /// Puts a failed installation in the Messages pane: an error row, what to do about it, the actions (double-click one: [`Ide::install_message_action`]),
    /// the command, the exit code and the end of the output.
    pub fn report_install_failure(&mut self, app: &mut App, plan: &Plan, failure: &Failure) {
        let names = plan.names();
        let keys = install::resume_from(plan, &failure.recipe);
        LAST_FAILURE.with(|l| {
            *l.borrow_mut() = Some(LastFailure {
                keys,
                names: names.clone(),
                failure: failure.clone(),
            })
        });
        let what = install::recipe(&failure.recipe)
            .map_or(names.clone(), |r| install::short_name(r).to_string());
        let row = |level: &str, text: String, detail: String| crate::lang::BuildMessage {
            level: level.into(),
            text,
            file: None,
            line: 0,
            column: 0,
            detail,
        };
        self.clear_messages(app);
        let head = match failure.exit_code {
            Some(c) => format!("Could not install {names}: the command failed with exit code {c}"),
            None => format!("Could not install {names}: {}", failure.error),
        };
        self.add_message(
            app,
            head.clone(),
            Some(row("error", head, failure.output.join("\n"))),
        );
        if let Some(h) = failure.hint() {
            self.add_message(
                app,
                format!("Hint: {h}"),
                Some(row("note", format!("Hint: {h}"), String::new())),
            );
        }
        for (id, text) in [
            (
                "retry",
                format!(
                    "Retry: install {what} again (double-click). Steps that are done are skipped."
                ),
            ),
            (
                "terminal",
                "Open a terminal here (double-click; the command is copied)".to_string(),
            ),
            ("copy", "Copy command (double-click)".to_string()),
            (
                "output",
                format!(
                    "Show full output ({} lines, double-click)",
                    failure.output.len()
                ),
            ),
        ] {
            self.add_message(
                app,
                text.clone(),
                Some(row("note", text, format!("{ACTION}{id}"))),
            );
        }
        self.add_message(app, format!("Command: {}", failure.short_command()), None);
        if let Some(c) = failure.exit_code {
            self.add_message(app, format!("Exit code: {c}"), None);
        }
        if failure.output.is_empty() {
            self.add_message(app, "The command printed nothing.".to_string(), None);
        } else {
            let tail = failure.tail(install::TAIL_LINES);
            self.add_message(
                app,
                format!(
                    "Last {} of {} lines of output:",
                    tail.len(),
                    failure.output.len()
                ),
                None,
            );
            for l in tail.iter().filter(|l| !l.trim().is_empty()) {
                self.add_message(app, format!("    {}", l.trim_end()), None);
            }
        }
        self.show_bottom_page(app, self.messages_page);
        if let Some(lb) = self.messages {
            app[lb].set_item_index(0);
            app[lb].set_top_index(0);
        }
    }

    /// A double-click on an action row of a failed installation (the `detail` of the row is [`ACTION`] and its id).
    pub fn install_message_action(&mut self, app: &mut App, action: &str) {
        let Some(last) = LAST_FAILURE.with(|l| l.borrow().clone()) else {
            self.set_status(app, "Nothing to retry: that installation worked since.");
            return;
        };
        match action {
            "retry" => {
                let keys: Vec<&str> = last.keys.clone();
                if !self.install_recipes(
                    app,
                    &keys,
                    &format!("Trying to install {} again.", last.names),
                    None,
                ) && !keys.iter().any(|k| installing(k))
                {
                    self.set_status(app, format!("{} cannot be installed from here: Tools > Set Up Languages, or run the command in a terminal.", last.names));
                }
            }
            "terminal" => {
                app.set_clipboard_text(&last.failure.command);
                self.run_feature_command(app, "Terminal.New");
                self.set_status(app, "The failed command is on the clipboard: paste it in the terminal to run it by hand.");
            }
            "copy" => {
                app.set_clipboard_text(&last.failure.command);
                self.set_status(app, "Copied the failed command.");
            }
            "output" => {
                if let Some(lb) = self.output {
                    app[lb].items_mut().clear();
                }
                for l in &last.failure.output {
                    self.add_output(app, l.clone());
                }
                self.show_bottom_page(app, self.output_page);
                self.set_status(
                    app,
                    format!(
                        "The whole output of the failed installation: {} lines.",
                        last.failure.output.len()
                    ),
                );
            }
            _ => {}
        }
    }

    /// Installs language `lang`'s toolchain or server after asking
    /// (`intro` first); `watch` hears the job, `then` runs at its end.
    /// Whether it started.
    pub fn install_language_part(
        &mut self,
        app: &mut App,
        lang: &str,
        part: Part,
        intro: &str,
        watch: Option<Watch>,
        then: Option<Then>,
    ) -> bool {
        let Some(recipe) = install::recipe_for(lang, part) else {
            return false;
        };
        if installing(recipe.key) {
            self.set_status(
                app,
                format!(
                    "{} is being installed (see Output).",
                    install::short_name(recipe)
                ),
            );
            return false;
        }
        let Some(runner) = runner(self) else {
            self.set_status(
                app,
                format!(
                    "{} is missing: {}",
                    install::short_name(recipe),
                    recipe.page
                ),
            );
            return false;
        };
        let snapshot = paths_snapshot(self);
        let plan = plan_with(&snapshot, &[recipe]);
        if let Some(name) = busy_recipe(&plan) {
            self.set_status(
                app,
                format!("{name} is being installed by another job (see Output)."),
            );
            return false;
        }
        if !confirm(app, intro, &plan) {
            return false;
        }
        start(
            app,
            self.component_id(),
            snapshot,
            runner,
            plan,
            watch,
            then,
        );
        true
    }

    /// Installs the program of recipe `key` (Inno Setup, WiX: the tools of
    /// Project > Deployment) after asking (`intro` first); `then` runs at
    /// the end with whether it is found now.  Whether it started.
    pub fn install_recipe(
        &mut self,
        app: &mut App,
        key: &str,
        intro: &str,
        then: Option<Then>,
    ) -> bool {
        let Some(recipe) = install::recipe(key) else {
            return false;
        };
        if installing(recipe.key) {
            self.set_status(
                app,
                format!(
                    "{} is being installed (see Output).",
                    install::short_name(recipe)
                ),
            );
            return false;
        }
        let Some(runner) = runner(self) else {
            self.set_status(
                app,
                format!(
                    "{} is missing: {}",
                    install::short_name(recipe),
                    recipe.page
                ),
            );
            return false;
        };
        let snapshot = paths_snapshot(self);
        let plan = plan_with(&snapshot, &[recipe]);
        if let Some(name) = busy_recipe(&plan) {
            self.set_status(
                app,
                format!("{name} is being installed by another job (see Output)."),
            );
            return false;
        }
        if !confirm(app, intro, &plan) {
            return false;
        }
        start(app, self.component_id(), snapshot, runner, plan, None, then);
        true
    }

    /// Installs the programs of recipes `keys` together (the "Install in my
    /// home folder" of Install missing tools) after asking; `then` runs at the end.
    pub fn install_recipes(
        &mut self,
        app: &mut App,
        keys: &[&str],
        intro: &str,
        then: Option<Then>,
    ) -> bool {
        let recipes: Vec<&'static Recipe> = keys
            .iter()
            .filter_map(|k| install::recipe(k))
            .filter(|r| !installing(r.key))
            .collect();
        if recipes.is_empty() {
            return false;
        }
        let Some(runner) = runner(self) else {
            self.set_status(
                app,
                format!(
                    "{} cannot be installed from here.",
                    install::short_name(recipes[0])
                ),
            );
            return false;
        };
        let snapshot = paths_snapshot(self);
        let plan = plan_with(&snapshot, &recipes);
        if let Some(name) = busy_recipe(&plan) {
            self.set_status(
                app,
                format!("{name} is being installed by another job (see Output)."),
            );
            return false;
        }
        if !confirm(app, intro, &plan) {
            return false;
        }
        start(app, self.component_id(), snapshot, runner, plan, None, then);
        true
    }

    /// Compile or Run found no build tool: installing it is offered (the
    /// build starts when it is installed), else the status says how to get
    /// it.
    pub fn offer_toolchain_install(
        &mut self,
        app: &mut App,
        language: &'static dyn crate::lang::Language,
        run: bool,
    ) {
        let (program, hint) = language
            .toolchain()
            .map_or((language.name(), ""), |t| (t.program(), t.install_hint()));
        let not_built = format!(
            "{program} was not found, so the {} project cannot be built.",
            language.name()
        );
        let hint_status = format!("{not_built} {hint} Or set it in Tools > Options > Languages.");
        let Some(recipe) = install::recipe_for(language.id(), Part::Toolchain) else {
            self.set_status(app, hint_status);
            return;
        };
        if installing(recipe.key) {
            self.set_status(
                app,
                format!(
                    "{} is being installed; the build starts when it is done.",
                    install::short_name(recipe)
                ),
            );
            return;
        }
        if !can_install(self) {
            self.set_status(app, hint_status);
            return;
        }
        let then: Then = Box::new(move |ide, app, ok| {
            // (The language servers started again already: a Rust
            // installed now brought rust-analyzer too.)
            if ok && ide.toolchain_of(language).is_some() {
                ide.start_build(app, run);
            }
        });
        if !self.install_language_part(
            app,
            language.id(),
            Part::Toolchain,
            &not_built,
            None,
            Some(then),
        ) && !installing(recipe.key)
        {
            self.set_status(app, hint_status);
        }
    }
}

/// Tools > Options' Install button: language `lang`'s `part`, its
/// progress on the path's status line.  `None` where nothing is installed
/// (tests).
pub fn options_hook(ide: &Ide, lang: &'static str, part: Part) -> Option<InstallHook> {
    let recipe = install::recipe_for(lang, part)?;
    let runner = runner(ide)?;
    let (me, snapshot) = (ide.component_id(), paths_snapshot(ide));
    Some(Rc::new(move |app: &mut App, ui: InstallUi| {
        if installing(recipe.key) {
            ui.report(
                app,
                &format!(
                    "{} is being installed (see Output).",
                    install::short_name(recipe)
                ),
            );
            return;
        }
        let plan = plan_with(&snapshot, &[recipe]);
        if !confirm(app, "", &plan) {
            return;
        }
        let name = install::short_name(recipe);
        ui.report(app, &format!("Installing {name}..."));
        let watch: Watch = Rc::new(move |app: &mut App, news: JobNews<'_>| match news {
            JobNews::Line(l) => ui.report(app, &format!("Installing {name}: {}", l.trim())),
            JobNews::Done(Ok(_)) => ui.done(app),
            JobNews::Done(Err(e)) => ui.failed(
                app,
                &format!(
                    "Could not install {name}: {e} (the Messages pane has the details and Retry)."
                ),
            ),
        });
        start(
            app,
            me,
            snapshot.clone(),
            runner.clone(),
            plan,
            Some(watch),
            None,
        );
    }))
}

/// The recipes Tools > Set Up Languages lists: each language's toolchain
/// and server, once each, then the optional ones (Emmet).
pub fn setup_rows() -> Vec<&'static Recipe> {
    let mut out: Vec<&'static Recipe> = Vec::new();
    for l in crate::lang::all() {
        for part in [Part::Toolchain, Part::Server] {
            if let Some(r) =
                install::recipe_for(l.id(), part).filter(|r| !out.iter().any(|o| o.key == r.key))
            {
                out.push(r);
            }
        }
    }
    out.extend(install::OPTIONAL.iter().filter_map(|k| install::recipe(k)));
    out
}

/// A row's caption: the program, its languages and what was found.
pub fn row_caption(r: &Recipe, state: &str) -> String {
    let langs: Vec<&str> = install::languages_of(r.key)
        .iter()
        .filter_map(|id| crate::lang::by_id(id))
        .map(|l| l.name())
        .collect();
    if langs.is_empty() {
        format!("{}:  {state}", r.name)
    } else {
        format!("{}  ({}):  {state}", r.name, langs.join(", "))
    }
}

#[derive(Default)]
pub struct SetupFeature {
    /// The languages offered their server this session.
    offered: Vec<&'static str>,
    /// The bars shown: language and panel.
    bars: Vec<(&'static str, ComponentId)>,
}

impl SetupFeature {
    /// A file opened: when its language server is missing (looked for on
    /// a worker), the bar offers it.
    fn maybe_offer(&mut self, ide: &mut Ide, app: &mut App, path: &Path, editor: Handle<CodeEdit>) {
        let Some(l) = crate::lang::for_path(path) else {
            return;
        };
        let lang = l.id();
        let Some(recipe) = install::recipe_for(lang, Part::Server) else {
            return;
        };
        if self.offered.contains(&lang)
            || ide.feature_setting(&format!("{NO_OFFER}{lang}")) == Some("true")
            || installing(recipe.key)
            || !can_install(ide)
        {
            return;
        }
        self.offered.push(lang);
        let paths = ide.settings.tool_paths(lang);
        let root = ide
            .project_root
            .clone()
            .or_else(|| path.parent().map(Path::to_path_buf))
            .unwrap_or_default();
        let (sender, me) = (app.sender(), ide.component_id());
        std::thread::spawn(move || {
            let Some(server) = crate::lang::by_id(lang).and_then(|l| l.server()) else {
                return;
            };
            if server.command_for(&paths, &root).is_some() {
                return;
            }
            sender.queue(move |app| {
                with_feature::<SetupFeature, _>(app, me, |f, ide, app| {
                    f.show_bar(ide, app, lang, editor)
                });
            });
        });
    }

    /// The bar over `editor` that offers language `lang`'s server.
    fn show_bar(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        lang: &'static str,
        editor: Handle<CodeEdit>,
    ) {
        let Some(sheet) = app.control(editor.id()).and_then(|c| c.ctl().parent()) else {
            return;
        };
        let (Some(l), Some(recipe)) = (
            crate::lang::by_id(lang),
            install::recipe_for(lang, Part::Server),
        ) else {
            return;
        };
        let me = ide.component_id();
        let bar = app.create_control::<Panel>(Some(me), sheet);
        {
            let b = &mut app[bar];
            b.bevel_outer = BevelKind::None;
            b.ctl.set_caption("");
            b.ctl.set_align(Align::Top);
            b.ctl.set_height(34);
            b.ctl.set_color(Color::System(SystemColor::InfoBk));
        }
        let name = install::short_name(recipe);
        let buttons = app.create_control::<Panel>(Some(me), bar.id());
        app[buttons].bevel_outer = BevelKind::None;
        app[buttons].ctl.set_caption("");
        app[buttons].ctl.set_align(Align::Right);
        app[buttons]
            .ctl
            .set_color(Color::System(SystemColor::InfoBk));
        let label = app.create_control::<Label>(Some(me), bar.id());
        app[label].set_show_accel_char(false);
        // The rest of the bar after the buttons: a narrow editor cuts the text with "..." (the
        // hint has it whole) instead of running under the buttons.
        let full = format!(
            "{} files have no language server ({name} is not installed): no completion, diagnostics or go to definition.",
            l.name()
        );
        {
            let lab = &mut app[label];
            lab.ctl.set_auto_size(false);
            lab.ctl.set_align(Align::Client);
            lab.set_layout(TextLayout::Center);
            lab.set_ellipsis_position(ccl::stdctrls::EllipsisPosition::EndEllipsis);
            lab.ctl.set_hint(full.clone());
            lab.ctl.set_show_hint(true);
            lab.set_caption(format!("  {full}"));
        }
        let font = Font {
            color: Color::System(SystemColor::InfoText),
            ..app[label].ctl.font().clone()
        };
        app[label].ctl.set_font(font);
        let mut x = 0;
        let mut add = |app: &mut App, caption: &str, width: i32| {
            let b = app.create_control::<Button>(Some(me), buttons.id());
            app[b].ctl.set_caption(caption);
            app[b].ctl.set_bounds(x, 4, width, 26);
            x += width + 6;
            b
        };
        let install_b = add(app, &format!("Install {name}..."), 150);
        let never = add(app, "Don't Ask Again", 120);
        let close = add(app, "\u{2715}", 30);
        app[close].ctl.set_hint("Close");
        app[close].ctl.set_show_hint(true);
        app[buttons].ctl.set_width(x + 4);
        let bar_id = bar.id();
        app[install_b].ctl.on_click.set(move |app, _, _| {
            app.defer_until_back(bar_id, move |app| {
                with_feature::<SetupFeature, _>(app, me, |f, ide, app| {
                    f.install_from_bar(ide, app, lang, label)
                });
            });
        });
        app[never].ctl.on_click.set(move |app, _, _| {
            app.defer_until_back(bar_id, move |app| {
                with_feature::<SetupFeature, _>(app, me, |f, ide, app| {
                    ide.set_feature_setting(app, &format!("{NO_OFFER}{lang}"), "true");
                    f.close_bar(app, lang);
                    ide.set_status(app, format!("Final Forge will not offer {name} again (Tools > Set Up Languages installs it and turns the offers back on)."));
                });
            });
        });
        app[close].ctl.on_click.set(move |app, _, _| {
            app.defer_until_back(bar_id, move |app| {
                with_feature::<SetupFeature, _>(app, me, |f, _, app| f.close_bar(app, lang));
            });
        });
        self.bars.push((lang, bar_id));
    }

    fn close_bar(&mut self, app: &mut App, lang: &str) {
        for (_, b) in self.bars.iter().filter(|(l, _)| *l == lang) {
            if app.exists(*b) {
                app.destroy(*b);
            }
        }
        self.bars.retain(|(l, _)| *l != lang);
    }

    fn install_from_bar(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        lang: &'static str,
        label: Handle<Label>,
    ) {
        let me = ide.component_id();
        let watch: Watch = Rc::new(move |app: &mut App, news: JobNews<'_>| {
            let text = match news {
                JobNews::Line(l) => format!("Installing: {}", l.trim()),
                JobNews::Done(Ok(missing)) if missing.is_empty() => {
                    // Installed: the bar goes.
                    with_feature::<SetupFeature, _>(app, me, |f, _, app| f.close_bar(app, lang));
                    return;
                }
                JobNews::Done(Ok(missing)) => format!(
                    "Installed, but {} still cannot be found (see Output).",
                    missing.join(", ")
                ),
                JobNews::Done(Err(e)) => format!(
                    "Could not install it: {e} (the Messages pane has the details; Install tries again)."
                ),
            };
            if let Some(l) = app.get_mut::<Label>(label.id()) {
                l.set_caption(text);
            }
        });
        // The bar goes when the job ends, also while the IDE was busy.
        let then: Then = Box::new(move |ide, app, ok| {
            if ok {
                with_feature_self(ide, app, lang);
            }
        });
        ide.install_language_part(app, lang, Part::Server, "", Some(watch), Some(then));
    }

    /// Tools > Set Up Languages.
    fn setup_dialog(&mut self, ide: &mut Ide, app: &mut App) {
        // Opening the dialog undoes every Don't Ask Again: the offers come back.
        if ide.clear_feature_settings(app, NO_OFFER) {
            self.offered.clear();
            ide.set_status(
                app,
                "Install offers for missing language tools are on again.",
            );
        }
        let rows = setup_rows();
        let runner = runner(ide);
        let platform = install::Platform::current();
        let f = app.create_form::<Form>();
        let me = f.id();
        {
            let form = &mut app[f];
            form.form.set_caption("Set Up Languages");
            form.form.ctl.set_size(640, 120 + rows.len() as i32 * 30);
            form.form.set_position(Position::MainFormCenter);
            form.form.set_border_style(FormBorderStyle::Dialog);
        }
        let intro = app.create_control::<Label>(Some(me), me);
        app[intro].set_word_wrap(true);
        app[intro].ctl.set_bounds(16, 12, 600, 34);
        app[intro].set_caption("Each language's build tool and language server. Tick the missing ones to install: Final Forge shows the commands before it runs them.");
        let mut checks: Vec<(&'static Recipe, Handle<CheckBox>)> = Vec::new();
        for (i, r) in rows.iter().enumerate() {
            let c = app.create_control::<CheckBox>(Some(me), me);
            app[c].set_caption(row_caption(r, "checking..."));
            app[c].ctl.set_bounds(16, 52 + i as i32 * 30, 600, 24);
            app[c].ctl.set_enabled(false);
            checks.push((r, c));
        }
        let bottom = 52 + rows.len() as i32 * 30 + 10;
        let ok = app.create_control::<Button>(Some(me), me);
        app[ok].ctl.set_caption("&Install Selected...");
        app[ok].ctl.set_bounds(380, bottom, 140, 28);
        app[ok].modal_result = ModalResult::Ok;
        app[ok].default = true;
        app[ok].ctl.set_enabled(runner.is_some());
        let cancel = app.create_control::<Button>(Some(me), me);
        app[cancel].ctl.set_caption("Close");
        app[cancel].ctl.set_bounds(528, bottom, 88, 28);
        app[cancel].modal_result = ModalResult::Cancel;
        app[cancel].cancel = true;
        // PKG-12: an installation started earlier runs on; this ends it.
        let stop_b = app.create_control::<Button>(Some(me), me);
        app[stop_b].ctl.set_caption("Cancel Installation");
        app[stop_b].ctl.set_bounds(210, bottom, 160, 28);
        app[stop_b]
            .ctl
            .set_enabled(JOBS.with(|j| j.borrow().iter().any(|j| j.result.is_none())));
        app[stop_b].ctl.on_click.set(move |app, _, _| {
            cancel_installations();
            app[stop_b].ctl.set_enabled(false);
        });
        // Each program looked for on a worker (some answer their version).
        let snapshot = paths_snapshot(ide);
        let sender = app.sender();
        let work: Vec<(&'static Recipe, Handle<CheckBox>)> = checks.clone();
        std::thread::spawn(move || {
            for (r, c) in work {
                let found = install::found(r.key, &|id| paths_in(&snapshot, id));
                sender.queue(move |app| {
                    let Some(cb) = app.get_mut::<CheckBox>(c.id()) else {
                        return;
                    };
                    let manual = r.commands(platform).is_empty();
                    let state = if found {
                        "found".to_string()
                    } else if manual {
                        format!("missing (install it from {})", r.page)
                    } else {
                        "missing".to_string()
                    };
                    cb.set_caption(row_caption(r, &state));
                    cb.ctl.set_enabled(!found && !manual);
                    cb.set_checked(!found && !manual);
                });
            }
        });
        let result = app.show_modal(me);
        let wanted: Vec<&'static Recipe> = checks
            .iter()
            .filter(|(_, c)| app[*c].checked() && app[*c].ctl.enabled())
            .map(|(r, _)| *r)
            .collect();
        app.destroy(f);
        if result != ModalResult::Ok || wanted.is_empty() {
            return;
        }
        let Some(runner) = runner else { return };
        let snapshot = paths_snapshot(ide);
        let plan = plan_with(&snapshot, &wanted);
        if confirm(app, "", &plan) {
            start(app, ide.component_id(), snapshot, runner, plan, None, None);
        }
    }
}

/// The offer bar of `lang` goes (a job installed its server).
pub fn with_feature_self(ide: &mut Ide, app: &mut App, lang: &'static str) {
    ide.with_feature::<SetupFeature, _>(app, |f, _, app| f.close_bar(app, lang));
}

impl IdeFeature for SetupFeature {
    fn id(&self) -> &'static str {
        "setup"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(SET_UP, "Set &Up Languages...")
                .menu("&Tools")
                .group(40),
            CommandSpec::new(CANCEL_INSTALL, "Cancel Installation")
                .menu("&Tools")
                .group(40),
        ]
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        if cmd == SET_UP {
            self.setup_dialog(ide, app);
        } else if cmd == CANCEL_INSTALL {
            let n = cancel_installations();
            ide.set_status(
                app,
                if n == 0 {
                    "No installation is running.".to_string()
                } else {
                    "Canceling the installation...".to_string()
                },
            );
        }
    }

    /// The news of jobs that ran while the IDE was busy (Tools > Options).
    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        if JOBS.with(|j| !j.borrow().is_empty()) {
            deliver(ide, app);
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::FileOpened { path, editor } => {
                let (path, editor) = (path.to_path_buf(), *editor);
                self.maybe_offer(ide, app, &path, editor);
            }
            // A bar goes with its tab.
            IdeEvent::FileClosed(_) => self.bars.retain(|(_, b)| app.exists(*b)),
            _ => {}
        }
    }
}
