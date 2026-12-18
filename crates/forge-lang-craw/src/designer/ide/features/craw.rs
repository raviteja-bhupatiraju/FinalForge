//! Craw in the IDE (the language itself: `crate::lang::craw`):
//!
//! * F9 / Ctrl+F9 on a `.craw` file outside a Craw project (a loose file)
//!   compile and run just that file (`craw build`); in a project
//!   (`craw.toml`) they build its entry, like any language's project;
//! * Run > Run Without Compiling: the file in the interpreter (`craw repl`),
//!   output in the Output pane, Ctrl+F2 stops it;
//! * a runtime error of the program (F9 compiled run, or the interpreter) is
//!   read from its stderr ([`craw_lang::RuntimeErrorReader`]): an error row
//!   in Messages at the failing statement (`file(line,col)`) with a note row
//!   per stack frame (a double click goes to it), the file opened at the
//!   error with an error lens, a gutter mark, a tinted line and an overview
//!   tick (layer [`RUN_ERROR_LAYER`], cleared by the next run) and a
//!   squiggle (until the language server next publishes the file's
//!   diagnostics); a debugger run stops on the error with its stack;
//! * Craw: REPL opens `craw repl` in a terminal tab;
//! * Craw: Debug File debugs the active file with `craw dap`
//!   (Debug > Start Debugging does it for a project);
//! * Craw: Organize Imports (`craw/organizeImports`);
//! * `.crawform` files: Craw: Show Form Components lists the form's
//!   objects in Messages (a click goes to the line; `craw/formParse`),
//!   Craw: Add Handler Stub appends the Craw function an `on Event =
//!   handler` line names to the paired `.craw` (`craw/formHandlerStub`).
//!   Forms are validated by `craw lsp` as you type (Problems, squiggles).
//!   A `.crawform` also opens in the visual designer, on the Rust designer's
//!   own surface with stand-in controls for the Craw classes
//!   (`designer::ide::craw_forms`); "View as Text" goes back to the source.
//! * When the Craw tools are missing, the first `.craw` file opened says
//!   how to get them (once per session).

use crate::designer::ide::craw_forms::CrawIde;
use std::sync::{Arc, Mutex};

use ccl::extra::{DiagnosticSeverity, EditorDiagnostic, TextPos, TextRange};
use serde_json::json;

use super::*;
use crate::lang::craw as craw_lang;
use crate::lang::craw_modes::{self as modes, RunMode};
use crate::lang::{LanguageServer, Toolchain};

pub const RUN_INTERPRETED: &str = "Craw.RunInterpreted";
pub const REPL: &str = "Craw.Repl";
pub const DEBUG_FILE: &str = "Craw.DebugFile";
pub const ORGANIZE_IMPORTS: &str = "Craw.OrganizeImports";
pub const FORM_COMPONENTS: &str = "Craw.FormComponents";
pub const HANDLER_STUB: &str = "Craw.HandlerStub";
pub const RUN_MODE: &str = "Craw.CycleRunMode";

/// The editor decorations of the last run's runtime error.
pub const RUN_ERROR_LAYER: &str = "craw-run-error";
/// The source of the squiggle it adds to the editor's diagnostics.
const RUN_ERROR_SOURCE: &str = "craw run";

/// The Tools submenu of the Craw commands (the Tools menu has no free access keys left for four more items).
const TOOLS_MENU: &str = "&Tools/&Craw";

const COMMANDS: &[CommandSpec] = &[
    CommandSpec::new(RUN_INTERPRETED, "Run Without &Compiling (Craw interpreter)")
        .menu("&Run")
        .group(5),
    CommandSpec::new(REPL, "Craw: Open &REPL (craw repl)")
        .menu(TOOLS_MENU)
        .group(20),
    CommandSpec::new(DEBUG_FILE, "Craw: &Debug Current File (craw dap)")
        .menu("&Debug")
        .group(30),
    CommandSpec::new(ORGANIZE_IMPORTS, "Craw: Organize &Imports")
        .menu("&Refactor")
        .group(20),
    CommandSpec::new(FORM_COMPONENTS, "Craw: Show Form &Components")
        .menu(TOOLS_MENU)
        .group(21),
    CommandSpec::new(
        HANDLER_STUB,
        "Craw: Add Event &Handler Stub to the Paired File",
    )
    .menu(TOOLS_MENU)
    .group(21),
    CommandSpec::new(
        RUN_MODE,
        "Craw: Cycle the Run &Mode (Interpreted, Compiled)",
    )
    .menu(TOOLS_MENU)
    .group(20),
];

// ---- settings -------------------------------------------------------------------------------

const SET_RUN_MODE: &str = "craw.run_mode";

/// The run mode in the IDE's feature settings.
pub fn mode_of(values: &FeatureSettings) -> RunMode {
    RunMode::parse(values.get(SET_RUN_MODE).unwrap_or(""))
}

#[derive(Default)]
pub struct CrawOptions {
    run_mode: Option<Handle<ComboBox>>,
}

impl OptionsPage for CrawOptions {
    fn caption(&self) -> &str {
        "Craw"
    }

    fn build(&mut self, app: &mut App, page: &mut OptionsPageBuilder, values: &FeatureSettings) {
        page.text(
            app,
            "The paths of the Craw tools are on the Languages page.",
        );
        page.group(app, "Run");
        let cur = mode_of(values);
        self.run_mode = Some(page.combo(
            app,
            "Run &mode (F9 with the Debug configuration):",
            RunMode::ALL.iter().map(|m| m.label().to_string()).collect(),
            RunMode::ALL.iter().position(|m| *m == cur).unwrap_or(0) as i32,
            Width::Fixed(520),
        ));
        page.note(app, "Interpreted (the default) compiles nothing in a Debug build: the program runs in the Craw interpreter (craw repl), as Run Without Compiling does, and starts at once. Compiled uses craw build --debug.");
        page.note(app, modes::MODES_NOTE);
    }

    fn apply(&mut self, app: &App, values: &mut FeatureSettings) {
        if let Some(c) = self.run_mode {
            values.set(
                SET_RUN_MODE,
                RunMode::ALL
                    .get(app[c].item_index().max(0) as usize)
                    .map_or("", |m| m.key()),
            );
        }
        modes::set_run_mode(mode_of(values));
    }
}

#[derive(Default)]
pub struct CrawFeature {
    /// The missing-tools note was shown.
    told: bool,
}

/// `(0-based line, path of component names, class)` of every `object`
/// line of a form's text: the nesting follows the indentation.
pub fn form_objects(text: &str) -> Vec<(usize, Vec<String>, String)> {
    let mut out = Vec::new();
    // (indent, name) of the objects still open.
    let mut stack: Vec<(usize, String)> = Vec::new();
    for (n, raw) in text.lines().enumerate() {
        let body = raw.trim_start_matches(' ');
        let indent = raw.len() - body.len();
        let Some(rest) = body.strip_prefix("object ") else {
            continue;
        };
        let Some((name, class)) = rest.split_once(':') else {
            continue;
        };
        let (name, class) = (
            name.trim().to_string(),
            class.split('#').next().unwrap_or("").trim().to_string(),
        );
        while stack.last().is_some_and(|(i, _)| *i >= indent) {
            stack.pop();
        }
        stack.push((indent, name));
        out.push((n, stack.iter().map(|(_, n)| n.clone()).collect(), class));
    }
    out
}

/// The component path and the event of the form line `line` when it reads
/// `on Event = handler` (or `on Event`): the object it belongs to is the
/// nearest `object` line above with less indentation.
pub fn event_at(text: &str, line: usize) -> Option<(Vec<String>, String)> {
    let lines: Vec<&str> = text.lines().collect();
    let raw = *lines.get(line)?;
    let body = raw.trim_start_matches(' ');
    let indent = raw.len() - body.len();
    let event = body
        .strip_prefix("on ")?
        .split(['=', '#'])
        .next()?
        .trim()
        .to_string();
    if event.is_empty() || event.contains(' ') {
        return None;
    }
    let owner = form_objects(text)
        .into_iter()
        .filter(|(l, ..)| *l < line)
        .rev()
        .find(|(l, ..)| {
            let t = lines.get(*l).copied().unwrap_or("");
            t.len() - t.trim_start_matches(' ').len() < indent
        })?;
    Some((owner.1, event))
}

/// The rows of `craw/formParse`'s component tree: indented text and the
/// 0-based line of each object.
pub fn outline_rows(form: &serde_json::Value) -> Vec<(String, usize)> {
    fn walk(o: &serde_json::Value, depth: usize, rows: &mut Vec<(String, usize)>) {
        let line = o["line"].as_u64().unwrap_or(0) as usize;
        let events: Vec<String> = o["events"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|e| {
                format!(
                    "{}{}",
                    e["name"].as_str().unwrap_or(""),
                    e["handler"]
                        .as_str()
                        .map(|h| format!("={h}"))
                        .unwrap_or_default()
                )
            })
            .collect();
        let on = if events.is_empty() {
            String::new()
        } else {
            format!("  [on {}]", events.join(", "))
        };
        rows.push((
            format!(
                "{}{}: {}{on}",
                "  ".repeat(depth),
                o["name"].as_str().unwrap_or("?"),
                o["class"].as_str().unwrap_or("?")
            ),
            line,
        ));
        for c in o["children"].as_array().into_iter().flatten() {
            walk(c, depth + 1, rows);
        }
    }
    let mut rows = Vec::new();
    walk(form, 0, &mut rows);
    rows
}

impl CrawFeature {
    /// Tools > Craw > Cycle the Run Mode: Interpreted, Compiled.
    fn cycle_run_mode(&mut self, ide: &mut Ide, app: &mut App) {
        let next = RunMode::parse(ide.feature_setting(SET_RUN_MODE).unwrap_or("")).next();
        ide.set_feature_setting(app, SET_RUN_MODE, next.key());
        modes::set_run_mode(next);
        ide.set_status(
            app,
            format!("Craw run mode: {}. {}", next.short(), next.help()),
        );
    }

    fn tool_path(ide: &Ide) -> String {
        ide.settings.tool_paths("craw").toolchain
    }

    /// The Craw source file to act on: the active one, else the project's
    /// entry file.
    fn target(ide: &Ide, app: &App) -> Option<PathBuf> {
        ide.active_path(app)
            .filter(|p| craw_lang::is_source(p))
            .or_else(|| {
                ide.project_root
                    .as_deref()
                    .filter(|r| crate::lang::of_project(r).is_some_and(|l| l.id() == "craw"))
                    .and_then(craw_lang::entry_of)
            })
    }

    fn active_form(ide: &Ide, app: &App) -> Option<PathBuf> {
        ide.active_path(app).filter(|p| craw_lang::is_form(p))
    }

    /// Whether the open project is a Craw one.
    fn in_craw_project(ide: &Ide) -> bool {
        ide.project_root
            .as_deref()
            .and_then(crate::lang::of_project)
            .is_some_and(|l| l.id() == "craw")
    }

    /// F9 / Ctrl+F9 in a loose Craw file (or in a Craw file while another
    /// language's project is open): builds that file.
    fn build_file(&mut self, ide: &mut Ide, app: &mut App, run: bool) -> bool {
        let Some(path) = ide.active_path(app).filter(|p| craw_lang::is_source(p)) else {
            return false;
        };
        if Self::in_craw_project(ide) {
            return false;
        }
        if !ide.save_modified_docs(app) {
            return true;
        }
        let language: &'static dyn crate::lang::Language = &craw_lang::Craw;
        // The Craw project above the file builds as a project; else the file alone.
        let project = crate::lang::find_project(&path)
            .filter(|(_, l)| l.id() == "craw")
            .map(|(d, _)| d);
        let dir = match project {
            Some(d) => d,
            None => {
                craw_lang::set_entry_override(Some(path.clone()));
                path.parent().map(Path::to_path_buf).unwrap_or_default()
            }
        };
        ide.launch_build(app, dir, language, run);
        true
    }

    fn run_interpreted(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(file) = Self::target(ide, app) else {
            ide.set_status(app, "Open a Craw file (or a Craw project) to run it.");
            return;
        };
        let Some((crawler, lead)) = craw_lang::find_interpreter(&Self::tool_path(ide)) else {
            self.missing_tools(ide, app, true);
            return;
        };
        if !ide.save_modified_docs(app) {
            return;
        }
        let dir = file.parent().map(Path::to_path_buf).unwrap_or_default();
        let root = crate::lang::find_project(&file)
            .filter(|(_, l)| l.id() == "craw")
            .map(|(d, _)| d)
            .unwrap_or_else(|| dir.clone());
        if crate::lang::craw_modes::requires_compilation(&root, &file)
            && !crate::lang::craw_capabilities::supports_rust_interop(&crawler, &lead)
        {
            ide.set_status(app, crate::lang::craw_modes::RUST_INTEROP_NOTICE);
            return;
        }
        if let Some(job) = ide.run_job.take() {
            job.kill();
        }
        if let Some(lb) = ide.output {
            app[lb].items_mut().clear();
        }
        if self.prepare_runtime(ide, app, &root) {
            return;
        }
        let mut args = lead;
        args.push(file.to_string_lossy().to_string());
        ide.add_output(
            app,
            format!(
                "Running {}",
                crate::workflow::command_line(&crawler.to_string_lossy(), &args)
            ),
        );
        ide.show_bottom_page(app, ide.output_page);
        args.extend(crate::designer::ide::split_args(
            &ide.settings.run_parameters,
        ));
        let env = craw_lang::run_env_in(&Self::tool_path(ide), &root);
        start_craw_run(ide, app, &crawler, &dir, &args, &env);
        let name = file
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        ide.set_status(
            app,
            format!("Running {name} in the Craw interpreter. Ctrl+F2 stops it."),
        );
    }

    /// A project with a chart needs the CCL runtime with the Charts package: when it is not built
    /// yet, builds it now (the Messages pane says "Preparing the CCL runtime with the Charts
    /// package") and returns `true`: the run starts again from the keyboard when it is ready.
    fn prepare_runtime(&mut self, ide: &mut Ide, app: &mut App, root: &Path) -> bool {
        let Some(rt) = craw_lang::project_runtime(root) else {
            return false;
        };
        if craw_lang::runtime_lib_file(&rt).is_file() {
            return false;
        }
        ide.set_status(
            app,
            "Preparing the CCL runtime for this project first: run again when the build is done.",
        );
        let language: &'static dyn crate::lang::Language = &craw_lang::Craw;
        ide.launch_build(app, root.to_path_buf(), language, false);
        true
    }

    fn repl(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((crawler, lead)) = craw_lang::find_interpreter(&Self::tool_path(ide)) else {
            self.missing_tools(ide, app, true);
            return;
        };
        let dir = ide
            .project_root
            .clone()
            .or_else(|| {
                ide.active_path(app)
                    .and_then(|p| p.parent().map(Path::to_path_buf))
            })
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
        ide.with_feature::<super::terminal::TerminalFeature, _>(app, |t, ide, app| {
            t.run_program(ide, app, "Craw REPL", &crawler, lead, (&dir, &[]))
        });
        ide.set_status(app, "The Craw REPL (craw repl) runs in the terminal: type Craw code, :ast, :type, :transpile; Ctrl+D leaves.");
    }

    fn debug_file(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(file) = Self::target(ide, app) else {
            ide.set_status(app, "Open a Craw file (or a Craw project) to debug it.");
            return;
        };
        if craw_lang::find_dap(&Self::tool_path(ide)).is_none() {
            self.missing_tools(ide, app, false);
            return;
        }
        if !ide.save_modified_docs(app) {
            return;
        }
        let dir = file.parent().map(Path::to_path_buf).unwrap_or_default();
        let root = crate::lang::find_project(&file)
            .filter(|(_, l)| l.id() == "craw")
            .map(|(d, _)| d)
            .unwrap_or_else(|| dir.clone());
        if self.prepare_runtime(ide, app, &root) {
            return;
        }
        let language: &'static dyn crate::lang::Language = &craw_lang::Craw;
        ide.with_feature::<super::debug::DebugFeature, _>(app, |d, ide, app| {
            d.launch_program(ide, app, &file, &dir, language, None)
        });
    }

    fn organize_imports(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(path) = ide.active_path(app).filter(|p| craw_lang::is_source(p)) else {
            ide.set_status(app, "Organize Imports needs a Craw file in the editor.");
            return;
        };
        let Some(id) = ide.lsp_request(
            app,
            &path,
            "craw/organizeImports",
            json!({ "textDocument": "$doc" }),
        ) else {
            ide.set_status(app, "craw lsp is not running for this file.");
            return;
        };
        match ide.lsp_wait_answer(app, &path, &id, std::time::Duration::from_secs(3)) {
            Some(Ok(v)) => {
                // `{edit}`: a WorkspaceEdit (changes by uri) or a list of text edits.
                let edit = v.get("edit").cloned().unwrap_or(v);
                let edits = text_edits_of(&edit);
                if edits.is_empty() {
                    ide.set_status(app, "The imports are organized already.");
                } else if ide.apply_lsp_edits(app, &path, &edits) {
                    ide.set_status(app, "Imports organized.");
                }
            }
            Some(Err(e)) => ide.set_status(app, format!("Organize Imports: {e}")),
            None => ide.set_status(app, "craw lsp did not answer Organize Imports."),
        }
    }

    fn form_components(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(path) = Self::active_form(ide, app) else {
            ide.set_status(app, "Open a .crawform file to list its components.");
            return;
        };
        let Some(id) = ide.lsp_request(
            app,
            &path,
            "craw/formParse",
            json!({ "textDocument": "$doc" }),
        ) else {
            ide.set_status(app, "craw lsp is not running for this file.");
            return;
        };
        match ide.lsp_wait_answer(app, &path, &id, std::time::Duration::from_secs(3)) {
            Some(Ok(v)) => {
                ide.clear_messages(app);
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                ide.add_message(app, format!("Components of {name}"), None);
                for (text, line) in outline_rows(&v["form"]) {
                    let m = crate::lang::BuildMessage {
                        level: "note".into(),
                        text: text.clone(),
                        file: Some(path.clone()),
                        line: line + 1,
                        column: 1,
                        detail: String::new(),
                    };
                    ide.add_message(app, text, Some(m));
                }
                for d in v["diagnostics"].as_array().into_iter().flatten() {
                    let line = d["line"].as_u64().unwrap_or(0) as usize + 1;
                    let level = d["severity"].as_str().unwrap_or("error").to_string();
                    let text = d["message"].as_str().unwrap_or("").to_string();
                    let m = crate::lang::BuildMessage {
                        level: level.clone(),
                        text: text.clone(),
                        file: Some(path.clone()),
                        line,
                        column: 1,
                        detail: String::new(),
                    };
                    ide.add_message(app, format!("{name}({line}): {level}: {text}"), Some(m));
                }
                ide.show_bottom_page(app, ide.messages_page);
            }
            Some(Err(e)) => ide.set_status(app, format!("The form could not be read: {e}")),
            None => ide.set_status(app, "craw lsp did not answer."),
        }
    }

    fn handler_stub(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(path) = Self::active_form(ide, app) else {
            ide.set_status(
                app,
                "Open a .crawform file and put the caret on an `on Event = handler` line.",
            );
            return;
        };
        let Some(editor) = ide.editor_of(&path) else {
            return;
        };
        let (text, line) = (app[editor].text(), app[editor].caret().line);
        let Some((component, event)) = event_at(&text, line) else {
            ide.set_status(
                app,
                "Put the caret on an `on Event = handler` line of the form.",
            );
            return;
        };
        let Some(id) = ide.lsp_request(
            app,
            &path,
            "craw/formHandlerStub",
            json!({ "textDocument": "$doc", "path": component, "event": event }),
        ) else {
            ide.set_status(app, "craw lsp is not running for this file.");
            return;
        };
        let answer = match ide.lsp_wait_answer(app, &path, &id, std::time::Duration::from_secs(3)) {
            Some(Ok(v)) => v,
            Some(Err(e)) => {
                ide.set_status(app, format!("No handler stub: {e}"));
                return;
            }
            None => {
                ide.set_status(app, "craw lsp did not answer.");
                return;
            }
        };
        let handler = answer["handler"].as_str().unwrap_or("handler").to_string();
        let Some(stub) = answer["stub"].as_str() else {
            ide.set_status(
                app,
                format!("{handler} is defined already in the paired file."),
            );
            return;
        };
        let paired = path.with_extension("craw");
        if !ide.flush_doc(app, &paired) {
            return;
        }
        let mut code = match std::fs::read_to_string(&paired) {
            Ok(code) => code,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => {
                ide.set_status(app, format!("Could not read {}: {e}", paired.display()));
                return;
            }
        };
        if !code.is_empty() && !code.ends_with('\n') {
            code.push('\n');
        }
        if !code.is_empty() {
            code.push('\n');
        }
        let at = code.lines().count();
        code.push_str(stub);
        if !code.ends_with('\n') {
            code.push('\n');
        }
        if let Err(e) = ccl::fsutil::write_atomic(&paired, &code) {
            ide.set_status(app, format!("Could not write {}: {e}", paired.display()));
            return;
        }
        if ide.doc_index(&paired).is_some() {
            ide.reload_doc(app, &paired);
        }
        ide.open_file(app, &paired, Some(TextPos::new(at + 1, 0)));
        // A form open in the designer is checked again: its "handler not defined" warning goes.
        ide.craw_refresh_diagnostics(app);
        ide.set_status(
            app,
            format!(
                "Added {handler} to {}.",
                paired
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default()
            ),
        );
    }

    /// The Craw tools were not found: says what to do (once for the
    /// first `.craw` file opened; `always` for a command that needs them).
    fn missing_tools(&mut self, ide: &mut Ide, app: &mut App, always: bool) {
        let Some(l) = crate::lang::by_id("craw") else {
            return;
        };
        let hint = l.toolchain().map_or("", |t| t.install_hint());
        ide.set_status(app, format!("The Craw tools were not found. {hint}"));
        if always || !self.told {
            self.told = true;
            ide.offer_toolchain_install(app, l, false);
        }
    }

    fn file_opened(&mut self, ide: &mut Ide, app: &mut App, path: &Path) {
        if self.told
            || (!craw_lang::is_source(path) && !craw_lang::is_form(path))
            || ide.settings_file.is_none()
        {
            return;
        }
        let paths = ide.settings.tool_paths("craw");
        let have_tools = craw_lang::CrawCompiler.locate(&paths.toolchain).is_some()
            && craw_lang::CrawLsp.command(&paths).is_some();
        if !have_tools {
            self.told = true;
            let hint = crate::lang::by_id("craw")
                .and_then(|l| l.toolchain())
                .map_or("", |t| t.install_hint());
            ide.set_status(
                app,
                format!("Craw files are highlighted only: the Craw tools were not found. {hint}"),
            );
        }
    }
}

/// Whether lesson `file` of the Craw tour at `root` runs in the compiler
/// (`run = "craw"` in its `tour.toml`).
pub fn lesson_runs_compiled(root: &Path, file: &str) -> bool {
    let Ok(text) = std::fs::read_to_string(root.join(crate::lang::tours::MARKER)) else {
        return false;
    };
    let Ok(doc) = text.parse::<toml_edit::DocumentMut>() else {
        return false;
    };
    doc.get("lesson")
        .and_then(|l| l.as_array_of_tables())
        .is_some_and(|a| {
            a.iter().any(|t| {
                t.get("file").and_then(|v| v.as_str()) == Some(file)
                    && t.get("run").and_then(|v| v.as_str()) == Some("craw")
            })
        })
}

/// What runs (F9) and checks (Ctrl+Alt+K) lesson `file` of the Craw tour at
/// `root`: `craw repl <file>`, or `craw run <file>` for a lesson that needs the
/// compiler.  A lesson passes when it exits 0 and prints no [FAILED] and no
/// [SKIPPED] line.  `None`: the tool is not found.
pub(super) fn lesson_command(ide: &Ide, root: &Path, file: &str) -> Option<(PathBuf, Vec<String>)> {
    let configured = ide.settings.tool_paths("craw").toolchain;
    if lesson_runs_compiled(root, file) {
        craw_lang::find_tool("craw", &configured)
            .map(|c| (c, vec!["run".to_string(), file.to_string()]))
    } else {
        craw_lang::find_interpreter(&configured).map(|(c, mut args)| {
            args.push(file.to_string());
            (c, args)
        })
    }
}

/// The text edits of `edit`: a list of them, or the ones a
/// `WorkspaceEdit` has for its first file.
fn text_edits_of(edit: &serde_json::Value) -> Vec<lsp_types::TextEdit> {
    if let Ok(list) = serde_json::from_value::<Vec<lsp_types::TextEdit>>(edit.clone()) {
        return list;
    }
    serde_json::from_value::<lsp_types::WorkspaceEdit>(edit.clone())
        .ok()
        .and_then(|w| w.changes)
        .and_then(|c| c.into_values().next())
        .unwrap_or_default()
}

/// Runs a Craw program (`craw repl file`, or a program `craw build` made): its
/// output goes to the Output pane, and its runtime error report to the
/// Messages pane (the error at the failing statement, a note per stack frame,
/// the editor marked at the line) - see [`craw_lang::RuntimeErrorReader`].
pub(crate) fn start_craw_run(
    ide: &mut Ide,
    app: &mut App,
    program: &Path,
    dir: &Path,
    args: &[String],
    env: &[(String, String)],
) {
    use crate::designer::build::RunEvent;
    let (sender, me) = (app.sender(), ide.me());
    let reader = Arc::new(Mutex::new(craw_lang::RuntimeErrorReader::default()));
    let first = Arc::new(Mutex::new(true));
    let root = dir.to_path_buf();
    clear_run_error(ide, app);
    ide.run_job = Some(crate::designer::build::start_run_with_env(
        program,
        dir,
        args,
        env,
        move |ev| {
            // Reports are printed on stderr, in one piece.
            let msgs = match &ev {
                RunEvent::Stderr(l) => reader
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .line(&root, l),
                RunEvent::Exited(_) => reader
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .finish(),
                RunEvent::Stdout(_) => Vec::new(),
            };
            let first = first.clone();
            sender.queue(move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| {
                    ide.run_event(app, ev);
                    if !msgs.is_empty() {
                        show_runtime_error(
                            ide,
                            app,
                            msgs,
                            &mut first
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner),
                        );
                    }
                });
            });
        },
    ));
}

/// The Messages row of a runtime error or one of its stack frames.
pub fn runtime_row(m: &crate::lang::BuildMessage) -> String {
    let place = m.file.as_ref().map(|f| {
        format!(
            "{}({},{})",
            f.file_name()
                .map(|n| n.to_string_lossy())
                .unwrap_or_default(),
            m.line,
            m.column
        )
    });
    match (m.level.as_str(), place) {
        ("error", Some(p)) => format!("[Craw Error] {p}: {}", m.text),
        ("error", None) => format!("[Craw Error] {}", m.text),
        (_, Some(p)) => format!("      {}  {p}", m.text),
        (_, None) => format!("      {}", m.text),
    }
}

/// Puts a runtime error report in Messages and marks the line it is at in
/// the editor. The first one of a run replaces the build's rows.
fn show_runtime_error(
    ide: &mut Ide,
    app: &mut App,
    msgs: Vec<crate::lang::BuildMessage>,
    first: &mut bool,
) {
    if std::mem::take(first) {
        ide.clear_messages(app);
    }
    let start = ide.build_messages.len();
    for m in &msgs {
        ide.add_message(app, runtime_row(m), Some(m.clone()));
    }
    if let (Some(lb), Some(e)) = (ide.messages, msgs.first()) {
        app[lb].set_item_index(start as i32);
        ide.show_bottom_page(app, ide.messages_page);
        ide.set_status(app, format!("The program stopped with a runtime error: {} (Messages: double-click a row to go to its line).", e.text));
    }
    if let Some(e) = msgs.first().filter(|e| e.is_error() && e.file.is_some()) {
        mark_run_error(ide, app, e);
        let (file, at) = (
            e.file.clone().unwrap(),
            TextPos::new(e.line.max(1) - 1, e.column.max(1) - 1),
        );
        ide.open_file(app, &file, Some(at));
    }
}

/// The end column (0-based, exclusive) of the word at `col` of `line`, or
/// one character on when there is none.
fn word_end(line: &str, col: usize) -> usize {
    let chars: Vec<char> = line.chars().collect();
    let mut end = col;
    while end < chars.len() && (chars[end].is_alphanumeric() || chars[end] == '_') {
        end += 1;
    }
    end.max(col + 1)
}

/// The error lens, gutter mark, line tint, overview tick and squiggle of a
/// runtime error, on its line (until the next run, or an edit that moves it).
fn mark_run_error(ide: &mut Ide, app: &mut App, e: &crate::lang::BuildMessage) {
    let Some(file) = e.file.clone() else { return };
    let (line, col) = (e.line.max(1) - 1, e.column.max(1) - 1);
    let red = Color::Rgb(207, 34, 46);
    let mut d = Decorations::default();
    d.gutter.push(
        GutterMark::new(line, GutterGlyph::Char('!'), red)
            .with_tooltip(format!("Runtime error: {}", e.text)),
    );
    d.backgrounds.push(LineBackground {
        line,
        color: Color::Rgb(253, 232, 232),
    });
    d.ghost.push(GhostText {
        color: Some(red),
        ..GhostText::new(line, format!("   {}", e.text))
    });
    d.overview.push(OverviewMark {
        line,
        color: red,
        lane: OverviewLane::Right,
    });
    ide.set_decorations(app, &file, RUN_ERROR_LAYER, d);
    if let Some(ed) = ide.editor_of(&file) {
        let text = app[ed].line_text(line);
        let range = TextRange::new(
            TextPos::new(line, col),
            TextPos::new(line, word_end(&text, col)),
        );
        let mut diags = app[ed].diagnostics().to_vec();
        diags.retain(|x| x.source.as_deref() != Some(RUN_ERROR_SOURCE));
        diags.push(EditorDiagnostic {
            range,
            severity: DiagnosticSeverity::Error,
            message: e.text.clone(),
            source: Some(RUN_ERROR_SOURCE.into()),
            code: None,
            related: Vec::new(),
        });
        app[ed].set_diagnostics(diags);
    }
}

/// Removes the previous run's error marks (a new run starts).
fn clear_run_error(ide: &mut Ide, app: &mut App) {
    for f in ide.decorated_files(app, RUN_ERROR_LAYER) {
        if let Some(ed) = ide.editor_of(&f) {
            let mut diags = app[ed].diagnostics().to_vec();
            diags.retain(|x| x.source.as_deref() != Some(RUN_ERROR_SOURCE));
            app[ed].set_diagnostics(diags);
        }
    }
    ide.clear_decoration_layer(app, RUN_ERROR_LAYER);
}

pub trait CrawFeatureIde {
    /// A program `craw build` made (`.craw/<name>` beside its entry) runs
    /// with its runtime errors read from stderr, like the interpreter's.
    /// `false`: `exe` is not a Craw program.
    fn run_craw_program(&mut self, app: &mut App, dir: &Path, exe: &Path) -> bool;
}

impl CrawFeatureIde for Ide {
    /// A program `craw build` made (`.craw/<name>` beside its entry) runs
    /// with its runtime errors read from stderr, like the interpreter's.
    /// `false`: `exe` is not a Craw program.
    fn run_craw_program(&mut self, app: &mut App, dir: &Path, exe: &Path) -> bool {
        if exe
            .parent()
            .and_then(|p| p.file_name())
            .is_none_or(|n| n != ".craw")
        {
            return false;
        }
        if let Some(lb) = self.output {
            app[lb].items_mut().clear();
        }
        self.add_output(app, format!("Running {}", exe.display()));
        self.show_bottom_page(app, self.output_page);
        let args = crate::designer::ide::split_args(&self.settings.run_parameters);
        let name = exe
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let env = craw_lang::run_env_in(&self.settings.tool_paths("craw").toolchain, dir);
        start_craw_run(self, app, exe, dir, &args, &env);
        self.set_status(app, format!("Running {name}. Ctrl+F2 stops it."));
        true
    }
}

impl IdeFeature for CrawFeature {
    fn tour_command(
        &self,
        ide: &Ide,
        language: &str,
        root: &Path,
        file: &str,
    ) -> Option<Option<(PathBuf, Vec<String>)>> {
        (language == "craw").then(|| lesson_command(ide, root, file))
    }
    fn start_program(&mut self, ide: &mut Ide, app: &mut App, dir: &Path, exe: &Path) -> bool {
        // A Craw program's runtime errors are read from its stderr.
        ide.run_craw_program(app, dir, exe)
    }
    fn form_file(&self, path: &Path) -> bool {
        super::super::craw_forms::is_crawform(path)
    }
    fn form_load(&mut self, ide: &mut Ide, app: &mut App, path: &str) -> Option<bool> {
        super::super::craw_forms::is_crawform(Path::new(path)).then(|| ide.craw_load(app, path))
    }
    fn form_active(&self, ide: &Ide) -> bool {
        ide.craw_active()
    }
    fn form_is_open(&self, ide: &Ide) -> bool {
        ide.craw_form_open()
    }
    fn form_leave(&mut self, ide: &mut Ide, app: &mut App) {
        ide.craw_leave(app);
    }
    fn form_save(&mut self, ide: &mut Ide, app: &mut App, path: &str) -> Option<bool> {
        (ide.craw_active() && super::super::craw_forms::is_crawform(Path::new(path)))
            .then(|| ide.craw_save(app, path))
    }
    fn form_sync(&mut self, ide: &mut Ide, app: &mut App, force: bool) {
        ide.craw_sync(app, force);
    }
    fn form_text(&self) -> Option<String> {
        super::super::craw_forms::current_text()
    }
    fn try_apply_form_text(&mut self, ide: &mut Ide, app: &mut App) -> Option<bool> {
        ide.craw_active().then(|| ide.craw_apply_text(app))
    }
    fn form_idle(&mut self, ide: &mut Ide, app: &mut App) {
        ide.craw_open_idle(app);
    }
    fn form_handlers_changed(&mut self, ide: &mut Ide, app: &mut App) {
        ide.craw_refresh_diagnostics(app);
    }
    fn id(&self) -> &'static str {
        "craw"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn options_pages(&self) -> Vec<Box<dyn OptionsPage>> {
        vec![Box::new(CrawOptions::default())]
    }

    fn setup(&mut self, ide: &mut Ide, _app: &mut App) {
        modes::set_run_mode(mode_of(&ide.settings.features));
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            RUN_MODE => self.cycle_run_mode(ide, app),
            RUN_INTERPRETED => self.run_interpreted(ide, app),
            REPL => self.repl(ide, app),
            DEBUG_FILE => self.debug_file(ide, app),
            ORGANIZE_IMPORTS => self.organize_imports(ide, app),
            FORM_COMPONENTS => self.form_components(ide, app),
            HANDLER_STUB => self.handler_stub(ide, app),
            _ => {}
        }
    }

    /// F9 and Ctrl+F9 in a Craw file outside a Craw project.
    fn claim_command(&mut self, ide: &mut Ide, app: &mut App, cmd: IdeCommand) -> bool {
        match cmd {
            IdeCommand::RunApp => self.build_file(ide, app, true),
            IdeCommand::Compile => self.build_file(ide, app, false),
            _ => false,
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        if let IdeEvent::FileOpened { path, .. } = ev {
            let path = path.to_path_buf();
            self.file_opened(ide, app, &path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FORM: &str = "# Main window\nobject MainForm: Form\n    caption = \"Demo\"\n\n    object Panel1: Panel  # a panel\n        object OkButton: Button\n            caption = \"OK\"\n            on Click = ok_click\n    object Cancel: Button\n        on Click = cancel\n";

    #[test]
    fn objects_nest_by_indentation() {
        crate::register();
        let o = form_objects(FORM);
        assert_eq!(o.len(), 4);
        assert_eq!(
            (o[0].0, o[0].1.clone(), o[0].2.as_str()),
            (1, vec!["MainForm".to_string()], "Form")
        );
        assert_eq!(o[2].1, ["MainForm", "Panel1", "OkButton"]);
        assert_eq!(
            o[1].2, "Panel",
            "a trailing comment is not part of the class"
        );
        assert_eq!(
            o[3].1,
            ["MainForm", "Cancel"],
            "a sibling of Panel1 leaves it"
        );
    }

    #[test]
    fn an_event_line_names_its_component_and_event() {
        crate::register();
        assert_eq!(
            event_at(FORM, 7),
            Some((
                vec!["MainForm".into(), "Panel1".into(), "OkButton".into()],
                "Click".into()
            ))
        );
        assert_eq!(
            event_at(FORM, 9),
            Some((vec!["MainForm".into(), "Cancel".into()], "Click".into()))
        );
        assert_eq!(event_at(FORM, 2), None, "a property is no event");
        assert_eq!(event_at(FORM, 99), None);
    }

    #[test]
    fn a_craw_tour_lesson_can_ask_for_the_compiler() {
        crate::register();
        let tour = crate::lang::tours::embedded("craw").expect("the Craw tour");
        let dir = std::env::temp_dir().join(format!("rs-craw-tour-{}", std::process::id()));
        crate::lang::tours::create("craw", &dir).unwrap();
        let compiled: Vec<&str> = tour
            .lessons
            .iter()
            .filter(|l| lesson_runs_compiled(&dir, &l.file))
            .map(|l| l.file.as_str())
            .collect();
        assert_eq!(compiled, ["lessons/lesson18_rust_interop.craw"]);
        assert_eq!(crate::lang::of_project(&dir).map(|l| l.id()), Some("craw"));
        assert_eq!(
            crate::lang::tours::check_args("craw", &tour.lessons[0]),
            ["lessons/lesson01_hello.craw"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_outline_lists_components_with_their_events() {
        crate::register();
        let form = json!({
            "name": "MainForm", "class": "Form", "line": 1, "events": [],
            "children": [{ "name": "Ok", "class": "Button", "line": 3, "events": [{ "name": "Click", "handler": "ok_click" }], "children": [] }]
        });
        assert_eq!(
            outline_rows(&form),
            vec![
                ("MainForm: Form".to_string(), 1),
                ("  Ok: Button  [on Click=ok_click]".to_string(), 3)
            ]
        );
    }

    #[test]
    fn runtime_error_rows_name_the_file_line_and_column() {
        crate::register();
        let at = |text: &str, level: &str, line, column| crate::lang::BuildMessage {
            level: level.into(),
            text: text.into(),
            file: Some(PathBuf::from("/p/src/main.craw")),
            line,
            column,
            detail: String::new(),
        };
        assert_eq!(
            runtime_row(&at("IndexError: list index out of range", "error", 7, 13)),
            "[Craw Error] main.craw(7,13): IndexError: list index out of range"
        );
        assert_eq!(
            runtime_row(&at("at outer", "note", 5, 9)),
            "      at outer  main.craw(5,9)"
        );
        let more = crate::lang::BuildMessage {
            level: "note".into(),
            text: "... 5985 more frames".into(),
            file: None,
            line: 0,
            column: 0,
            detail: String::new(),
        };
        assert_eq!(runtime_row(&more), "      ... 5985 more frames");
    }

    #[test]
    fn the_squiggle_covers_the_word_at_the_column() {
        crate::register();
        assert_eq!(word_end("    return xs[5]", 11), 13, "xs");
        assert_eq!(word_end("x = 1 / n", 6), 7, "an operator is one character");
        assert_eq!(word_end("ab", 2), 3, "past the end still gets a character");
    }

    #[test]
    fn text_edits_come_as_a_list_or_a_workspace_edit() {
        crate::register();
        let one = json!([{ "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 1 } }, "newText": "x" }]);
        assert_eq!(text_edits_of(&one).len(), 1);
        let ws = json!({ "changes": { "file:///a.craw": one } });
        assert_eq!(text_edits_of(&ws).len(), 1);
        assert!(text_edits_of(&json!(null)).is_empty());
    }
}
