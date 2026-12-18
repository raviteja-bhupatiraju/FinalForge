//! Lints and documentation.
//!
//! * Project > Run Clippy (Shift+Alt+C): `cargo clippy` with its warnings
//!   in Messages and Problems (Explain opens the lint's page); Project >
//!   Apply Clippy Fixes in File applies its machine-applicable
//!   suggestions in the editor (one undo step); Fix All runs `cargo
//!   clippy --fix`.  Nim projects run `nim check`, Zig ones `zig build
//!   check` (or `zig build`).
//! * Tools > Options > Rust: rust-analyzer checks on save with Clippy
//!   instead of `cargo check`, with extra lint arguments.
//! * Help > Documentation for Symbol (Shift+F1): the docs of what is at
//!   the caret (rust-analyzer's link, else docs.rs or the standard
//!   library's; Nim and Zig: where nimlangserver or zls says it is
//!   declared, the standard library's page at its anchor, the project's
//!   `nim doc` pages, else the declaration); Help > Project Documentation (`cargo doc --open`, `nim
//!   doc`, `zig std`); Help > Standard Library Documentation (`rustup doc
//!   --std`).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::*;
use crate::designer::build::BuildStep;
use crate::workflow::cargo::{self as wcargo, Caught, Wanted};
use crate::workflow::{docs, lint, tasks};
use ccl::extra::{TextPos, TextRange};
use ccl::stdctrls::CheckBox;

pub const CLIPPY: &str = "Lint.RunClippy";
pub const FIX_FILE: &str = "Lint.FixFile";
pub const FIX_ALL: &str = "Lint.FixAll";
pub const DOC_SYMBOL: &str = "Docs.Symbol";
pub const DOC_PROJECT: &str = "Docs.Project";
pub const DOC_STD: &str = "Docs.Std";

pub const SET_CLIPPY_ON_SAVE: &str = "rust.clippy_on_save";
pub const SET_CLIPPY_ARGS: &str = "rust.clippy_args";
/// "false" turns the compiler's parallel frontend off for builds (on by default, where the toolchain has it).
pub const SET_PARALLEL_FRONTEND: &str = "rust.parallel_frontend";
/// "true": also on a stable toolchain (`RUSTC_BOOTSTRAP=1`).
pub const SET_PARALLEL_STABLE: &str = "rust.parallel_frontend_stable";

/// What the running tool is.
enum Running {
    Clippy(Caught),
    FixAll,
    /// `nim doc`: the page to open when it is done.
    Doc(Option<PathBuf>),
}

/// What a Shift+F1 request asked the language server.
#[derive(Clone, Debug)]
enum DocsAsk {
    /// rust-analyzer's `experimental/externalDocs`.
    Rust,
    /// `textDocument/definition` of `word` (Nim, Zig).
    Definition {
        language: &'static str,
        word: String,
        root: Option<PathBuf>,
    },
}

#[derive(Default)]
pub struct LintFeature {
    running: Option<Running>,
    /// The machine-applicable fixes of the last Clippy run.
    pub fixes: Vec<lint::Fix>,
    /// What each fixed file held when Clippy ran (hash of its text), so
    /// fixes are never applied to text they were not made for (LSPDBG-05).
    fix_sources: std::collections::HashMap<PathBuf, u64>,
    /// Shift+F1 waiting for the language server: its request, the
    /// fallback page, when it was asked, what was asked.
    docs_request: Option<(
        crate::designer::ide::FeatureRequest,
        String,
        Instant,
        DocsAsk,
    )>,
    /// `zig version`, for the standard library docs of that release: set
    /// by a worker thread (asked when a Zig file opens).
    zig_version: std::sync::Arc<std::sync::OnceLock<String>>,
    zig_version_asked: bool,
    zig_std: Option<std::process::Child>,
    /// The pages opened (tests read them); with `no_browser` nothing opens.
    pub opened: Vec<String>,
    pub no_browser: bool,
}

impl IdeFeature for LintFeature {
    fn id(&self) -> &'static str {
        "lint"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(CLIPPY, "Run &Clippy")
                .menu("&Project")
                .group(20)
                .key("Shift+Alt+C"),
            CommandSpec::new(FIX_FILE, "Apply Clippy &Fixes in File")
                .menu("&Project")
                .group(20)
                .context("Apply Clippy &Fixes"),
            CommandSpec::new(FIX_ALL, "Fix All with cargo clippy --fix...")
                .menu("&Project")
                .group(20),
            CommandSpec::new(DOC_SYMBOL, "&Documentation for Symbol")
                .menu("&Help")
                .group(20)
                .key("Shift+F1")
                .context("Open &Documentation"),
            CommandSpec::new(DOC_PROJECT, "&Project Documentation (cargo doc)")
                .menu("&Help")
                .group(20)
                .key("Shift+Ctrl+F1"),
            CommandSpec::new(DOC_STD, "&Standard Library Documentation")
                .menu("&Help")
                .group(20),
        ]
    }

    fn options_pages(&self) -> Vec<Box<dyn OptionsPage>> {
        vec![Box::new(RustOptions::default())]
    }

    fn setup(&mut self, ide: &mut Ide, _app: &mut App) {
        Self::configure(ide);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            CLIPPY => self.run_clippy(ide, app),
            FIX_FILE => self.fix_file(ide, app),
            FIX_ALL => self.fix_all(ide, app),
            DOC_SYMBOL => self.symbol_docs(ide, app),
            DOC_PROJECT => self.project_docs(ide, app),
            DOC_STD => self.std_docs(ide, app),
            _ => {}
        }
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((id, fallback, at, ask)) = self.docs_request.clone() else {
            return;
        };
        match ide.take_lsp_answer(&id) {
            Some(answer) => {
                self.docs_request = None;
                match ask {
                    DocsAsk::Rust => {
                        let url = answer
                            .ok()
                            .and_then(|v| docs::external_docs_url(&v))
                            .unwrap_or(fallback);
                        self.open(ide, app, &url);
                    }
                    DocsAsk::Definition {
                        language,
                        word,
                        root,
                    } => {
                        let def = answer.ok().and_then(|v| docs::definition_of(&v));
                        self.definition_docs(
                            ide,
                            app,
                            language,
                            &word,
                            root.as_deref(),
                            def,
                            &fallback,
                        );
                    }
                }
            }
            None if at.elapsed() > Duration::from_secs(4) => {
                self.docs_request = None;
                self.open(ide, app, &fallback);
            }
            None => {}
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::SettingsChanged => {
                if Self::configure(ide) && ide.project_root.is_some() {
                    ide.execute(app, IdeCommand::RestartLanguageServer);
                }
            }
            IdeEvent::BuildFinished { success } => self.finished(ide, app, *success),
            IdeEvent::FileOpened { path, .. } if path.extension().is_some_and(|e| e == "zig") => {
                self.ask_zig_version(ide)
            }
            IdeEvent::Shutdown => {
                if let Some(mut c) = self.zig_std.take() {
                    let _ = c.kill();
                    // Reaped, not left a zombie while the IDE finishes closing.
                    let _ = c.wait();
                }
            }
            _ => {}
        }
    }
}

impl LintFeature {
    /// The options into rust-analyzer's settings; `true` when they changed.
    fn configure(ide: &Ide) -> bool {
        use crate::designer::frontend::{Mode, set_mode};
        set_mode(
            match (
                ide.feature_setting(SET_PARALLEL_FRONTEND) != Some("false"),
                ide.feature_setting(SET_PARALLEL_STABLE) == Some("true"),
            ) {
                (false, _) => Mode::Off,
                (true, true) => Mode::Stable,
                (true, false) => Mode::Nightly,
            },
        );
        let on = ide.feature_setting(SET_CLIPPY_ON_SAVE) == Some("true");
        lint::configure(on, ide.feature_setting(SET_CLIPPY_ARGS).unwrap_or(""))
    }

    fn project(ide: &Ide, app: &App) -> Option<(PathBuf, &'static dyn crate::lang::Language)> {
        let root = ide.project_root.clone().or_else(|| {
            ide.active_path(app)
                .and_then(|p| crate::lang::find_project(&p).map(|(d, _)| d))
        })?;
        crate::lang::of_project(&root).map(|l| (root, l))
    }

    // ---- Clippy ---------------------------------------------------------------------------

    pub fn run_clippy(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((root, language)) = Self::project(ide, app) else {
            ide.set_status(app, "Run Clippy checks a project: open one first.");
            return;
        };
        match language.id() {
            "rust" => {
                let cargo = crate::designer::toolchain::cargo_command();
                let mut args: Vec<String> = [
                    "clippy",
                    "--message-format=json",
                    "--color=never",
                    "--all-targets",
                ]
                .iter()
                .map(|s| s.to_string())
                .collect();
                let extra = lint::extra_args();
                if !extra.is_empty() {
                    args.push("--".into());
                    args.extend(extra);
                }
                let caught = Caught::default();
                let shown = crate::workflow::command_line(
                    "cargo",
                    &args
                        .iter()
                        .filter(|a| !a.starts_with("--message-format") && !a.starts_with("--color"))
                        .cloned()
                        .collect::<Vec<_>>(),
                );
                let step =
                    wcargo::json_step(&cargo, args, &root, Vec::new(), Wanted::Main, &caught, true);
                if ide.run_steps_in_messages(app, &root, "Clippy", &shown, vec![step]) {
                    self.running = Some(Running::Clippy(caught));
                }
            }
            "nim" => {
                let main = crate::lang::units_of("nim")
                    .main_file(&root)
                    .or_else(|| first_with_ext(&root.join("src"), "nim"));
                let Some(main) = main else {
                    ide.set_status(app, "No Nim main file was found to check.");
                    return;
                };
                let nim = super::runcfg::resolve_tool(ide, "nim");
                let args = vec![
                    "check".to_string(),
                    "--hints:off".into(),
                    main.to_string_lossy().into_owned(),
                ];
                let step = BuildStep::Run {
                    program: nim,
                    args: args.clone(),
                    dir: root.clone(),
                    env: Vec::new(),
                    read: tasks::line_reader(tasks::Matcher::Auto),
                    on_line: None,
                };
                ide.run_steps_in_messages(
                    app,
                    &root,
                    "nim check",
                    &crate::workflow::command_line("nim", &args),
                    vec![step],
                );
            }
            "zig" => {
                let has_check = std::fs::read_to_string(root.join("build.zig"))
                    .map(|t| tasks::zig_steps(&t).iter().any(|(n, _)| n == "check"))
                    .unwrap_or(false);
                let args: Vec<String> = if has_check {
                    vec!["build".into(), "check".into()]
                } else {
                    vec!["build".into()]
                };
                let zig = super::runcfg::resolve_tool(ide, "zig");
                let step = BuildStep::Run {
                    program: zig,
                    args: args.clone(),
                    dir: root.clone(),
                    env: Vec::new(),
                    read: tasks::line_reader(tasks::Matcher::Auto),
                    on_line: None,
                };
                ide.run_steps_in_messages(
                    app,
                    &root,
                    "zig build check",
                    &crate::workflow::command_line("zig", &args),
                    vec![step],
                );
            }
            other => {
                let tool = super::runcfg::resolve_tool(ide, other);
                match crate::lang::by_id(other).and_then(|l| l.lint_step(&tool, &root)) {
                    Some((title, line, step)) => {
                        ide.run_steps_in_messages(app, &root, &title, &line, vec![step]);
                    }
                    None => ide.set_status(
                        app,
                        format!("Final Forge has no linter for {other} projects."),
                    ),
                }
            }
        }
    }

    fn finished(&mut self, ide: &mut Ide, app: &mut App, success: bool) {
        match self.running.take() {
            Some(Running::Clippy(caught)) => {
                // --all-targets reports a binary's warning for its tests too.
                let mut fixes: Vec<lint::Fix> = Vec::new();
                for f in caught
                    .take_diagnostics()
                    .iter()
                    .flat_map(|(root, d)| lint::fixes_of(root, d))
                {
                    if !fixes
                        .iter()
                        .any(|x| x.file == f.file && x.replacements == f.replacements)
                    {
                        fixes.push(f);
                    }
                }
                self.fix_sources = fixes
                    .iter()
                    .filter_map(|f| {
                        let t = std::fs::read(&f.file).ok()?;
                        Some((f.file.clone(), text_hash(&String::from_utf8_lossy(&t))))
                    })
                    .collect();
                self.fixes = fixes;
                let warnings = ide
                    .build_messages
                    .iter()
                    .flatten()
                    .filter(|m| m.level.starts_with("warning"))
                    .count();
                let errors = ide
                    .build_messages
                    .iter()
                    .flatten()
                    .filter(|m| m.is_error())
                    .count();
                let files: std::collections::BTreeSet<&Path> =
                    self.fixes.iter().map(|f| f.file.as_path()).collect();
                let fix = if self.fixes.is_empty() {
                    String::new()
                } else {
                    format!(
                        " {} can be fixed automatically in {} file(s): Project > Apply Clippy Fixes in File, or Fix All.",
                        self.fixes.len(),
                        files.len()
                    )
                };
                let tail = if errors + warnings == 0 {
                    " Clean!".to_string()
                } else {
                    " Problems lists them (Explain opens a lint's page).".to_string()
                };
                ide.set_status(
                    app,
                    format!("Clippy: {errors} error(s), {warnings} warning(s).{tail}{fix}"),
                );
                if errors + warnings > 0 {
                    ide.execute(app, IdeCommand::Ext(ExtCommand(super::problems::SHOW)));
                }
            }
            Some(Running::FixAll) => {
                self.fixes.clear();
                let paths: Vec<PathBuf> = ide.docs.iter().map(|d| d.path.clone()).collect();
                for p in paths {
                    ide.reload_doc(app, &p);
                }
                ide.set_status(app, if success { "cargo clippy --fix applied Clippy's fixes; Run Clippy again for what is left." } else { "cargo clippy --fix did not finish: see Messages." });
            }
            Some(Running::Doc(page)) => {
                if success && let Some(p) = page.filter(|p| p.is_file()) {
                    let url = p.to_string_lossy().into_owned();
                    self.open(ide, app, &url);
                }
            }
            None => {}
        }
    }

    /// The fixes of `path`.
    pub fn fixes_for(&self, path: &Path) -> Vec<lint::Fix> {
        self.fixes
            .iter()
            .filter(|f| crate::designer::workspace::same_path(&f.file, path))
            .cloned()
            .collect()
    }

    /// Whether `path`'s fixes were made for `text`; when not, they are
    /// dropped.
    fn fixes_fit(&mut self, path: &Path, text: &str) -> bool {
        let fits = self
            .fix_sources
            .iter()
            .find(|(p, _)| crate::designer::workspace::same_path(p, path))
            .is_some_and(|(_, h)| *h == text_hash(text));
        if !fits {
            self.fixes
                .retain(|f| !crate::designer::workspace::same_path(&f.file, path));
        }
        fits
    }

    /// Applies the active file's fixes in its editor (one undo step).
    pub fn fix_file(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(path) = ide.active_path(app) else {
            ide.set_status(
                app,
                "Apply Clippy Fixes works on the file in the active code tab.",
            );
            return;
        };
        let fixes = self.fixes_for(&path);
        if fixes.is_empty() {
            let why = if self.fixes.is_empty() {
                "Run Clippy first (Shift+Alt+C): its machine-applicable suggestions are what this applies."
            } else {
                "Clippy has no automatic fixes for this file."
            };
            ide.set_status(app, why);
            return;
        }
        // Open the file when it is closed: the fixes are then one undo step.
        if ide.editor_of(&path).is_none() {
            ide.open_file_now(app, &path, None);
        }
        let current = match ide.editor_of(&path) {
            Some(e) => Some(app[e].text()),
            None => std::fs::read(&path)
                .ok()
                .map(|t| String::from_utf8_lossy(&t).into_owned()),
        };
        if !current.is_some_and(|t| self.fixes_fit(&path, &t)) {
            ide.set_status(
                app,
                "The file changed since Clippy ran: run Clippy again (Shift+Alt+C).",
            );
            return;
        }
        let ok = lint::compatible(&fixes);
        let n = ok.len();
        let edits: Vec<(TextRange, String)> = ok
            .iter()
            .flat_map(|f| f.replacements.iter())
            .map(|r| {
                (
                    TextRange::new(
                        TextPos::new(
                            r.line_start.saturating_sub(1),
                            r.col_start.saturating_sub(1),
                        ),
                        TextPos::new(r.line_end.saturating_sub(1), r.col_end.saturating_sub(1)),
                    ),
                    r.text.clone(),
                )
            })
            .collect();
        let applied = match ide.editor_of(&path) {
            Some(e) => app
                .with_taken_as::<CodeEdit, _>(e, |app, ed| ed.apply_edits(app, &edits))
                .unwrap_or(false),
            None => false,
        };
        // The places moved: the rest are stale until Clippy runs again.
        self.fixes
            .retain(|f| !crate::designer::workspace::same_path(&f.file, &path));
        if applied {
            ide.set_status(app, format!("Applied {n} Clippy fix(es) to {} (Ctrl+Z undoes them). Run Clippy again to see what is left.", path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
        } else {
            ide.set_status(
                app,
                "The fixes no longer fit the file (it changed): run Clippy again.",
            );
        }
    }

    fn fix_all(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((root, language)) = Self::project(ide, app).filter(|(_, l)| l.id() == "rust")
        else {
            ide.set_status(app, "cargo clippy --fix works on Rust projects.");
            return;
        };
        let r = app.message_dlg(
            "Fix All with Clippy",
            "cargo clippy --fix applies every machine-applicable Clippy suggestion to the project's files on disk (open files are saved first and reloaded after).\n\nGo ahead?",
            MsgDlgType::Confirmation,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
        );
        if r != ModalResult::Yes {
            return;
        }
        let _ = language;
        let cargo = crate::designer::toolchain::cargo_command();
        let args: Vec<String> = [
            "clippy",
            "--fix",
            "--allow-dirty",
            "--allow-staged",
            "--all-targets",
            "--message-format=json",
            "--color=never",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let step = wcargo::json_step(
            &cargo,
            args,
            &root,
            Vec::new(),
            Wanted::Main,
            &Caught::default(),
            false,
        );
        if ide.run_steps_in_messages(
            app,
            &root,
            "Clippy's fixes",
            "cargo clippy --fix --allow-dirty --allow-staged --all-targets",
            vec![step],
        ) {
            self.running = Some(Running::FixAll);
        }
    }

    // ---- documentation ------------------------------------------------------------------------

    fn open(&mut self, ide: &mut Ide, app: &mut App, url: &str) {
        self.opened.push(url.to_string());
        if self.no_browser {
            return;
        }
        // A page at an anchor goes to the browser as a URL.
        let ok = if url.starts_with("http") || (url.starts_with("file:") && url.contains('#')) {
            ccl::utils::open_url(url)
        } else {
            ccl::utils::open_document(url.trim_start_matches("file:///"))
        };
        if ok {
            ide.set_status(app, format!("Opened {url}"));
        } else {
            ide.set_status(app, format!("Could not open {url}"));
        }
    }

    /// Shift+F1: the documentation of the symbol at the caret.
    pub fn symbol_docs(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(path) = ide.active_path(app) else {
            ide.set_status(
                app,
                "Documentation for Symbol opens the docs of the symbol at the caret of a code tab.",
            );
            return;
        };
        let Some(e) = ide.editor_of(&path) else {
            return;
        };
        let caret = app[e].caret();
        let line = app[e].line_text(caret.line);
        let Some(word) = docs::path_at(&line, caret.col) else {
            ide.set_status(app, "Put the caret on a name to open its documentation.");
            return;
        };
        let language = crate::lang::for_path(&path).map_or("", |l| l.id());
        if let Some(url) =
            crate::lang::for_path(&path).and_then(|l| l.doc_url(&app[e].text(), &line, caret.col))
        {
            self.open(ide, app, &url);
            return;
        }
        match language {
            "nim" | "zig" => {
                let word = word.rsplit("::").next().unwrap_or(&word).to_string();
                let fallback = if language == "nim" {
                    docs::nim_url(&word)
                } else {
                    let version = self.zig_docs_version(ide);
                    // `std.mem.eql`, or a name the file binds to the standard
                    // library (`const mem = std.mem;`): known without asking.
                    let text = app[e].text();
                    if let Some(q) = docs::dotted_at(&line, caret.col)
                        .and_then(|d| docs::zig_std_path(&text, &d))
                    {
                        self.open(ide, app, &docs::zig_symbol_url(&version, &q));
                        return;
                    }
                    docs::zig_search_url(&version, &word)
                };
                // The language server knows where it is declared; its
                // answer comes in `idle`.
                let asked = ide.lsp_position(&path, caret).and_then(|pos| {
                    ide.lsp_request(
                        app,
                        &path,
                        "textDocument/definition",
                        serde_json::json!({ "textDocument": "$doc", "position": pos }),
                    )
                });
                match asked {
                    Some(id) => {
                        let root = crate::lang::find_project(&path)
                            .map(|(d, _)| d)
                            .or_else(|| ide.project_root.clone());
                        self.docs_request = Some((
                            id,
                            fallback,
                            Instant::now(),
                            DocsAsk::Definition {
                                language,
                                word: word.clone(),
                                root,
                            },
                        ));
                        ide.set_status(app, format!("Looking up the documentation of {word}..."));
                    }
                    None => self.open(ide, app, &fallback),
                }
            }
            _ => {
                let text = app[e].text();
                let fallback = docs::resolve_path(&text, &word)
                    .and_then(|p| docs::web_url(&p))
                    .unwrap_or_else(|| {
                        docs::std_search_url(word.rsplit("::").next().unwrap_or(&word))
                    });
                // rust-analyzer knows exactly; its answer comes in `idle`.
                let asked = ide.lsp_position(&path, caret).and_then(|pos| {
                    ide.lsp_request(
                        app,
                        &path,
                        "experimental/externalDocs",
                        serde_json::json!({ "textDocument": "$doc", "position": pos }),
                    )
                });
                match asked {
                    Some(id) => {
                        self.docs_request = Some((id, fallback, Instant::now(), DocsAsk::Rust));
                        ide.set_status(app, format!("Looking up the documentation of {word}..."));
                    }
                    None => self.open(ide, app, &fallback),
                }
            }
        }
    }

    /// Shift+F1 in Nim or Zig, once the language server said where `word`
    /// is declared: the standard library's page of it (at its anchor),
    /// the project's generated docs, else the declaration itself.
    #[allow(clippy::too_many_arguments)]
    fn definition_docs(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        language: &'static str,
        word: &str,
        root: Option<&Path>,
        def: Option<(PathBuf, usize)>,
        fallback: &str,
    ) {
        let Some((file, line)) = def else {
            self.open(ide, app, fallback);
            return;
        };
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let std_url = match language {
            "nim" => docs::nim_std_symbol_url(&file, &text, line),
            _ => {
                let version = self.zig_docs_version(ide);
                docs::zig_qualified(&file, word).map(|q| docs::zig_symbol_url(&version, &q))
            }
        };
        if let Some(url) = std_url {
            self.open(ide, app, &url);
            return;
        }
        // The project's own (or a package's): `nim doc`'s page when it was built.
        if language == "nim"
            && let Some(page) = root.and_then(|r| docs::nim_project_doc(&r.join("htmldocs"), &file))
        {
            let anchor = docs::nim_anchor(&text, line)
                .map(|a| format!("#{}", docs::fragment(&a)))
                .unwrap_or_default();
            let url = format!(
                "file:///{}{anchor}",
                page.to_string_lossy()
                    .replace('\\', "/")
                    .trim_start_matches('/')
            );
            self.open(ide, app, &url);
            return;
        }
        self.opened.push(format!("{}:{}", file.display(), line + 1));
        if self.no_browser || ide.open_file(app, &file, Some(TextPos::new(line, 0))) {
            let hint = if language == "nim" {
                " (Help > Project Documentation builds its pages with nim doc)"
            } else {
                ""
            };
            ide.set_status(
                app,
                format!("{word} is declared here: it has no published documentation page{hint}."),
            );
        } else {
            self.open(ide, app, fallback);
        }
    }

    /// The docs version of the Zig in use (`zig version`; `master` for a
    /// development build, when Zig is not found, or while it is still
    /// being asked).
    fn zig_docs_version(&mut self, ide: &Ide) -> String {
        self.ask_zig_version(ide);
        self.zig_version
            .get()
            .cloned()
            .unwrap_or_else(|| "master".into())
    }

    /// Runs `zig version` once per session on a worker thread.
    fn ask_zig_version(&mut self, ide: &Ide) {
        if std::mem::replace(&mut self.zig_version_asked, true) {
            return;
        }
        let (zig, slot) = (
            super::runcfg::resolve_tool(ide, "zig"),
            self.zig_version.clone(),
        );
        let _ = std::thread::Builder::new()
            .name("zig-version".into())
            .spawn(move || {
                let mut cmd = std::process::Command::new(zig);
                cmd.arg("version").stdin(std::process::Stdio::null());
                crate::workflow::hide_console(&mut cmd);
                let v = cmd
                    .output()
                    .ok()
                    .filter(|o| o.status.success())
                    .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                    .unwrap_or_default();
                let _ = slot.set(docs::zig_docs_version(&v));
            });
    }

    /// The project's own documentation.
    pub fn project_docs(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((root, language)) = Self::project(ide, app) else {
            ide.set_status(
                app,
                "Project Documentation builds the docs of the open project: open one first.",
            );
            return;
        };
        match language.id() {
            "rust" => {
                let cargo = crate::designer::toolchain::cargo_command();
                let mut args = vec!["doc".to_string(), "--no-deps".into()];
                if !self.no_browser {
                    args.push("--open".into());
                }
                let step = BuildStep::Run {
                    program: cargo,
                    args: args.clone(),
                    dir: root.clone(),
                    env: Vec::new(),
                    read: tasks::line_reader(tasks::Matcher::Auto),
                    on_line: None,
                };
                ide.run_steps_in_messages(
                    app,
                    &root,
                    "cargo doc",
                    &crate::workflow::command_line("cargo", &args),
                    vec![step],
                );
            }
            "nim" => {
                let Some(main) = crate::lang::units_of("nim")
                    .main_file(&root)
                    .or_else(|| first_with_ext(&root.join("src"), "nim"))
                else {
                    ide.set_status(app, "No Nim main file was found to document.");
                    return;
                };
                let out = root.join("htmldocs");
                let args = vec![
                    "doc".to_string(),
                    "--project".into(),
                    "--index:on".into(),
                    format!("--outdir:{}", out.display()),
                    main.to_string_lossy().into_owned(),
                ];
                let page = out.join(format!(
                    "{}.html",
                    main.file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default()
                ));
                let nim = super::runcfg::resolve_tool(ide, "nim");
                let step = BuildStep::Run {
                    program: nim,
                    args: args.clone(),
                    dir: root.clone(),
                    env: Vec::new(),
                    read: tasks::line_reader(tasks::Matcher::Auto),
                    on_line: None,
                };
                if ide.run_steps_in_messages(
                    app,
                    &root,
                    "nim doc",
                    &crate::workflow::command_line("nim", &args),
                    vec![step],
                ) {
                    self.running = Some(Running::Doc(Some(page)));
                }
            }
            "zig" => self.zig_std(ide, app),
            other => ide.set_status(
                app,
                format!("Final Forge does not build {other} documentation."),
            ),
        }
    }

    /// `zig std`: Zig's standard library docs served locally (it opens
    /// the browser itself).
    fn zig_std(&mut self, ide: &mut Ide, app: &mut App) {
        if self.no_browser {
            self.opened.push("zig std".into());
            return;
        }
        if let Some(c) = self.zig_std.as_mut()
            && c.try_wait().ok().flatten().is_none()
        {
            ide.set_status(app, "zig std is running: its page is open in the browser.");
            return;
        }
        let zig = super::runcfg::resolve_tool(ide, "zig");
        let mut cmd = std::process::Command::new(zig);
        cmd.arg("std")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        crate::workflow::hide_console(&mut cmd);
        match cmd.spawn() {
            Ok(c) => {
                self.zig_std = Some(c);
                ide.set_status(app, "zig std serves the standard library's documentation and opens it in the browser.");
            }
            Err(_) => self.open(ide, app, docs::zig_std_url()),
        }
    }

    /// The standard library of the project's (or the active file's)
    /// language: `rustup doc --std` (offline), Nim's and Zig's.
    pub fn std_docs(&mut self, ide: &mut Ide, app: &mut App) {
        let language = Self::project(ide, app)
            .map(|(_, l)| l.id())
            .or_else(|| {
                ide.active_path(app)
                    .and_then(|p| crate::lang::for_path(&p))
                    .map(|l| l.id())
            })
            .unwrap_or("rust");
        match language {
            "nim" => self.open(ide, app, "https://nim-lang.org/docs/lib.html"),
            "zig" => self.zig_std(ide, app),
            "go" => self.open(ide, app, "https://pkg.go.dev/std"),
            _ => {
                if self.no_browser {
                    self.opened.push("rustup doc --std".into());
                    return;
                }
                let rustup = crate::designer::toolchain::cargo_bin_dir()
                    .map(|d| d.join(format!("rustup{}", std::env::consts::EXE_SUFFIX)))
                    .filter(|p| p.is_file())
                    .unwrap_or_else(|| PathBuf::from("rustup"));
                let mut cmd = std::process::Command::new(rustup);
                cmd.args(["doc", "--std"]);
                crate::workflow::hide_console(&mut cmd);
                match cmd.spawn() {
                    Ok(mut c) => {
                        // Reaped when it exits, not left a zombie until the IDE does.
                        let _ = std::thread::Builder::new()
                            .name("rustup-doc".into())
                            .spawn(move || c.wait());
                        ide.set_status(app, "rustup doc --std opens the standard library's documentation (installed with Rust, works offline).");
                    }
                    Err(_) => self.open(ide, app, "https://doc.rust-lang.org/std/"),
                }
            }
        }
    }
}

pub fn first_with_ext(dir: &Path, ext: &str) -> Option<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == ext))
        .collect();
    v.sort();
    v.into_iter().next()
}

/// Tools > Options > Rust.
#[derive(Default)]
struct RustOptions {
    clippy: Option<Handle<CheckBox>>,
    args: Option<Handle<Edit>>,
    parallel: Option<Handle<CheckBox>>,
    stable: Option<Handle<CheckBox>>,
}

impl OptionsPage for RustOptions {
    fn caption(&self) -> &str {
        "Rust"
    }

    fn build(&mut self, app: &mut App, page: &mut OptionsPageBuilder, values: &FeatureSettings) {
        page.group(app, "Build speed");
        self.parallel = Some(page.check(
            app,
            "Use the compiler's parallel frontend when the toolchain has it",
            values.get(SET_PARALLEL_FRONTEND) != Some("false"),
        ));
        page.note(app, "Adds -Zthreads (one thread per core, at most 16) to builds on a nightly toolchain, on machines with 4 or more cores: about 40% less time for a fresh build of a large program. Nothing is added when RUSTFLAGS or a cargo config already sets rustflags.");
        self.stable = Some(page.check(app, "Also on a stable toolchain (sets RUSTC_BOOTSTRAP=1; the Rust project does not support that)", values.get(SET_PARALLEL_STABLE) == Some("true")));
        page.note(app, "Builds from the IDE then differ in flags from builds in a terminal, so each side rebuilds what the other built.");
        page.group(app, "Clippy");
        self.clippy = Some(page.check(
            app,
            "Check with Clippy on save",
            values.get_bool(SET_CLIPPY_ON_SAVE, false),
        ));
        page.note(
            app,
            "rust-analyzer's check command becomes clippy instead of check.",
        );
        let e = page.edit(
            app,
            "Lint arguments:",
            values.get(SET_CLIPPY_ARGS).unwrap_or(""),
            Width::Fill,
        );
        app[e].set_text_hint("-W clippy::pedantic -A clippy::module_name_repetitions");
        page.note(
            app,
            "They go to Run Clippy and, with Clippy on save, to rust-analyzer.",
        );
        self.args = Some(e);
        page.text(
            app,
            "Project > Run Clippy (Shift+Alt+C) lists Clippy's warnings in Problems; Apply Clippy Fixes in File applies the automatic ones. Project-wide lint levels belong in Cargo.toml's [lints] table.",
        );
    }

    fn apply(&mut self, app: &App, values: &mut FeatureSettings) {
        if let Some(k) = self.parallel {
            values.set(
                SET_PARALLEL_FRONTEND,
                if app[k].checked() { "" } else { "false" },
            );
        }
        if let Some(k) = self.stable {
            values.set(
                SET_PARALLEL_STABLE,
                if app[k].checked() { "true" } else { "" },
            );
        }
        if let Some(k) = self.clippy {
            values.set(
                SET_CLIPPY_ON_SAVE,
                if app[k].checked() { "true" } else { "" },
            );
        }
        if let Some(e) = self.args {
            values.set(SET_CLIPPY_ARGS, app[e].text().trim().to_string());
        }
    }
}

/// A hash of `text` with line endings and a byte order mark left out.
fn text_hash(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.trim_start_matches('\u{FEFF}')
        .replace("\r\n", "\n")
        .hash(&mut h);
    h.finish()
}

#[cfg(test)]
mod stale_fix_tests {
    use super::*;

    fn fix(file: &Path) -> lint::Fix {
        lint::Fix {
            file: file.to_path_buf(),
            code: String::new(),
            message: String::new(),
            replacements: Vec::new(),
        }
    }

    #[test]
    fn stale_fixes_are_refused() {
        // LSPDBG-05
        let mut f = LintFeature::default();
        let path = PathBuf::from("/nowhere/lib.rs");
        f.fixes = vec![fix(&path)];
        f.fix_sources
            .insert(path.clone(), text_hash("fn a() {}\r\n"));
        assert!(f.fixes_fit(&path, "fn a() {}\n"));
        assert_eq!(f.fixes_for(&path).len(), 1);
        assert!(!f.fixes_fit(&path, "\nfn a() {}\n"));
        assert!(f.fixes_for(&path).is_empty());
    }
}
