use super::*;

impl Ide {
    /// Run > Run (F9): save the form, add any missing handler stubs, build
    /// the project with its progress in the Messages pane and, when it
    /// built, run it with its output in the Output pane.
    pub fn run_app(&mut self, app: &mut App) {
        self.start_build(app, true);
    }

    /// F9 (`run`) and Ctrl+F9 (`!run`): prepares the project and starts
    /// its language's build (`cargo build`) on worker threads.
    pub fn start_build(&mut self, app: &mut App, run: bool) {
        if !self.require_workspace_trust(app, "Building the project") {
            return;
        }
        if !self.apply_rfm_text(app) {
            return;
        }
        let file = self
            .with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten()
            .filter(|_| !self.form_closed);
        let form_project = file
            .as_deref()
            .and_then(|p| crate::lang::form_project(std::path::Path::new(p)));
        let folder_project = self
            .project_root
            .clone()
            .and_then(|r| crate::lang::of_project(&r).map(|l| (r, l)));
        // The folder that builds may be another project than the open one (TRUST-04).
        if let Some((dir, _)) = form_project.as_ref().or(folder_project.as_ref())
            && !self.require_trust_for(app, dir, "Building the project")
        {
            return;
        }
        let language = form_project
            .as_ref()
            .or(folder_project.as_ref())
            .map_or_else(crate::lang::rust, |(_, l)| *l);
        if self.toolchain_of(language).is_none() {
            self.toolchain_missing(app, language, run);
            return;
        }
        if !self.save_modified_docs(app) {
            return;
        }
        // A project without the form (a library, a console program): its
        // build tool builds it as it is.
        if form_project.is_none()
            && let Some((dir, l)) = folder_project
        {
            self.launch_build(app, dir, l, run);
            return;
        }
        if self.form_closed {
            self.set_status(app, "No project is open: File > New Items or Open Project.");
            return;
        }
        if form_project.is_none() {
            // A form never saved runs from the scratch project (no folder to
            // choose yet); a saved one gets a project in a folder you pick.
            if file.is_none() {
                if !self.make_scratch_project(app) {
                    return;
                }
            } else if !self.choose_new_project(app) {
                return;
            }
            let now = self
                .with_surface(app, |_, s| s.designer.file_name.clone())
                .flatten();
            if now
                .as_deref()
                .and_then(|p| crate::lang::form_project(std::path::Path::new(p)))
                .is_none()
            {
                self.set_status(app, "Running needs a project folder (Shift+Ctrl+F9 previews the form without code).");
                return;
            }
        }
        let Some(rfm) = self.ensure_saved(app) else {
            return;
        };
        let Some((dir, language)) = crate::lang::form_project(std::path::Path::new(&rfm)) else {
            return;
        };
        let form = self
            .design_root
            .and_then(|r| app.get_dyn(r))
            .map(|c| c.name().to_string())
            .unwrap_or_default();
        let units = crate::lang::form_units_for(std::path::Path::new(&rfm));
        let unit = units.unit_path(std::path::Path::new(&rfm));
        let handlers = self.form_handlers(app);
        // The build tool builds what is on disk; a Cargo project's
        // Cargo.toml asks for only the CCL features the form needs.
        if let Err(e) = units.ensure_project_files(&dir, std::path::Path::new(&rfm), &form) {
            self.set_status(app, format!("Could not prepare {}: {e}", dir.display()));
            return;
        }
        if language.id() == "rust" {
            match std::fs::read_to_string(&rfm) {
                Ok(text) if self.add_package_dependencies(app, &dir, &text) => {}
                Ok(_) => return,
                Err(e) => {
                    self.set_status(app, format!("Could not read {rfm}: {e}"));
                    return;
                }
            }
        }
        if !self.sync_form_struct(app, &unit) {
            return;
        }
        if let Err(e) = units.sync_handlers(&unit, &form, &handlers) {
            self.set_status(app, format!("Could not update {}: {e}", unit.display()));
            return;
        }
        self.reload_doc(app, &unit);
        self.launch_build(app, dir, language, run);
    }

    /// The build tool of `language`: the one Tools > Options > Languages
    /// names, else the one found.
    pub fn toolchain_of(&self, language: &dyn crate::lang::Language) -> Option<std::path::PathBuf> {
        language
            .toolchain()?
            .locate(&self.settings.tool_paths(language.id()).toolchain)
    }

    /// Compile or Run found no build tool: installing it is offered
    /// (features/setup.rs), else the status says how to get it.
    pub fn toolchain_missing(
        &mut self,
        app: &mut App,
        language: &'static dyn crate::lang::Language,
        run: bool,
    ) {
        self.offer_toolchain_install(app, language, run);
    }

    /// Starts the build of the project in `dir` (`cargo build` for Rust).
    pub fn launch_build(
        &mut self,
        app: &mut App,
        dir: std::path::PathBuf,
        language: &'static dyn crate::lang::Language,
        run: bool,
    ) {
        if !self.require_trust_for(app, &dir, "Building the project") {
            return;
        }
        let Some(program) = self.toolchain_of(language) else {
            self.toolchain_missing(app, language, run);
            return;
        };
        if self.building {
            self.set_status(app, "A build is already running (Ctrl+F2 stops it).");
            return;
        }
        // Like Delphi, a new run replaces the program still running.
        if let Some(job) = self.run_job.take() {
            job.kill();
        }
        let name = super::super::codegen::package_name(&dir);
        self.clear_messages(app);
        self.add_message(app, "Checking project dependencies...".to_string(), None);
        let profile = self.build_profile();
        let how = language.build_command_line(&profile);
        let scratch = if self.scratch_project.as_deref() == Some(dir.as_path()) {
            " (a temporary folder: Save puts the project where you choose)"
        } else {
            ""
        };
        self.add_message(
            app,
            format!("Building {name} ({how}) in {}{scratch}", dir.display()),
            None,
        );
        if language.id() == "rust" {
            self.toolchain_check_version(app, &program, &dir);
        }
        self.show_bottom_page(app, self.messages_page);
        self.building = true;
        self.toolchain_missing = false;
        self.run_after_build = run;
        self.build_dir = Some(dir.clone());
        self.build_tool = language.toolchain().map_or("the build", |t| t.program());
        self.set_status(app, format!("Building {name}..."));
        let sender = app.sender();
        let me = self.me();
        // The pane shows now; the build tool starts on a worker thread.
        app.sync();
        let on_event: crate::lang::BuildCallback = Box::new(move |ev| {
            sender.queue(move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.build_event(app, ev));
            });
        });
        self.build_job = language.build(&dir, &profile, &program, on_event);
        if self.build_job.is_none() {
            self.building = false;
            self.set_status(
                app,
                format!("{} projects are not built by Final Forge.", language.name()),
            );
        } else {
            self.feature_event(app, &IdeEvent::BuildStarted(&dir));
        }
        self.sync_stop_command(app);
    }

    /// One report of the running build (on the UI thread): a line in the
    /// Messages pane; at the end the summary and, after a good build that
    /// was started by Run, the program.
    pub fn build_event(&mut self, app: &mut App, ev: super::super::build::BuildEvent) {
        use super::super::build::BuildEvent;
        if !self
            .messages_pane
            .and_then(|p| app.control(p.id()))
            .is_some_and(|c| c.ctl().visible())
        {
            self.show_bottom_page(app, self.messages_page);
        }
        match ev {
            BuildEvent::Status(line) => {
                self.toolchain_missing |= super::super::toolchain::means_no_toolchain(&line);
                self.toolchain_note_line(app, &line);
                self.nim_cc_note_line(app, &line);
                self.add_message(app, line, None);
            }
            BuildEvent::Message(m) => {
                let text = super::tool_message(&m, self.build_tool);
                self.toolchain_note_line(app, &text);
                self.nim_cc_note_line(app, &text);
                self.add_message(app, text, Some(m));
            }
            BuildEvent::Finished {
                success,
                executable,
                elapsed,
            } => {
                self.building = false;
                self.build_job = None;
                let dir = self.build_dir.clone().unwrap_or_default();
                let name = super::super::codegen::package_name(&dir);
                let errors = self
                    .build_messages
                    .iter()
                    .flatten()
                    .filter(|m| m.is_error())
                    .count();
                let warnings = self
                    .build_messages
                    .iter()
                    .flatten()
                    .filter(|m| m.level.starts_with("warning"))
                    .count();
                let verdict = if success { "Success" } else { "Failed" };
                // The program's size on disk (a library build has none).
                let size = executable
                    .as_deref()
                    .filter(|_| success)
                    .and_then(|e| std::fs::metadata(e).ok())
                    .map(|m| super::super::build::size_text(m.len()));
                let size_part = size
                    .as_deref()
                    .map(|s| format!(", size: {s}"))
                    .unwrap_or_default();
                self.add_message(app, format!("{verdict}. {errors} error(s), {warnings} warning(s). Elapsed time: {}{size_part}", super::super::build::elapsed_text(elapsed)), None);
                let took = super::super::build::short_elapsed_text(elapsed);
                let size_tail = size
                    .as_deref()
                    .map(|s| format!(", {s}"))
                    .unwrap_or_default();
                if !success && std::mem::take(&mut self.toolchain_missing) {
                    self.build_finished(app, false);
                    let run = self.run_after_build;
                    self.offer_rust_install(app, run);
                    return;
                }
                if !success {
                    self.toolchain_build_failed(app);
                    let run = self.run_after_build;
                    self.nim_cc_build_failed(app, run);
                    let first = self
                        .build_messages
                        .iter()
                        .position(|m| m.as_ref().is_some_and(|m| m.is_error()));
                    if let (Some(i), Some(lb)) = (first, self.messages) {
                        app[lb].set_item_index(i as i32);
                    }
                    let tail = if errors > 0 {
                        " Double-click an error to go to it.".to_string()
                    } else {
                        // Nothing compiled (cargo stopped first: a manifest, a dependency, the toolchain): its own words.
                        self.last_error_line(app)
                            .map_or_else(String::new, |l| format!(" {l}"))
                    };
                    self.set_status_as(
                        app,
                        super::notifications::Severity::Error,
                        "Build",
                        Some(super::notifications::Action::open_pane(
                            "Open Messages",
                            "messages",
                        )),
                        if errors > 0 {
                            format!("{name} did not build: {errors} error(s).{tail}")
                        } else {
                            format!("{name} did not build.{tail}")
                        },
                    );
                    self.build_finished(app, false);
                    return;
                }
                match (self.run_after_build, executable) {
                    (true, Some(exe)) => self.start_program(app, &dir, &exe),
                    (true, None) => self.set_status(
                        app,
                        format!(
                            "Built {name}, but {} reported no program to run.",
                            self.build_tool
                        ),
                    ),
                    (false, _) => self.set_status(
                        app,
                        format!("Compiled {name} in {took}{size_tail}: {warnings} warning(s)."),
                    ),
                }
                self.build_finished(app, true);
            }
        }
    }

    /// Compile or Run found no Rust to build with: offers to install the
    /// latest stable Rust, and builds (and runs) when it is installed.
    pub fn offer_rust_install(&mut self, app: &mut App, run: bool) {
        self.offer_toolchain_install(app, crate::lang::rust(), run);
    }

    /// Runs the built program with its output in the Output pane.
    pub fn start_program(&mut self, app: &mut App, dir: &std::path::Path, exe: &std::path::Path) {
        // A feature may run the program its own way (a uv or Pixi project through its manager).
        if self.features_start_program(app, dir, exe) {
            return;
        }
        let name = exe
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if let Some(lb) = self.output {
            app[lb].items_mut().clear();
        }
        self.add_output(app, format!("Running {}", crate::lang::display_path(exe)));
        self.show_bottom_page(app, self.output_page);
        let sender = app.sender();
        let me = self.me();
        let args = split_args(&self.settings.run_parameters);
        self.run_job = Some(super::super::build::start_run(exe, dir, &args, move |ev| {
            sender.queue(move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.run_event(app, ev));
            });
        }));
        self.set_status(app, format!("Running {name}. Ctrl+F2 stops it."));
    }

    /// One report of the running program: its output, then its exit.
    pub fn run_event(&mut self, app: &mut App, ev: super::super::build::RunEvent) {
        use super::super::build::RunEvent;
        if !self
            .messages_pane
            .and_then(|p| app.control(p.id()))
            .is_some_and(|c| c.ctl().visible())
        {
            self.show_bottom_page(app, self.output_page);
        }
        match ev {
            RunEvent::Stdout(l) | RunEvent::Stderr(l) => self.add_output(app, l),
            RunEvent::Exited(code) => {
                // The exit of a program replaced by a newer run (Run again) is not the newer one's: its job
                // stays, or Stop and the shutdown would no longer reach it.  (A job marks itself finished
                // before it reports the exit.)
                if self.run_job.as_ref().is_none_or(|j| !j.is_running()) {
                    self.run_job = None;
                }
                let text = match code {
                    Some(c) => format!("Process exited with code {c}."),
                    None => "Process stopped.".to_string(),
                };
                self.add_output(app, text.clone());
                let failed = matches!(code, Some(c) if c != 0);
                let (severity, action) = if failed {
                    (
                        super::notifications::Severity::Error,
                        Some(super::notifications::Action::open_pane(
                            "Open Output",
                            "output",
                        )),
                    )
                } else {
                    (super::notifications::Severity::Info, None)
                };
                self.set_status_as(app, severity, "Run", action, text);
            }
        }
    }

    /// Run > Program Reset (Ctrl+F2): stops the program, or the build.
    pub fn program_reset(&mut self, app: &mut App) {
        if let Some(job) = self.run_job.as_ref() {
            job.kill();
            self.set_status(app, "Stopping the program...");
        } else if let Some(job) = self.build_job.as_ref() {
            job.kill();
            self.run_after_build = false;
            self.set_status(app, "Stopping the build...");
        } else {
            self.set_status(app, "Nothing is running.");
        }
    }

    pub fn clear_messages(&mut self, app: &mut App) {
        self.build_messages.clear();
        if let Some(lb) = self.messages {
            app[lb].items_mut().clear();
            app[lb].set_item_index(-1);
        }
    }

    /// Appends a row to the Messages pane and keeps the last row in view.
    pub fn add_message(
        &mut self,
        app: &mut App,
        text: String,
        m: Option<super::super::codegen::BuildMessage>,
    ) {
        self.build_messages.push(m);
        if let Some(lb) = self.messages {
            // The location a click opens is in `m`: the text only shows (the home folder as `~`).
            app[lb].items_mut().add(crate::lang::shorten_home(&text));
            Self::follow_end(app, lb);
        }
    }

    /// The last line of the Messages pane that reads as an error (`error: ...`), if any.
    fn last_error_line(&self, app: &App) -> Option<String> {
        let items = app[self.messages?].items();
        (0..items.count())
            .rev()
            .filter_map(|i| items.get(i))
            .map(str::trim)
            .find(|l| l.to_ascii_lowercase().starts_with("error"))
            .map(str::to_string)
    }

    /// Keeps the newest line at the bottom of the pane (not at its top).
    pub fn follow_end(app: &mut App, lb: Handle<ccl::stdctrls::ListBox>) {
        app.with_taken_as::<ccl::stdctrls::ListBox, _>(lb, |app, l| l.scroll_to_end(app));
    }

    /// Appends to the Output pane, a row per line.
    pub fn add_output(&mut self, app: &mut App, text: String) {
        let Some(lb) = self.output else { return };
        for line in text.lines() {
            // A long-running program does not fill the memory: past the
            // cap (plus some slack) the oldest lines go in one batch.
            const CAP: usize = 20_000;
            const SLACK: usize = 1_000;
            if app[lb].count() >= CAP + SLACK {
                let cut = app[lb].count() - CAP;
                let sel = app[lb].item_index();
                {
                    let mut items = app[lb].items_mut();
                    let keep = items.as_slice()[cut..].to_vec();
                    items.set_from_vec(keep);
                }
                app[lb].set_item_index(if sel >= cut as i32 {
                    sel - cut as i32
                } else {
                    -1
                });
            }
            // Programs color their output even when piped; the list shows the escapes as boxes.
            let clean = if line.contains('\x1b') {
                String::from_utf8_lossy(&forge_core::lang::strip_ansi(line.as_bytes())).into_owned()
            } else {
                line.to_string()
            };
            app[lb].items_mut().add(clean);
        }
        Self::follow_end(app, lb);
    }

    /// Shows the bottom pane at `page`.
    pub fn show_bottom_page(&mut self, app: &mut App, page: Option<ComponentId>) {
        // The assistant works: the bottom pane stays as the user left it.
        if self.assistant_holds_ui(app) {
            if let Some(p) = page {
                self.hold_page_news(app, p);
            }
            return;
        }
        // A bottom page the user docked elsewhere is shown where it is.
        if let Some(id) = page
            .and_then(|s| {
                self.layout
                    .panes
                    .iter()
                    .find(|p| p.sheet == s && p.place != features::PagePlace::Bottom)
            })
            .map(|p| p.id.clone())
        {
            self.show_pane(app, &id);
            return;
        }
        if let Some(p) = page {
            self.reveal_bottom_sheet(app, p);
        }
        self.set_messages_visible(app, true);
        // In whichever group of the bottom pane the page lives.
        self.select_bottom_page(app, page);
    }

    pub fn set_messages_visible(&mut self, app: &mut App, on: bool) {
        if on {
            self.set_editor_maximized(app, None, false);
            self.restore_pane_max_unless_bottom(app);
        }
        for id in [self.messages_pane.map(|p| p.id()), self.messages_splitter]
            .into_iter()
            .flatten()
        {
            if let Some(c) = app.control_mut(id) {
                c.ctl_mut().set_visible(on);
            }
        }
        self.set_toggle(app, IdeCommand::ToggleMessages, on);
    }

    /// A click on a message: its full text in the status bar.
    pub fn message_selected(&mut self, app: &mut App, index: i32) {
        let Some(Some(m)) = usize::try_from(index)
            .ok()
            .and_then(|i| self.build_messages.get(i))
            .cloned()
        else {
            return;
        };
        if m.detail.starts_with(features::setup::ACTION) {
            self.set_status(app, format!("{} (double-click to do it)", m.text));
            return;
        }
        self.set_status(app, m.to_string());
    }

    /// Double click on a message: the code at its line.
    /// Opens the `file:line[:col]` an Output (or unparsed Messages) line names.
    pub fn open_output_reference(&mut self, app: &mut App, index: i32) {
        let Some(text) = usize::try_from(index).ok().and_then(|i| {
            self.output
                .and_then(|o| app.get::<ListBox>(o))
                .and_then(|l| l.items().get(i).map(str::to_string))
        }) else {
            return;
        };
        self.open_text_reference(app, &text);
    }

    pub fn open_text_reference(&mut self, app: &mut App, text: &str) {
        let Some((path, line, col)) = msgview::find_ref(text) else {
            return;
        };
        let p = std::path::PathBuf::from(&path);
        let file = if p.is_absolute() {
            p
        } else {
            self.project_root().map_or(p.clone(), |r| r.join(&p))
        };
        if !file.exists() {
            self.set_status(app, format!("{path} not found."));
            return;
        }
        let at = ccl::extra::TextPos::new(line.max(1) - 1, col.max(1) - 1);
        self.open_file(app, &file, Some(at));
    }

    pub fn open_message(&mut self, app: &mut App, index: i32) {
        let Some(Some(m)) = usize::try_from(index)
            .ok()
            .and_then(|i| self.build_messages.get(i))
            .cloned()
        else {
            // A Messages line without a parsed location: look for a reference in its text.
            let text = usize::try_from(index).ok().and_then(|i| {
                self.messages
                    .and_then(|o| app.get::<ListBox>(o))
                    .and_then(|l| l.items().get(i).map(str::to_string))
            });
            if let Some(t) = text {
                self.open_text_reference(app, &t);
            }
            return;
        };
        if let Some(action) = m.detail.strip_prefix(features::setup::ACTION) {
            self.install_message_action(app, action);
            return;
        }
        let Some(file) = m.file.clone() else {
            self.set_status(app, m.to_string());
            return;
        };
        let at = ccl::extra::TextPos::new(m.line.max(1) - 1, m.column.max(1) - 1);
        if self.open_file(app, &file, Some(at)) {
            self.set_status(app, m.to_string());
        }
    }

    /// Lazarus' tab order dialog for the container of the selection.
    pub fn tab_order_dialog(&mut self, app: &mut App) {
        let Some(root) = self.design_root else { return };
        let sel = self
            .with_surface(app, |_, s| s.designer.selected())
            .flatten()
            .unwrap_or(root);
        let parent = if sel == root
            || app.control(sel).is_some_and(|c| c.accepts_children())
                && !app
                    .control(sel)
                    .is_some_and(|c| c.ctl().children().is_empty())
        {
            sel
        } else {
            app.control(sel)
                .and_then(|c| c.ctl().parent())
                .unwrap_or(root)
        };
        let order = self
            .with_surface(app, |app, s| s.tab_order(app, parent))
            .unwrap_or_default();
        if order.is_empty() {
            self.set_status(app, "No controls to order here.");
            return;
        }
        let names: Vec<String> = order
            .iter()
            .map(|id| {
                app.get_dyn(*id)
                    .map(|c| format!("{}: {}", c.name(), c.class_name()))
                    .unwrap_or_default()
            })
            .collect();
        let title = format!(
            "Tab Order - {}",
            app.get_dyn(parent)
                .map(|c| c.name().to_string())
                .unwrap_or_default()
        );
        if let Some(new) = tab_order_dialog(app, &title, names.clone(), order.clone()) {
            self.with_surface(app, |app, s| s.set_tab_order(app, &new));
            self.set_status(app, "Tab order updated.");
        }
        self.refresh(app);
    }
}
