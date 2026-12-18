//! OCaml in the IDE (the language itself: `crate::lang::ocaml`):
//!
//! * Tools > Options > OCaml: the opam switch, and ocamllsp's options (code lenses with the type of each
//!   top-level value, extended hover, inlay hints, dune diagnostics, syntax documentation) and extra
//!   `dune build` arguments.  They apply to ocamllsp and to every dune command the IDE starts; changes restart
//!   ocamllsp;
//! * Tools > OCaml: dune Build, Build All, Test, Test (Watch), Clean, Promote (accept an expect or cram test's new
//!   output), Format (`dune fmt`), Exec; Switch Between .ml and .mli (Alt+O, ocamllsp's
//!   `ocamllsp/switchImplIntf`), Generate .mli from .ml (`ocamllsp/inferIntf`), Show Type of Selection with
//!   more or less detail (`ocamllsp/typeEnclosing`), Next and Previous Typed Hole (`ocamllsp/jumpToTypedHole`),
//!   Create .ocamlformat, opam Install Dependencies, Environment, Restart Language Server, Show Language Server Log,
//!   Install OCaml Toolchain and Tools;
//! * the code actions ocamllsp offers (Destruct: fill the match cases; Construct: fill a typed hole; add missing
//!   cases; inline; type-annotate; remove type annotation) are the editor's quick fixes (Ctrl+.);
//! * F9 / Ctrl+F9 on an `.ml` file outside a dune project: `ocamlfind ocamlopt` (native code), then the program runs;
//! * Run mode (Options > OCaml > Run, or Tools > OCaml > Cycle the Run Mode): Native (default), Bytecode or Interpreted,
//!   for quick tests ([`crate::lang::ocaml_modes`]); the loose-file F9 and the dune build honor it, Debug stays native.
//!
//! Compile, Run, Debug and the Test Explorer need nothing here: they are the language's
//! ([`crate::lang::ocaml::Ocaml`]).

use std::path::{Path, PathBuf};

use super::*;
use crate::designer::build::BuildStep;
use crate::lang::ocaml as ocamllang;
use crate::lang::ocaml::OcamlSettings;
use crate::lang::ocaml_modes::{self as modes, RunMode};
use ccl::stdctrls::CheckBox;

pub const SWITCH: &str = "OCaml.SwitchImplIntf";
pub const INFER_INTF: &str = "OCaml.InferIntf";
pub const TYPE: &str = "OCaml.ShowType";
pub const TYPE_MORE: &str = "OCaml.ShowTypeMore";
pub const TYPE_LESS: &str = "OCaml.ShowTypeLess";
pub const NEXT_HOLE: &str = "OCaml.NextTypedHole";
pub const PREV_HOLE: &str = "OCaml.PreviousTypedHole";
pub const BUILD: &str = "OCaml.DuneBuild";
pub const BUILD_ALL: &str = "OCaml.DuneBuildAll";
pub const TEST: &str = "OCaml.DuneTest";
pub const WATCH: &str = "OCaml.DuneTestWatch";
pub const CLEAN: &str = "OCaml.DuneClean";
pub const PROMOTE: &str = "OCaml.DunePromote";
pub const FMT: &str = "OCaml.DuneFmt";
pub const EXEC: &str = "OCaml.DuneExec";
pub const OCAMLFORMAT: &str = "OCaml.CreateOcamlformat";
pub const DEPS: &str = "OCaml.OpamDeps";
pub const ENV: &str = "OCaml.Environment";
pub const RESTART: &str = "OCaml.RestartServer";
pub const LOG: &str = "OCaml.ServerLog";
pub const INSTALL: &str = "OCaml.InstallToolchain";
pub const INSTALL_TOOLS: &str = "OCaml.InstallTools";
pub const RUN_MODE: &str = "OCaml.CycleRunMode";

const M: &str = "&Tools/OCa&ml";

const COMMANDS: &[CommandSpec] = &[
    // Alt+O is Switch Header/Source of C and C++ (it hands over to this command for an OCaml file).
    CommandSpec::new(SWITCH, "OCaml: &Switch Between .ml and .mli")
        .menu(M)
        .group(1),
    CommandSpec::new(INFER_INTF, "OCaml: Generate .&mli from .ml")
        .menu(M)
        .group(1),
    CommandSpec::new(TYPE, "OCaml: Show &Type of Selection")
        .menu(M)
        .group(2),
    CommandSpec::new(TYPE_MORE, "OCaml: Show Type, More Detail (expand aliases)")
        .menu(M)
        .group(2),
    CommandSpec::new(TYPE_LESS, "OCaml: Show Type, Less Detail")
        .menu(M)
        .group(2),
    CommandSpec::new(NEXT_HOLE, "OCaml: Next Typed &Hole")
        .menu(M)
        .group(2),
    CommandSpec::new(PREV_HOLE, "OCaml: &Previous Typed Hole")
        .menu(M)
        .group(2),
    CommandSpec::new(BUILD, "dune &Build").menu(M).group(3),
    CommandSpec::new(BUILD_ALL, "dune Build @&all")
        .menu(M)
        .group(3),
    CommandSpec::new(TEST, "dune T&est").menu(M).group(3),
    CommandSpec::new(WATCH, "dune Test (&watch: rebuild on every change)")
        .menu(M)
        .group(3),
    CommandSpec::new(EXEC, "dune E&xec...").menu(M).group(3),
    CommandSpec::new(
        RUN_MODE,
        "OCaml: Cycle the Run &Mode (Native, Bytecode, Interpreted)",
    )
    .menu(M)
    .group(3),
    CommandSpec::new(CLEAN, "dune &Clean").menu(M).group(3),
    CommandSpec::new(
        PROMOTE,
        "dune Promote (accept the new output of failing expect and cram tests)",
    )
    .menu(M)
    .group(3),
    CommandSpec::new(FMT, "dune &Format (ocamlformat)")
        .menu(M)
        .group(3),
    CommandSpec::new(OCAMLFORMAT, "Create .&ocamlformat...")
        .menu(M)
        .group(4),
    CommandSpec::new(DEPS, "opam: Install Project &Dependencies")
        .menu(M)
        .group(4),
    CommandSpec::new(ENV, "opam: Show En&vironment")
        .menu(M)
        .group(4),
    CommandSpec::new(RESTART, "OCaml: &Restart Language Server")
        .menu(M)
        .group(5),
    CommandSpec::new(LOG, "Show OCaml &LSP Log")
        .menu(M)
        .group(5),
    CommandSpec::new(INSTALL, "&Install OCaml Toolchain (opam, OCaml, dune)...")
        .menu(M)
        .group(6),
    CommandSpec::new(
        INSTALL_TOOLS,
        "Install OCaml Tools (ocamllsp, ocamlformat, merlin)...",
    )
    .menu(M)
    .group(6),
];

// ---- settings ---------------------------------------------------------------------

const SET_SWITCH: &str = "ocaml.switch";
const SET_BUILD_ARGS: &str = "ocaml.build_args";
const SET_LENS: &str = "ocaml.codelens";
const SET_HOVER: &str = "ocaml.extended_hover";
const SET_HINTS: &str = "ocaml.inlay_hints";
const SET_DUNE_DIAG: &str = "ocaml.dune_diagnostics";
const SET_SYNTAX_DOC: &str = "ocaml.syntax_documentation";
const SET_RUN_MODE: &str = "ocaml.run_mode";

/// The OCaml settings in the IDE's feature settings.
pub fn settings_of(values: &FeatureSettings) -> OcamlSettings {
    OcamlSettings {
        switch: values.get(SET_SWITCH).unwrap_or("").to_string(),
        build_args: values.get(SET_BUILD_ARGS).unwrap_or("").to_string(),
        codelens: values.get_bool(SET_LENS, true),
        extended_hover: values.get_bool(SET_HOVER, true),
        inlay_hints: values.get_bool(SET_HINTS, true),
        dune_diagnostics: values.get_bool(SET_DUNE_DIAG, true),
        syntax_documentation: values.get_bool(SET_SYNTAX_DOC, true),
        run_mode: RunMode::parse(values.get(SET_RUN_MODE).unwrap_or("")),
    }
}

#[derive(Default)]
pub struct OcamlOptions {
    switch: Option<Handle<Edit>>,
    build_args: Option<Handle<Edit>>,
    run_mode: Option<Handle<ComboBox>>,
    checks: Vec<(&'static str, Handle<CheckBox>)>,
}

impl OptionsPage for OcamlOptions {
    fn caption(&self) -> &str {
        "OCaml"
    }

    fn build(&mut self, app: &mut App, page: &mut OptionsPageBuilder, values: &FeatureSettings) {
        page.text(app, "These apply to ocamllsp (ocaml-lsp-server) and to every dune command the IDE starts. The paths of dune and ocamllsp are on the Languages page; the tools are looked for in the project's _opam folder, in the environment of opam (what eval $(opam env) sets) and on the PATH.");
        page.group(app, "opam");
        let e = page.edit(
            app,
            "&Switch:",
            values.get(SET_SWITCH).unwrap_or(""),
            Width::Fill,
        );
        app[e].set_text_hint(
            "opam's current switch (or the project's _opam folder); a name or a folder",
        );
        self.switch = Some(e);
        let b = page.edit(
            app,
            "Extra dune &build arguments:",
            values.get(SET_BUILD_ARGS).unwrap_or(""),
            Width::Fill,
        );
        app[b].set_text_hint("for example --profile release, -j 4");
        self.build_args = Some(b);
        page.group(app, "Run");
        let cur = RunMode::parse(values.get(SET_RUN_MODE).unwrap_or(""));
        self.run_mode = Some(page.combo(
            app,
            "Run &mode (F9, Run):",
            RunMode::ALL.iter().map(|m| m.label().to_string()).collect(),
            RunMode::ALL.iter().position(|m| *m == cur).unwrap_or(0) as i32,
            Width::Fixed(520),
        ));
        page.note(app, "Native (the default) builds the dune .exe. Bytecode builds the .bc program and runs it with ocamlrun. Interpreted skips the build: a loose .ml file runs in the toplevel (ocaml file.ml), a dune project with dune exec ./bin/main.bc. Both skip native code generation, for quick tests.");
        page.note(app, modes::MODES_NOTE);
        page.group(app, "ocamllsp");
        for (key, label, default) in [
            (
                SET_LENS,
                "Show the type of each top-level value as a code &lens",
                true,
            ),
            (
                SET_HOVER,
                "Extended &hover: expand the type of the expression under the mouse",
                true,
            ),
            (
                SET_HINTS,
                "Inlay &hints: types of let-bound names and of function parameters",
                true,
            ),
            (
                SET_DUNE_DIAG,
                "Show dune's errors for dune &files as Problems",
                true,
            ),
            (SET_SYNTAX_DOC, "Document OCaml's &keywords on hover", true),
        ] {
            let c = page.check(app, label, values.get_bool(key, default));
            self.checks.push((key, c));
        }
        page.note(app, "Changes restart ocamllsp. Tools > OCaml > Install OCaml Tools installs ocaml-lsp-server, ocamlformat and merlin in the current switch.");
    }

    fn apply(&mut self, app: &App, values: &mut FeatureSettings) {
        for (key, e) in [(SET_SWITCH, self.switch), (SET_BUILD_ARGS, self.build_args)] {
            if let Some(e) = e {
                values.set(key, app[e].text().trim());
            }
        }
        if let Some(c) = self.run_mode {
            values.set(
                SET_RUN_MODE,
                RunMode::ALL
                    .get(app[c].item_index().max(0) as usize)
                    .map_or("", |m| m.key()),
            );
        }
        for (key, c) in &self.checks {
            let on = app[*c].checked();
            values.set(key, if on { "" } else { "false" });
        }
        ocamllang::set_settings(settings_of(values));
    }
}

// ---- the feature -------------------------------------------------------------------

fn reply(
    f: impl FnOnce(&mut OcamlFeature, &mut Ide, &mut App, Result<serde_json::Value, String>) + 'static,
) -> super::super::lsp::LspReply {
    Box::new(move |ide, app, r| {
        ide.with_feature::<OcamlFeature, _>(app, |feat, ide, app| f(feat, ide, app, r));
    })
}

/// A caret in a file: the path, the 0-based line and column, and the selection's end (line, column).
type CaretSpot = (PathBuf, usize, usize, Option<(usize, usize)>);
/// A Show Type request: file, 0-based line and column, the selection's end, the verbosity.
type ShowTypeRequest = (PathBuf, usize, usize, Option<(usize, usize)>, u32);

#[derive(Default)]
pub struct OcamlFeature {
    /// The last Show Type: file, 0-based line and column of the request, the selection's end, the verbosity.
    last_type: Option<ShowTypeRequest>,
    /// The tools are being installed: ocamllsp restarts when that ends.
    installing: bool,
    /// The first `dune build` of a project that has none is running: ocamllsp restarts when it ends (it needs the
    /// project built once to know the libraries).
    initial_build: bool,
    /// The projects whose first build was started this session.
    built: Vec<PathBuf>,
}

/// The caret (or the selection) of the active editor as an LSP position or range.
fn caret_json(ide: &Ide, app: &App) -> Option<CaretSpot> {
    let path = ide.active_path(app)?;
    let e = ide.active_editor(app)?;
    let c = app[e].caret();
    let sel = app[e].selection();
    let end = (sel.start != sel.end).then_some((sel.end.line, sel.end.col));
    let start = if end.is_some() {
        (sel.start.line, sel.start.col)
    } else {
        (c.line, c.col)
    };
    Some((path, start.0, start.1, end))
}

fn at_json(line: usize, col: usize, end: Option<(usize, usize)>) -> serde_json::Value {
    match end {
        Some((el, ec)) => {
            serde_json::json!({ "start": { "line": line, "character": col }, "end": { "line": el, "character": ec } })
        }
        None => serde_json::json!({ "line": line, "character": col }),
    }
}

impl OcamlFeature {
    fn sync(&mut self, ide: &Ide) -> bool {
        let new = settings_of(&ide.settings.features);
        // The run mode does not configure ocamllsp: changing it must not restart the server.
        let changed = OcamlSettings {
            run_mode: new.run_mode,
            ..ocamllang::settings()
        } != new;
        ocamllang::set_settings(new);
        changed
    }

    /// The dune project to act on: the open project when it is an OCaml one, else the one above the active file.
    fn project(ide: &Ide, app: &App) -> Option<PathBuf> {
        let open = ide
            .project_root
            .clone()
            .filter(|r| crate::lang::of_project(r).is_some_and(|l| l.id() == ocamllang::ID));
        open.or_else(|| {
            ide.active_path(app)
                .and_then(|p| crate::lang::find_project(&p))
                .filter(|(_, l)| l.id() == ocamllang::ID)
                .map(|(d, _)| d)
        })
    }

    fn tool(ide: &Ide, root: &Path, name: &str) -> Option<PathBuf> {
        let paths = ide.settings.tool_paths(ocamllang::ID);
        ocamllang::find_tool(
            name,
            root,
            if name == "dune" { &paths.toolchain } else { "" },
        )
    }

    fn run_dune(&mut self, ide: &mut Ide, app: &mut App, what: &str, args: &[&str]) {
        let Some(root) = Self::project(ide, app) else {
            ide.set_status(
                app,
                "Open an OCaml project (a folder with dune-project) first.",
            );
            return;
        };
        let Some(dune) = Self::tool(ide, &root, "dune") else {
            ide.set_status(
                app,
                crate::lang::Toolchain::install_hint(&ocamllang::OcamlToolchain),
            );
            return;
        };
        let full: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let step = ocamllang::dune_step(&dune, &full, &root, "error");
        ide.run_steps_in_messages(
            app,
            &root,
            what,
            &crate::workflow::command_line("dune", &full),
            vec![step],
        );
    }

    /// Tools > OCaml > Cycle the Run Mode: Native, Bytecode, Interpreted.
    fn cycle_run_mode(&mut self, ide: &mut Ide, app: &mut App) {
        let next = RunMode::parse(ide.feature_setting(SET_RUN_MODE).unwrap_or("")).next();
        ide.set_feature_setting(app, SET_RUN_MODE, next.key());
        self.sync(ide);
        ide.set_status(
            app,
            format!("OCaml run mode: {}. {}", next.short(), next.help()),
        );
    }

    fn exec(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(root) = Self::project(ide, app) else {
            ide.set_status(
                app,
                "Open an OCaml project (a folder with dune-project) first.",
            );
            return;
        };
        let initial = ocamllang::program_of(&root)
            .and_then(|p| {
                p.strip_prefix(root.join("_build").join("default"))
                    .ok()
                    .map(|r| format!("./{}", r.to_string_lossy().replace('\\', "/")))
            })
            .unwrap_or_else(|| "./bin/main.exe".into());
        let Some(text) = crate::designer::ide::code::input_dialog(
            app,
            "dune exec",
            "Target and arguments (for example ./bin/main.exe --help):",
            &initial,
        ) else {
            return;
        };
        let mut words = crate::lang::split_words(&text);
        if words.is_empty() {
            return;
        }
        words.insert(0, "exec".into());
        words.insert(1, "--no-print-directory".into());
        let args: Vec<&str> = words.iter().map(String::as_str).collect();
        self.run_dune(ide, app, "dune exec", &args);
    }

    /// A dune project that was never built is built once when its first `.ml` file opens: ocamllsp (through `dune
    /// ocaml-merlin`) cannot resolve the project's own libraries before that (`Unbound module X`).
    fn initial_build(&mut self, ide: &mut Ide, app: &mut App, file: &Path) {
        let Some((root, lang)) = crate::lang::find_project(file) else {
            return;
        };
        if lang.id() != ocamllang::ID
            || !root.join("dune-project").is_file()
            || root.join("_build").join("default").is_dir()
            || self.built.contains(&root)
            || ide.building
        {
            return;
        }
        self.built.push(root.clone());
        let Some(dune) = Self::tool(ide, &root, "dune") else {
            return;
        };
        let args = vec!["build".to_string()];
        let step = ocamllang::dune_step(&dune, &args, &root, "error");
        if ide.run_steps_in_messages(
            app,
            &root,
            "dune build (first build, for the language server)",
            &crate::workflow::command_line("dune", &args),
            vec![step],
        ) {
            self.initial_build = true;
            // Until the build ends, ocamllsp's errors are mostly `Unbound module` for the project's own
            // libraries: they are held back, and the restarted server reports the real ones.
            ide.hold_lsp_diagnostics(app, true);
            ide.set_status(
                app,
                "Building the project once for ocamllsp; problems are shown when the build ends.",
            );
        }
    }

    // ---- ocamllsp's custom requests ----

    /// Alt+O: `a.ml` <-> `a.mli` (`ocamllsp/switchImplIntf`).
    fn switch(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(path) = ide
            .active_path(app)
            .filter(|p| ocamllang::is_ocaml_source(p))
        else {
            ide.set_status(
                app,
                "Switch Between .ml and .mli: open an OCaml file first.",
            );
            return;
        };
        let (p1, p2) = (path.clone(), path.clone());
        let sent = ide.lsp_request_for(
            app,
            &path,
            move |c| {
                c.request_raw(
                    "ocamllsp/switchImplIntf",
                    serde_json::json!([crate::lsp::path_to_uri(&p1).to_string()]),
                )
            },
            reply(move |f, ide, app, r| {
                f.switched(
                    ide,
                    app,
                    &p2,
                    r.ok().and_then(|v| {
                        v.as_array()
                            .and_then(|a| a.first().and_then(|u| u.as_str().map(str::to_string)))
                    }),
                )
            }),
        );
        if !sent {
            // No ocamllsp: the neighbor with the usual name.
            self.switched(ide, app, &path, None);
        }
    }

    fn switched(&mut self, ide: &mut Ide, app: &mut App, from: &Path, uri: Option<String>) {
        let target = uri
            .and_then(|u| u.parse::<lsp_types::Uri>().ok())
            .and_then(|u| crate::lsp::uri_to_path(&u))
            .or_else(|| ocamllang::counterpart(from));
        match target {
            Some(t) if t.is_file() => {
                ide.open_file(app, &t, None);
            }
            Some(t) if t.extension().is_some_and(|e| e == "mli") => ide.set_status(
                app,
                format!(
                    "{} has no interface yet: Tools > OCaml > Generate .mli from .ml writes it.",
                    from.file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default()
                ),
            ),
            _ => ide.set_status(
                app,
                "Switch Between .ml and .mli: there is no matching file for this one.",
            ),
        }
    }

    /// `ocamllsp/inferIntf`: the signature of an implementation, written to its `.mli`.
    fn infer_intf(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(path) = ide
            .active_path(app)
            .filter(|p| p.extension().is_some_and(|e| e == "ml"))
        else {
            ide.set_status(app, "Generate .mli: open an .ml file first.");
            return;
        };
        let Some(mli) = ocamllang::counterpart(&path) else {
            return;
        };
        if mli.is_file() && std::fs::metadata(&mli).is_ok_and(|m| m.len() > 0) {
            let ok = app.message_dlg(
                "Generate .mli",
                &format!(
                    "{} exists. Replace it with the interface inferred from the code?",
                    mli.display()
                ),
                MsgDlgType::Confirmation,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
            );
            if ok != ModalResult::Yes {
                return;
            }
        }
        let p1 = path.clone();
        let sent = ide.lsp_request_for(
            app,
            &path,
            move |c| {
                c.request_raw(
                    "ocamllsp/inferIntf",
                    serde_json::json!([crate::lsp::path_to_uri(&p1).to_string()]),
                )
            },
            reply(move |_f, ide, app, r| match r {
                Ok(v) if v.is_string() => match std::fs::write(&mli, v.as_str().unwrap_or("")) {
                    Ok(()) => {
                        ide.open_file(app, &mli, None);
                        ide.set_status(app, format!("Wrote {}.", mli.display()));
                    }
                    Err(e) => {
                        ide.set_status(app, format!("Could not write {}: {e}", mli.display()))
                    }
                },
                Ok(_) => {
                    ide.set_status(app, "ocamllsp gave no interface (does the file compile?).")
                }
                Err(e) => ide.set_status(app, format!("Generate .mli: {e}")),
            }),
        );
        if !sent {
            ide.set_status(
                app,
                "Generate .mli needs ocamllsp running (Tools > OCaml > Install OCaml Tools).",
            );
        }
    }

    /// `ocamllsp/typeEnclosing`: the type of the selection (or the expression at the caret) at `verbosity`.
    fn show_type(&mut self, ide: &mut Ide, app: &mut App, delta: i32) {
        let (path, line, col, end, verbosity) = match (&self.last_type, delta) {
            (Some((p, l, c, e, v)), d)
                if d != 0 && ide.active_path(app).as_deref() == Some(p.as_path()) =>
            {
                (p.clone(), *l, *c, *e, (*v as i32 + d).max(0) as u32)
            }
            _ => {
                let Some((p, l, c, e)) = caret_json(ide, app) else {
                    ide.set_status(app, "Show Type: open an OCaml file first.");
                    return;
                };
                (p, l, c, e, 0)
            }
        };
        let at = at_json(line, col, end);
        let (p1, p2) = (path.clone(), path.clone());
        let sent = ide.lsp_request_for(
            app,
            &path,
            move |c| c.request_raw("ocamllsp/typeEnclosing", serde_json::json!({ "uri": crate::lsp::path_to_uri(&p1).to_string(), "at": at, "index": 0, "verbosity": verbosity })),
            reply(move |f, ide, app, r| match r {
                Ok(v) => {
                    let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or("").to_string();
                    if ty.is_empty() {
                        ide.set_status(app, "Show Type: no type here.");
                        return;
                    }
                    f.last_type = Some((p2, line, col, end, verbosity));
                    let one_line = ty.split_whitespace().collect::<Vec<_>>().join(" ");
                    ide.add_output(app, format!("type: {ty}"));
                    ide.set_status(app, format!("{one_line}{}", if verbosity > 0 { format!("   (detail {verbosity}: Show Type, Less Detail goes back)") } else { String::new() }));
                }
                Err(e) => ide.set_status(app, format!("Show Type: {e}")),
            }),
        );
        if !sent {
            ide.set_status(
                app,
                "Show Type needs ocamllsp running (Tools > OCaml > Install OCaml Tools).",
            );
        }
    }

    /// `ocamllsp/jumpToTypedHole`: the next or previous `_` of a typed hole.
    fn hole(&mut self, ide: &mut Ide, app: &mut App, next: bool) {
        let Some((path, line, col, _)) = caret_json(ide, app) else {
            ide.set_status(app, "Typed holes: open an OCaml file first.");
            return;
        };
        let (p1, p2) = (path.clone(), path.clone());
        let sent = ide.lsp_request_for(
            app,
            &path,
            move |c| c.request_raw("ocamllsp/jumpToTypedHole", serde_json::json!({ "uri": crate::lsp::path_to_uri(&p1).to_string(), "position": { "line": line, "character": col }, "direction": if next { "next" } else { "prev" } })),
            reply(move |_f, ide, app, r| {
                let at = r.ok().and_then(|v| Some((v.get("start")?.get("line")?.as_u64()? as usize, v.get("start")?.get("character")?.as_u64()? as usize)));
                match at {
                    Some((l, c)) => {
                        ide.open_file(app, &p2, Some(ccl::extra::TextPos { line: l, col: c }));
                    }
                    None => ide.set_status(app, if next { "No typed hole after the caret." } else { "No typed hole before the caret." }),
                }
            }),
        );
        if !sent {
            ide.set_status(
                app,
                "Typed holes need ocamllsp running (Tools > OCaml > Install OCaml Tools).",
            );
        }
    }

    // ---- files and tools ----

    fn create_ocamlformat(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(root) = Self::project(ide, app).or_else(|| ide.project_root.clone()) else {
            ide.set_status(app, "Open a project first.");
            return;
        };
        let file = root.join(".ocamlformat");
        let Some(profile) = crate::designer::ide::code::input_dialog(
            app,
            "Create .ocamlformat",
            &format!("Profile ({}):", ocamllang::FORMAT_PROFILES.join(", ")),
            "default",
        ) else {
            return;
        };
        let profile = ocamllang::FORMAT_PROFILES
            .iter()
            .find(|p| p.eq_ignore_ascii_case(profile.trim()))
            .copied()
            .unwrap_or("default");
        if file.exists() {
            let ok = app.message_dlg(
                "Create .ocamlformat",
                &format!("{} exists. Replace it?", file.display()),
                MsgDlgType::Confirmation,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
            );
            if ok != ModalResult::Yes {
                return;
            }
        }
        let version = Self::tool(ide, &root, "ocamlformat")
            .and_then(|f| crate::lang::program_version(&f, &["--version"]));
        match std::fs::write(
            &file,
            ocamllang::ocamlformat_text(profile, version.as_deref()),
        ) {
            Ok(()) => {
                ide.open_file(app, &file, None);
                ide.set_status(
                    app,
                    format!(
                        "Wrote {}: Format Document (Shift+Alt+F) uses ocamlformat with it.",
                        file.display()
                    ),
                );
            }
            Err(e) => ide.set_status(app, format!("Could not write .ocamlformat: {e}")),
        }
    }

    fn opam_deps(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(root) = Self::project(ide, app) else {
            ide.set_status(app, "Open an OCaml project first.");
            return;
        };
        let Some(opam) = ocamllang::find_opam("") else {
            ide.set_status(
                app,
                "opam was not found: Tools > OCaml > Install OCaml Toolchain installs it.",
            );
            return;
        };
        let args: Vec<String> = ["install", ".", "--deps-only", "--with-test", "-y"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let step = BuildStep::Run {
            program: opam,
            args: args.clone(),
            dir: root.clone(),
            env: ocamllang::tool_env(&root),
            read: Box::new(|_, l| crate::designer::build::LineKind::Status(l.to_string())),
            on_line: None,
        };
        ide.run_steps_in_messages(
            app,
            &root,
            "opam install --deps-only",
            &crate::workflow::command_line("opam", &args),
            vec![step],
        );
    }

    fn show_env(&mut self, ide: &mut Ide, app: &mut App) {
        let root = Self::project(ide, app)
            .or_else(|| ide.project_root.clone())
            .unwrap_or_default();
        let env = ocamllang::opam_env(&root);
        if env.is_empty() {
            ide.add_output(app, "opam gave no environment: opam is not installed, or it has no switch (opam switch create default ocaml-base-compiler).".to_string());
        }
        for (k, v) in env {
            ide.add_output(app, format!("{k}={v}"));
        }
        for t in [
            "opam",
            "dune",
            "ocamlfind",
            "ocamlopt",
            "ocamllsp",
            "ocamlformat",
            "ocamlmerlin",
            "utop",
            "odoc",
            "menhir",
        ] {
            let found = if t == "opam" {
                ocamllang::find_opam("")
            } else {
                ocamllang::find_tool(t, &root, "")
            };
            ide.add_output(
                app,
                format!(
                    "{t}: {}",
                    found.map_or("not found".to_string(), |p| p.display().to_string())
                ),
            );
        }
        if let Some(v) = ocamllang::ocaml_version(&root) {
            ide.add_output(app, format!("OCaml {v}"));
        }
    }

    fn show_log(&mut self, ide: &mut Ide, app: &mut App) {
        let log = forge_core::lsp::newest_log("ocamllsp");
        if let Some(log) = log.filter(|l| l.is_file()) {
            ide.open_file(app, &log, None);
        } else {
            ide.set_status(
                app,
                "There is no ocamllsp log yet: it is written while the language server runs.",
            );
        }
    }

    /// F9 / Ctrl+F9 on an `.ml` file outside a dune project: `ocamlfind ocamlopt`, then the program runs.
    fn run_file(&mut self, ide: &mut Ide, app: &mut App) -> bool {
        let Some(file) = ide
            .active_path(app)
            .filter(|p| p.extension().is_some_and(|e| e == "ml"))
        else {
            return false;
        };
        if crate::lang::find_project(&file)
            .is_some_and(|(_, l)| l.id() == ocamllang::ID && ocamllang::is_dune_project(&file))
            || ide
                .project_root
                .as_deref()
                .and_then(crate::lang::of_project)
                .is_some()
        {
            return false;
        }
        let dir = file.parent().map(Path::to_path_buf).unwrap_or_default();
        let Some(ocamlfind) = Self::tool(ide, &dir, "ocamlfind") else {
            ide.set_status(
                app,
                crate::lang::Toolchain::install_hint(&ocamllang::OcamlToolchain),
            );
            return true;
        };
        let stem = file
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "main".into());
        let out_dir = forge_core::tempdirs::private_subdir("ocaml");
        let mode = ocamllang::settings().run_mode;
        if mode != RunMode::Native {
            let text = std::fs::read_to_string(&file).unwrap_or_default();
            let tools = modes::Tools::find(&dir, Path::new("dune"));
            if let Some(steps) = modes::file_steps(
                &file,
                mode,
                &ocamllang::packages_comment(&text),
                &out_dir,
                &tools,
            ) {
                ide.run_steps_in_messages(
                    app,
                    &dir,
                    &format!("ocaml ({} mode)", mode.short()),
                    &format!("ocaml {}", file.display()),
                    steps,
                );
                return true;
            }
        }
        let out = out_dir.join(format!("{stem}{}", std::env::consts::EXE_SUFFIX));
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let args: Vec<String> =
            ocamllang::single_file_args(&file, &out, &ocamllang::packages_comment(&text))
                .into_iter()
                .skip(1)
                .collect();
        let (o2, dir2) = (out_dir.clone(), dir.clone());
        let steps = vec![
            BuildStep::Work {
                status: format!("Building {} with ocamlfind ocamlopt", file.display()),
                work: Box::new(move || {
                    std::fs::create_dir_all(&o2)
                        .map_err(|e| format!("cannot create {}: {e}", o2.display()))
                }),
            },
            ocamllang::dune_step(&ocamlfind, &args, &dir, "error"),
            BuildStep::Run {
                program: out.clone(),
                args: Vec::new(),
                dir: dir2,
                env: Vec::new(),
                read: Box::new(|_, l| crate::designer::build::LineKind::Status(l.to_string())),
                on_line: None,
            },
        ];
        ide.run_steps_in_messages(
            app,
            &dir,
            "ocamlfind ocamlopt",
            &crate::workflow::command_line("ocamlfind", &args),
            steps,
        );
        true
    }
}

impl IdeFeature for OcamlFeature {
    fn id(&self) -> &'static str {
        "ocaml"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn options_pages(&self) -> Vec<Box<dyn OptionsPage>> {
        vec![Box::new(OcamlOptions::default())]
    }

    fn setup(&mut self, ide: &mut Ide, _app: &mut App) {
        self.sync(ide);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            SWITCH => self.switch(ide, app),
            INFER_INTF => self.infer_intf(ide, app),
            TYPE => self.show_type(ide, app, 0),
            TYPE_MORE => self.show_type(ide, app, 1),
            TYPE_LESS => self.show_type(ide, app, -1),
            NEXT_HOLE => self.hole(ide, app, true),
            PREV_HOLE => self.hole(ide, app, false),
            BUILD => self.run_dune(ide, app, "dune build", &["build"]),
            BUILD_ALL => self.run_dune(ide, app, "dune build @all", &["build", "@all"]),
            TEST => self.run_dune(
                ide,
                app,
                "dune test",
                &["test", "--force", "--display=short"],
            ),
            WATCH => self.run_dune(
                ide,
                app,
                "dune test --watch",
                &["test", "--watch", "--display=short"],
            ),
            CLEAN => self.run_dune(ide, app, "dune clean", &["clean"]),
            PROMOTE => self.run_dune(ide, app, "dune promote", &["promote"]),
            FMT => self.run_dune(ide, app, "dune fmt", &["fmt"]),
            EXEC => self.exec(ide, app),
            RUN_MODE => self.cycle_run_mode(ide, app),
            OCAMLFORMAT => self.create_ocamlformat(ide, app),
            DEPS => self.opam_deps(ide, app),
            ENV => self.show_env(ide, app),
            RESTART => ide.execute(app, IdeCommand::RestartLanguageServer),
            LOG => self.show_log(ide, app),
            INSTALL => {
                ide.install_language_part(
                    app,
                    ocamllang::ID,
                    crate::lang::install::Part::Toolchain,
                    "OCaml needs opam, a switch with the compiler, and dune.",
                    None,
                    None,
                );
            }
            INSTALL_TOOLS => {
                self.installing = true;
                ide.install_language_part(
                    app,
                    ocamllang::ID,
                    crate::lang::install::Part::Server,
                    "ocamllsp gives OCaml its IntelliSense; ocamlformat formats it.",
                    None,
                    None,
                );
            }
            _ => {}
        }
    }

    fn claim_command(&mut self, ide: &mut Ide, app: &mut App, cmd: IdeCommand) -> bool {
        match cmd {
            IdeCommand::RunApp | IdeCommand::Compile => self.run_file(ide, app),
            _ => false,
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::SettingsChanged | IdeEvent::SettingsFileAttached => {
                if self.sync(ide)
                    && ide
                        .project_root
                        .as_deref()
                        .and_then(crate::lang::of_project)
                        .is_some_and(|l| l.id() == ocamllang::ID)
                {
                    ide.execute(app, IdeCommand::RestartLanguageServer);
                }
            }
            // ocamllsp's lenses carry the type as their title and no command: clicking writes it into the interface.
            IdeEvent::LensClicked { path, line, title } => {
                let signature = *title;
                let text = ide
                    .editor_of(path)
                    .map(|e| app[e].line_text(*line))
                    .unwrap_or_default();
                let Some(name) = ocamllang::let_name(&text) else {
                    ide.set_status(
                        app,
                        format!("{signature}: the name of this value was not found on its line."),
                    );
                    return;
                };
                let Some(mli) = ocamllang::counterpart(path) else {
                    return;
                };
                let current = std::fs::read_to_string(&mli).unwrap_or_default();
                if ocamllang::mli_declares(&current, &name) {
                    ide.open_file(app, &mli, None);
                    ide.set_status(app, format!("{} already declares {name}.", mli.display()));
                    return;
                }
                let mut next = current;
                if !next.is_empty() && !next.ends_with('\n') {
                    next.push('\n');
                }
                next.push_str(&format!("\nval {name} : {signature}\n"));
                // A form unit's `let create = Unit1_form.create` is what main.ml calls: an interface must keep exporting it.
                let unit = std::fs::read_to_string(path).unwrap_or_default();
                if let Some(form) = unit.lines().find_map(|l| {
                    l.strip_prefix("let create = ")
                        .and_then(|r| r.trim().strip_suffix(".create"))
                        .filter(|m| m.ends_with("_form"))
                }) && !ocamllang::mli_declares(&next, "create")
                {
                    next.push_str(&format!("\nval create : Ccl.App.t -> {form}.t\n"));
                }
                match std::fs::write(&mli, next) {
                    Ok(()) => {
                        ide.open_file(app, &mli, None);
                        ide.set_status(
                            app,
                            format!("Added val {name} : {signature} to {}.", mli.display()),
                        );
                    }
                    Err(e) => {
                        ide.set_status(app, format!("Could not write {}: {e}", mli.display()))
                    }
                }
            }
            IdeEvent::FileOpened { path, .. } if ocamllang::is_ocaml_source(path) => {
                self.initial_build(ide, app, path)
            }
            IdeEvent::BuildFinished { success } => {
                let installed = std::mem::take(&mut self.installing) && *success;
                let first_build = std::mem::take(&mut self.initial_build);
                if first_build {
                    ide.hold_lsp_diagnostics(app, false);
                }
                if installed || first_build {
                    ide.execute(app, IdeCommand::RestartLanguageServer);
                }
            }
            _ => {}
        }
    }
}
