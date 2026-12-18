//! Finding, starting, stopping and watching the language-server sessions and their status.

use super::*;

impl Ide {
    pub fn doc_of_editor(&self, editor: ComponentId) -> Option<usize> {
        self.docs.iter().position(|d| d.editor.id() == editor)
    }

    /// The client, when it serves `path`: a file of its language (in its
    /// project, for a server that needs one).
    pub fn client_for(&mut self, path: &Path) -> Option<&mut LspClient> {
        // Scratch files live outside every project: highlighting only, no server.
        if super::features::scratch::is_scratch(path) {
            return None;
        }
        if langs::for_path(path).map(|l| l.id()) != Some(self.lsp.lang) {
            return None;
        }
        if self
            .lsp
            .language()
            .server()
            .is_some_and(|s| s.needs_project())
        {
            let root = self.lsp.root.clone()?;
            let shadow_member = self.lsp.lang == "rust"
                && (root.join("rust-project.json").is_file() || root.join("Cargo.toml").is_file())
                && langs::find_project(path).is_some_and(|(project, language)| {
                    language.id() != "rust" && root.starts_with(project)
                });
            if !crate::debug::adapters::is_inside(path, &root)
                && !workspace::same_path(path.parent()?, &root)
                && !shadow_member
            {
                return None;
            }
        }
        self.lsp.client.as_mut().filter(|c| c.is_running())
    }

    /// The companion server's client, when it serves `path` (a file of the
    /// session's language).
    pub fn companion_for(&mut self, path: &Path) -> Option<&mut LspClient> {
        if super::features::scratch::is_scratch(path) {
            return None;
        }
        if langs::for_path(path).map(|l| l.id()) != Some(self.lsp.lang) {
            return None;
        }
        self.lsp
            .companion
            .as_mut()
            .map(|c| &mut c.client)
            .filter(|c| c.is_running())
    }

    /// Starts the companion server of the session's language (Emmet's for
    /// HTML and CSS) in `root`, when it is installed.
    pub fn start_companion(&mut self, app: &mut App, root: &Path) {
        if self
            .lsp
            .companion
            .as_ref()
            .is_some_and(|c| c.client.is_running())
        {
            return;
        }
        let lang = self.lsp.lang;
        let Some((server, program, args)) =
            crate::lang::by_id(lang).and_then(|l| l.companion_server())
        else {
            return;
        };
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let (sender, me) = (app.sender(), self.me());
        let queued: Arc<AtomicBool> = Arc::default();
        let flag = queued.clone();
        let notify = poll_waker(sender, me, self.lsp.panel, flag);
        match LspClient::start(&program, &args, root, server.settings(), notify) {
            Ok(client) => {
                self.lsp.companion = Some(Companion {
                    client,
                    name: server.name(),
                    poll_queued: queued,
                    pending: HashMap::new(),
                })
            }
            Err(e) => self.add_output(app, format!("Could not start {}: {e}", server.name())),
        }
    }

    /// The characters that ask for completions in the editor of document
    /// `i` (a web language's): its servers' trigger characters.
    pub fn set_completion_triggers(&mut self, app: &mut App, i: usize) {
        if self.lsp.lang == "zig" {
            // zls: `.` members, `@` builtins, `"` the path of an `@import("`.  (Its `:`, `]` and `/`
            // would pop completions up after a type's colon, an index and every division.)
            let editor = self.docs[i].editor;
            app[editor].set_completion_triggers(ZIG_TRIGGERS.to_vec());
            return;
        }
        if self.lsp.lang == "nim" {
            // nimlangserver: `.` members; `/` only asks on an import line (`import std/`), see `lsp_complete`.
            let editor = self.docs[i].editor;
            app[editor].set_completion_triggers(NIM_TRIGGERS.to_vec());
            return;
        }
        if !crate::lang::web_install::is_web(self.lsp.lang) {
            return;
        }
        let triggers = |c: Option<&LspClient>| -> Vec<String> {
            c.and_then(|c| c.capabilities())
                .and_then(|k| k.completion_provider.as_ref())
                .and_then(|p| p.trigger_characters.clone())
                .unwrap_or_default()
        };
        let main = triggers(self.lsp.client.as_ref());
        let extra = triggers(self.lsp.companion.as_ref().map(|c| &c.client));
        let editor = self.docs[i].editor;
        app[editor]
            .set_completion_triggers(crate::lang::web_install::completion_triggers(&main, &extra));
    }

    /// The language of `path` when it has a server and is not the session's being handled: its requests go to
    /// its own session.  (In a window with several roots a file of another root of the SAME language is not
    /// the session's either: sessions are keyed by language and root.)
    pub fn other_session(&self, path: &Path) -> Option<&'static dyn Language> {
        let l = langs::for_path(path).filter(|l| l.server().is_some())?;
        let home = self.path_home(path);
        if session_matches(&self.workspace, &self.lsp, l.id(), &home) {
            None
        } else {
            Some(l)
        }
    }

    /// The workspace root `path` is in, when the window has several (`None`: one root, or a file in none).
    pub fn path_home(&self, path: &Path) -> Option<PathBuf> {
        if !self.workspace.is_multi() {
            return None;
        }
        self.workspace
            .root_of(path)
            .map(|i| self.workspace.roots[i].path.clone())
    }

    /// The index in `lsp_parked` of the session for `path` in language `lang`.
    pub fn parked_index(&self, path: &Path, lang: &str) -> Option<usize> {
        let home = self.path_home(path);
        self.lsp_parked
            .iter()
            .position(|s| session_matches(&self.workspace, s, lang, &home))
    }

    /// Runs `f` with language `l`'s session as `lsp` (made, and its
    /// server started for `path`, on first use).  Several roots: the session of that language AND the root of `path`.
    pub fn with_session(
        &mut self,
        app: &mut App,
        l: &'static dyn Language,
        path: &Path,
        f: impl FnOnce(&mut Ide, &mut App),
    ) {
        let home = self.path_home(path);
        let i = match self
            .lsp_parked
            .iter()
            .position(|s| session_matches(&self.workspace, s, l.id(), &home))
        {
            Some(i) => i,
            None => {
                // Past every panel in use, the session in `lsp` included (it is not parked while it runs a
                // nested `with_session`, or after a project change made inside one).
                let panel = 1 + self
                    .lsp_parked
                    .iter()
                    .map(|s| s.panel)
                    .chain(std::iter::once(self.lsp.panel))
                    .max()
                    .unwrap_or(0);
                let mut s = LspState::new(l.id(), panel);
                s.home = home.clone();
                self.lsp_parked.push(s);
                self.lsp_parked.len() - 1
            }
        };
        // The session being left, to put it back.
        let prior = (self.lsp.lang, home_of(&self.workspace, &self.lsp));
        std::mem::swap(&mut self.lsp, &mut self.lsp_parked[i]);
        if self.lsp.client.is_none() && !self.lsp.tried {
            self.start_session_for(app, path);
        }
        f(self, app);
        // Back where it was (unless `f` opened another project, which made
        // the sessions anew).
        if let Some(i) = self
            .lsp_parked
            .iter()
            .position(|s| session_matches(&self.workspace, s, prior.0, &prior.1))
        {
            std::mem::swap(&mut self.lsp, &mut self.lsp_parked[i]);
        }
    }

    /// Drops the sessions of root `dir` (it left the workspace): their servers stop and their status panels empty.
    pub fn drop_root_sessions(&mut self, app: &mut App, dir: &Path) {
        let mine = |s: &LspState| {
            s.home
                .as_deref()
                .is_some_and(|h| workspace::same_path(h, dir))
                || s.root
                    .as_deref()
                    .is_some_and(|r| crate::debug::adapters::is_inside(r, dir))
        };
        let gone: Vec<usize> = self
            .lsp_parked
            .iter()
            .filter(|s| mine(s))
            .map(|s| self.lsp_panel_base + s.panel)
            .collect();
        let mut stopped = Vec::new();
        for s in self.lsp_parked.iter_mut().filter(|s| mine(s)) {
            stopped.extend(s.shutdown());
        }
        self.lsp_parked.retain(|s| !mine(s));
        self.fail_replies(app, stopped);
        for panel in gone {
            self.clear_lsp_panel(app, panel);
        }
        self.show_problems(app);
    }

    /// The folder a server that takes any folder starts in for `path`: its root of the workspace, else the open project's.
    pub fn session_folder_for(&self, path: &Path) -> Option<PathBuf> {
        self.workspace
            .root_of(path)
            .map(|i| self.workspace.roots[i].path.clone())
            .or_else(|| {
                self.project_root
                    .clone()
                    .filter(|r| crate::debug::adapters::is_inside(path, r))
            })
    }

    /// Polls the sessions of language `lang` (wherever they are parked).
    pub fn poll_session(&mut self, app: &mut App, lang: &str) {
        if self.lsp.lang == lang {
            self.lsp_poll(app);
        }
        for i in 0..self.lsp_parked.len() {
            if self.lsp_parked.get(i).is_some_and(|s| s.lang == lang) {
                std::mem::swap(&mut self.lsp, &mut self.lsp_parked[i]);
                self.lsp_poll(app);
                std::mem::swap(&mut self.lsp, &mut self.lsp_parked[i]);
            }
        }
    }

    /// Polls the one session whose status panel is `panel` (the client's wake-up names it: two roots of a language
    /// have two sessions).
    pub fn poll_session_panel(&mut self, app: &mut App, panel: usize) {
        if self.lsp.panel == panel {
            self.lsp_poll(app);
        } else if let Some(i) = self.lsp_parked.iter().position(|s| s.panel == panel) {
            std::mem::swap(&mut self.lsp, &mut self.lsp_parked[i]);
            self.lsp_poll(app);
            std::mem::swap(&mut self.lsp, &mut self.lsp_parked[i]);
        }
    }

    /// What is trusted changed without the open folder changing sides (another folder was
    /// trusted): sessions parked without a server may try again when next needed.
    pub fn lsp_trust_changed(&mut self) {
        for s in self.lsp_parked.iter_mut().filter(|s| s.client.is_none()) {
            s.tried = false;
        }
    }

    /// The trust of some roots changed (TRUST-26): the parked sessions that belong to them stop,
    /// and start again with the right mode when next needed.  The sessions of other roots
    /// are left alone.
    pub fn lsp_roots_trust_changed(&mut self, roots: &[PathBuf]) -> Vec<LspReply> {
        let mut stopped = Vec::new();
        let held: Vec<String> = roots
            .iter()
            .map(|r| r.to_string_lossy().into_owned())
            .collect();
        for s in &mut self.lsp_parked {
            let Some(home) = s.home.as_deref().or(s.root.as_deref()) else {
                continue;
            };
            if crate::workflow::trust::covers_resolved(
                &held,
                home,
                crate::workflow::trust::CASE_INSENSITIVE,
            ) {
                stopped.extend(s.shutdown());
                s.tried = false;
            }
        }
        stopped
    }

    /// LSPDBG-23: tells the requesters of requests that died with a stopped
    /// server (restart, project change, pause, Options change) so a view that
    /// waits for the answer does not wait for good.
    pub fn fail_replies(&mut self, app: &mut App, replies: Vec<LspReply>) {
        for f in replies {
            f(self, app, Err("the language server was stopped".into()));
        }
    }

    /// Tools > Options changed language `lang`'s paths: its server starts
    /// again (the project's at once, another when next needed).
    pub fn language_options_changed(&mut self, app: &mut App, lang: &str) {
        let mut stopped = Vec::new();
        for s in self.lsp_parked.iter_mut().filter(|s| s.lang == lang) {
            stopped.extend(s.shutdown());
            s.tried = false;
        }
        self.fail_replies(app, stopped);
        if self.lsp.lang == lang {
            self.project_changed(app);
        }
    }

    // ---- the server's life ---------------------------------------------------

    /// A new project folder: a new server for it (rust-analyzer for a Cargo
    /// project), and the other languages' sessions start again when needed.
    pub fn project_changed(&mut self, app: &mut App) {
        // A session started for a file opened before the project (a form given on the command
        // line) has its own panel: it goes with the session, or it would say "starting" for good.
        let stale: Vec<usize> = self
            .lsp_parked
            .iter()
            .map(|s| self.lsp_panel_base + s.panel)
            .collect();
        let mut stopped = Vec::new();
        for s in &mut self.lsp_parked {
            stopped.extend(s.shutdown());
        }
        self.lsp_parked.clear();
        for panel in stale {
            self.clear_lsp_panel(app, panel);
        }
        stopped.extend(self.lsp.shutdown());
        self.fail_replies(app, stopped);
        self.lsp.diagnostics.clear();
        self.lsp.published.clear();
        self.lsp.diag_starts.clear();
        self.lsp.view.clear();
        self.show_problems(app);
        let Some(root) = self.project_root.clone() else {
            return;
        };
        let Some(l) = langs::of_project(&root) else {
            if self.lsp.lang != "rust" {
                self.lsp = LspState::new("rust", 0);
            }
            self.set_lsp_status(app, "No Cargo.toml: no rust-analyzer");
            return;
        };
        if self.lsp.lang != l.id() {
            self.lsp = LspState::new(l.id(), 0);
        }
        self.lsp.tried = true;
        self.lsp.home = Some(root.clone());
        if l.server().is_none() {
            self.set_lsp_status(app, format!("{}: syntax only", l.name()));
            return;
        }
        if l.id() == "rust" && !self.analyzer_may_start(app, &root) {
            return;
        }
        self.start_server(app, &root);
    }

    /// Whether rust-analyzer may start now for the project at `root` (project open).  Paused or
    /// manual: no, the panel says how to start it.  Automatic: after a short delay (so a project
    /// opened and left within seconds never starts it; see [`Ide::analyzer_idle`]).  Ask: asks.
    pub fn analyzer_may_start(&mut self, app: &mut App, root: &Path) -> bool {
        self.analyzer_due = None;
        if self.analyzer_paused {
            self.set_lsp_status(app, "rust-analyzer: paused (click to resume)");
            return false;
        }
        match settings::analyzer_start_mode(&self.settings.analyzer_start) {
            "manual" => {
                self.set_lsp_status(app, "rust-analyzer: not started (click to start)");
                false
            }
            "ask" => {
                let r = app.message_dlg("Final Forge", &format!("Start rust-analyzer for {}?\n\nIt indexes the project and downloads its dependencies.", root.display()), MsgDlgType::Confirmation, MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]));
                if r == ModalResult::Yes {
                    true
                } else {
                    self.set_lsp_status(app, "rust-analyzer: not started (click to start)");
                    false
                }
            }
            _ => {
                // A program that is not there is reported at once (start_server says so); only a real start waits.
                let l = self.lsp.language();
                let paths = self.settings.tool_paths(l.id());
                if l.server()
                    .is_some_and(|server| server.command_for(&paths, root).is_none())
                {
                    return true;
                }
                self.analyzer_due = Some((root.to_path_buf(), Instant::now() + ANALYZER_DELAY));
                self.set_lsp_status(app, "rust-analyzer: starting soon...");
                false
            }
        }
    }

    /// The delayed start has come due and the same project is still open.
    pub fn analyzer_idle(&mut self, app: &mut App) {
        let Some((root, due)) = self.analyzer_due.clone() else {
            return;
        };
        if Instant::now() < due {
            return;
        }
        self.analyzer_due = None;
        if self.analyzer_paused
            || self.project_root.as_deref() != Some(root.as_path())
            || self.lsp.client.is_some()
            || self.lsp.lang != "rust"
        {
            return;
        }
        self.start_server(app, &root);
    }

    /// Pauses rust-analyzer (the process and its cargo/proc-macro children are killed, so no
    /// metadata or dependency fetch goes on) or resumes it.
    pub fn toggle_analyzer(&mut self, app: &mut App) {
        if self.lsp.lang != "rust" {
            return;
        }
        if self.analyzer_paused
            || self.lsp.client.is_none() && !self.lsp.is_running() && self.analyzer_due.is_none()
        {
            self.analyzer_paused = false;
            self.analyzer_due = None;
            self.lsp.crashes.clear();
            match self.project_root.clone() {
                Some(r) if self.lsp.language().is_project(&r) => {
                    self.start_server(app, &r);
                    self.set_status(app, "Resumed rust-analyzer.");
                }
                _ => self.set_status(app, "rust-analyzer needs a Cargo project folder."),
            }
        } else {
            self.analyzer_paused = true;
            self.analyzer_due = None;
            let stopped = self.lsp.abort();
            self.fail_replies(app, stopped);
            self.lsp.view.clear();
            self.set_lsp_status(app, "rust-analyzer: paused (click to resume)");
            self.set_status(
                app,
                "Paused rust-analyzer: it is stopped, with its cargo and proc-macro processes.",
            );
        }
    }

    /// Run > rust-analyzer Start Mode...
    pub fn analyzer_start_mode_dialog(&mut self, app: &mut App) {
        let items = vec![
            "Automatically, a few seconds after a project opens".to_string(),
            "Manually: only when started from the status bar".to_string(),
            "Ask for each project".to_string(),
        ];
        let Some(k) = super::super::code::quick_pick_dialog(
            app,
            "rust-analyzer Start Mode",
            "Select when rust-analyzer starts",
            items,
            false,
        ) else {
            return;
        };
        self.settings.analyzer_start = ["auto", "manual", "ask"][k.min(2)].to_string();
        self.save_settings(app);
        self.set_status(
            app,
            format!(
                "rust-analyzer starts {}.",
                ["automatically", "manually", "after asking"][k.min(2)]
            ),
        );
    }

    pub fn start_server(&mut self, app: &mut App, root: &Path) {
        let l = self.lsp.language();
        let Some(server) = l.server() else { return };
        let name = server.name();
        if let Some(ws) = crate::remote::workspace::for_path(root) {
            self.start_remote_server(app, root, &ws);
            return;
        }
        // Restricted Mode is judged for the folder the server starts in, not for the open
        // project (TRUST-02), and a project server does not start at all (D2: TRUST-01,
        // LSPDBG-01, LANG-02): analysis runs project code (build scripts, `cargo check`, the
        // project's own environment).  Syntax highlighting stays.
        let restricted = !self.path_trusted(root);
        if restricted && (server.needs_project() || langs::find_project(root).is_some()) {
            self.lsp.view.stopped = None;
            self.set_lsp_status(
                app,
                format!("{name}: off in Restricted Mode (trust the folder to start it)"),
            );
            return;
        }
        // A loose file's server (no project) still runs without what a folder defines.
        let before = crate::workflow::trust::restricted();
        crate::workflow::trust::set_restricted(restricted);
        self.start_server_unchecked(app, root);
        crate::workflow::trust::set_restricted(before);
    }

    fn start_server_unchecked(&mut self, app: &mut App, root: &Path) {
        let l = self.lsp.language();
        let Some(server) = l.server() else { return };
        let name = server.name();
        let paths = self.tool_paths_for(l.id(), root);
        let Some((program, args)) = server.command_for(&paths, root) else {
            let (panel, status) = server.not_found();
            self.lsp.view.restart(Instant::now());
            self.lsp.view.started = None;
            self.lsp.view.stopped = Some(crate::lsp::Stopped::NotFound);
            self.set_lsp_status(app, panel);
            self.set_status(app, status);
            // nimlangserver is built with a C compiler: when there is none, that is the problem to fix.
            if l.id() == "nim" && !crate::lang::nim_cc::available() {
                self.set_lsp_status(app, crate::lang::nim_cc::MISSING_PANEL);
            }
            if l.id() == "rust" && paths.server.trim().is_empty() {
                // Not even rustup's proxy: the component is not installed.
                self.toolchain_problem(
                    app,
                    crate::designer::toolchain::Problem::ComponentMissing {
                        component: "rust-analyzer".into(),
                        toolchain: None,
                    },
                );
            }
            return;
        };
        // rustup's proxy is there even when the component is not installed, and then fails when run.
        if l.id() == "rust"
            && paths.server.trim().is_empty()
            && let Some(problem) = crate::designer::toolchain::analyzer_problem(&program)
        {
            self.toolchain_problem(app, problem);
            return;
        }
        if let Err(why) = server.check(&program, &paths) {
            self.set_lsp_status(app, format!("{name}: wrong version"));
            self.set_status(
                app,
                format!("{why} {} files are highlighted only.", l.name()),
            );
            return;
        }
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let sender = app.sender();
        let me = self.me();
        let lang = l.id();
        let queued = self.lsp.poll_queued.clone();
        let notify = poll_waker(sender, me, self.lsp.panel, queued);
        let mut server_settings = server.settings_for(&paths, root);
        if lang == "craw"
            && let Some((analyzer, args)) = langs::rust()
                .server()
                .and_then(|rust| rust.command_for(&self.tool_paths_for("rust", root), root))
            && args.is_empty()
        {
            let analyzer = analyzer.to_string_lossy().to_string();
            server_settings.initialization_options["rust"]["analyzerPath"] =
                serde_json::json!(analyzer);
            server_settings.configuration["rust"]["analyzerPath"] = serde_json::json!(analyzer);
        }
        match LspClient::start(&program, &args, root, server_settings, notify) {
            Ok(c) => {
                self.lsp.client = Some(c);
                self.lsp.root = Some(root.to_path_buf());
                self.lsp.view.restart(Instant::now());
                self.update_lsp_status(app);
                self.start_companion(app, root);
                // Files already open are announced (the client queues them
                // until the server is ready).
                for i in 0..self.docs.len() {
                    if langs::for_path(&self.docs[i].path).is_some_and(|d| d.id() == lang) {
                        self.announce_doc(app, i);
                    }
                }
                self.sync_craw_rust_documents(app);
            }
            Err(e) => {
                self.lsp.view.stopped = Some(crate::lsp::Stopped::CouldNotStart);
                let text = self.lsp.view.text(name, Instant::now());
                self.set_lsp_status(app, text);
                self.add_output(
                    app,
                    format!("Could not start {name} ({}): {e}", program.display()),
                );
                self.set_status_as(
                    app,
                    crate::designer::ide::notifications::Severity::Error,
                    "Language server",
                    Some(crate::designer::ide::notifications::Action::open_pane(
                        "Open Output",
                        "output",
                    )),
                    format!("Could not start {name}: {e}"),
                );
            }
        }
    }

    /// The language server of a remote workspace: started on the target
    /// through the workspace's transport (`ssh host rust-analyzer`...), its
    /// messages translated between the IDE's folder and the target's.
    pub fn start_remote_server(
        &mut self,
        app: &mut App,
        root: &Path,
        ws: &Arc<crate::remote::workspace::Workspace>,
    ) {
        let l = self.lsp.language();
        let Some(server) = l.server() else { return };
        let name = server.name();
        let probe = crate::remote::workspace::probe();
        let Some(bin) = crate::remote::transport::server_binary(l.id(), probe.as_ref()) else {
            self.set_lsp_status(app, format!("{}: syntax only on {}", l.name(), ws.label()));
            return;
        };
        if let Some(probe) = &probe
            && !probe.has(bin)
        {
            self.set_lsp_status(app, format!("{bin}: not on {}", ws.label()));
            self.set_status(
                app,
                format!(
                    "{bin} is not installed on {}. {}",
                    ws.label(),
                    crate::remote::transport::install_hint(bin)
                ),
            );
            return;
        }
        let Some((program, args)) = ws.server_command(l.id(), probe.as_ref()) else {
            return;
        };
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let sender = app.sender();
        let me = self.me();
        let lang = l.id();
        let queued = self.lsp.poll_queued.clone();
        let notify = poll_waker(sender, me, self.lsp.panel, queued);
        match LspClient::start_bridged(
            &program,
            &args,
            root,
            server.settings(),
            notify,
            Some(Arc::new(ws.mapper())),
        ) {
            Ok(c) => {
                self.lsp.client = Some(c);
                self.lsp.root = Some(root.to_path_buf());
                self.lsp.view.restart(Instant::now());
                self.set_lsp_status(app, format!("{name} on {}: starting", ws.label()));
                for i in 0..self.docs.len() {
                    if langs::for_path(&self.docs[i].path).is_some_and(|d| d.id() == lang) {
                        self.announce_doc(app, i);
                    }
                }
                self.sync_craw_rust_documents(app);
            }
            Err(e) => {
                self.set_lsp_status(app, format!("{name} failed"));
                let help = match crate::remote::transport::spawn_failure(
                    &e,
                    &ws.transport.local_program(),
                ) {
                    crate::remote::transport::Failure::ToolMissing(t) => {
                        crate::remote::transport::missing_tool_help(&t)
                    }
                    _ => e.to_string(),
                };
                self.set_status_as(
                    app,
                    crate::designer::ide::notifications::Severity::Error,
                    "Language server",
                    None,
                    format!("Could not start {name} on {}: {help}", ws.label()),
                );
            }
        }
    }

    /// Run > Restart rust-analyzer (the project language's server).
    pub fn restart_server(&mut self, app: &mut App) {
        self.analyzer_paused = false;
        self.analyzer_due = None;
        let root = self.project_root.clone();
        let stopped = self.lsp.shutdown();
        self.fail_replies(app, stopped);
        let (name, l) = (self.lsp.server_name(), self.lsp.language());
        match root {
            Some(r) if l.is_project(&r) => {
                self.start_server(app, &r);
                self.set_status(app, format!("Restarted {name}."));
            }
            _ => self.set_status(
                app,
                format!(
                    "{name} needs a project folder with a {}.",
                    l.project_markers()
                        .first()
                        .copied()
                        .unwrap_or("project file")
                ),
            ),
        }
    }

    /// Holds back (`hold`) or lets through the current server's diagnostics.  A language feature holds them while
    /// it knows they are misleading (ocamllsp before a dune project's first build reports `Unbound module` for the
    /// project's own libraries), so the editor and Problems show nothing rather than errors that go away by
    /// themselves.  What arrives meanwhile is dropped: the feature restarts the server, or asks again, when the
    /// hold ends.
    pub fn hold_lsp_diagnostics(&mut self, app: &mut App, hold: bool) {
        if self.lsp.hold_diagnostics == hold {
            return;
        }
        self.lsp.hold_diagnostics = hold;
        if hold && !self.lsp.diagnostics.is_empty() {
            self.lsp.diagnostics.clear();
            self.lsp.diag_starts.clear();
            for i in 0..self.docs.len() {
                self.apply_diagnostics(app, i);
            }
            self.show_problems(app);
        }
    }

    /// The status bar panel the current language server session reports in.
    pub fn lsp_status_panel(&self) -> usize {
        self.lsp_panel_base + self.lsp.panel
    }

    /// Empties status bar panel `panel` (an absolute index) of a session that is gone.
    pub fn clear_lsp_panel(&mut self, app: &mut App, panel: usize) {
        if let Some(s) = self.status {
            let s = &mut app[s];
            if panel < s.panels().len() {
                s.set_panel_text(panel, "");
                s.set_panel_pulse(panel, false);
            }
        }
    }

    pub fn set_lsp_status(&mut self, app: &mut App, text: impl Into<String>) {
        let text: String = text.into();
        self.lsp.shown = text.clone();
        // Each session has a panel of its own, after the features'.
        let panel = self.lsp_panel_base + self.lsp.panel;
        // Several roots: the root's name after the server's (`rust-analyzer (svc): ready`).
        let shown = match (home_of(&self.workspace, &self.lsp), text.split_once(": ")) {
            (Some(h), Some((server, rest))) => format!(
                "{server} ({}): {rest}",
                h.file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default()
            ),
            _ => text.clone(),
        };
        if let Some(s) = self.status {
            let s = &mut app[s];
            while s.panels().len() <= panel {
                s.add_auto_panel(0);
            }
            s.set_panel_dot(panel, Some(lsp_dot(&text)));
            // Working (starting, indexing): the dot pulses; the panel is clickable (restart, install).
            s.set_panel_pulse(panel, lsp_working(&text));
            s.set_panel_id(
                panel,
                ["lsp", "lsp.2", "lsp.3", "lsp.4", "lsp.5", "lsp.6"]
                    .get(self.lsp.panel)
                    .copied()
                    .unwrap_or("lsp.n"),
            );
            s.set_panel_clickable(panel, true);
            s.set_panel_priority(panel, 1);
            s.set_panel_text(panel, shown);
        }
    }

    /// A server that has not answered `initialize` for a while: the panel says so (it never sits
    /// on "starting" silently) and the Output pane gets what the server wrote.  Until then the
    /// panel counts the seconds.
    pub fn lsp_watchdog(&mut self, app: &mut App) {
        if !self.lsp.is_running() {
            return;
        }
        let now = Instant::now();
        if self.lsp.lang == "rust" {
            // rust-analyzer says "ready" only after it has been quiescent for a moment (no blip between
            // its phases): the clock decides when that moment is over.  What it answered empty while it
            // loaded is asked again then.
            if self.lsp.view.ready && self.lsp.view.stopped.is_none() {
                if self.lsp.view.became_ready(now) {
                    let paths: Vec<PathBuf> = self.docs.iter().map(|d| d.path.clone()).collect();
                    for p in paths {
                        if langs::for_path(&p).is_some_and(|l| l.id() == "rust") {
                            self.schedule_refresh(&p);
                        }
                    }
                }
                let text = self.lsp.view.text(self.lsp.server_name(), now);
                if text != self.lsp.shown {
                    self.set_lsp_status(app, text);
                }
            }
            return;
        }
        if self.lsp.view.watchdog(now) {
            self.update_lsp_status(app);
            self.lsp_no_answer_report(app);
        } else if !self.lsp.view.ready {
            let text = self.lsp.view.text(self.lsp.server_name(), now);
            if text != self.lsp.shown {
                self.set_lsp_status(app, text);
            }
        }
    }

    /// The Output pane: the silent server's command, its stderr and the log file.
    pub fn lsp_no_answer_report(&mut self, app: &mut App) {
        let name = self.lsp.server_name();
        let Some(c) = self.lsp.client.as_ref() else {
            return;
        };
        let (log, tail) = (
            c.log_path().map(|p| p.display().to_string()),
            c.stderr_tail(),
        );
        self.add_output(
            app,
            format!(
                "{name} has not answered the initialize request in {} s (root {}).",
                crate::lsp::NO_ANSWER_AFTER.as_secs(),
                self.lsp
                    .root
                    .as_deref()
                    .map(|r| r.display().to_string())
                    .unwrap_or_default()
            ),
        );
        if !tail.trim().is_empty() {
            self.add_output(app, format!("{name} wrote on its error output:\n{tail}"));
        }
        match log {
            Some(p) => self.add_output(app, format!("{name} log file: {p}")),
            None => self.add_output(app, format!("{name} wrote nothing on its error output.")),
        }
        self.set_status(
            app,
            format!("{name} does not answer (see the Output pane)."),
        );
    }

    /// The status bar panel of a server other than rust-analyzer was clicked: a stopped server
    /// starts again, a silent one shows its log, a missing one says how to install it.
    pub fn lsp_panel_clicked_other(&mut self, app: &mut App) -> bool {
        if self.lsp.lang == "rust" {
            return false;
        }
        match self.lsp.view.stopped {
            Some(crate::lsp::Stopped::Crashed | crate::lsp::Stopped::CouldNotStart) => {
                self.lsp.crashes.clear();
                self.restart_server(app);
                true
            }
            Some(crate::lsp::Stopped::NoAnswer) => {
                self.lsp_no_answer_report(app);
                true
            }
            Some(crate::lsp::Stopped::NotFound) => {
                let hint = self
                    .lsp
                    .language()
                    .toolchain()
                    .map_or("", |t| t.install_hint());
                self.add_output(app, format!("{}: {hint}", self.lsp.server_name()));
                true
            }
            None => false,
        }
    }

    pub fn update_lsp_status(&mut self, app: &mut App) {
        if !self.lsp.is_running() && self.lsp.view.stopped.is_none() {
            return;
        }
        let text = self.lsp.view.text(self.lsp.server_name(), Instant::now());
        self.set_lsp_status(app, text);
    }
}
