//! Haskell in the IDE (the language itself: `crate::lang::haskell`):
//!
//! * Tools > Options > Haskell: the formatter HLS uses (ormolu, fourmolu, stylish-haskell), the cabal
//!   file formatter, how many completions, whether the whole project is checked, hlint and the
//!   evaluate-in-comments (`-- >>> expr`) plugin, the type-signature lenses, and extra arguments
//!   of `cabal build` / `cabal test`.  They configure HLS (`workspace/configuration`, section
//!   `haskell`) and restart it when they change;
//! * Tools > Haskell: Build All, Run Tests, Update the Package List, Start GHCi (cabal repl), Hoogle
//!   Search, Show the HLS Log, Restart HLS, Install the Haskell Toolchain and the Editor Tools (hlint,
//!   ormolu, hoogle, haskell-debug-adapter);
//! * F9 / Ctrl+F9 on a `.hs` file outside a package compile it with `ghc` and run it;
//! * Run mode (Options > Haskell > Run, or Tools > Haskell > Cycle the Run Mode): Auto (default), Native, Bytecode or
//!   Interpreted, for quick tests ([`crate::lang::haskell_modes`]); the loose-file F9 and the package build honor it.
//!   A CCL form program runs in a GHCi session kept per project ([`crate::lang::haskell_session`]): its `main` is
//!   started here, and the sessions end when the project closes.
//!
//! Compile, Run and the Test Explorer need nothing here: they are the language's.

use std::path::{Path, PathBuf};

use super::*;
use crate::designer::build::{BuildStep, LineKind};
use crate::lang::haskell as hs;
use crate::lang::haskell::HaskellSettings;
use crate::lang::haskell_modes::{self as modes, RunMode};
use ccl::stdctrls::CheckBox;

pub const BUILD_ALL: &str = "Haskell.BuildAll";
pub const TEST_ALL: &str = "Haskell.TestAll";
pub const BENCH: &str = "Haskell.Bench";
pub const UPDATE: &str = "Haskell.Update";
pub const REPL: &str = "Haskell.Repl";
pub const HOOGLE: &str = "Haskell.Hoogle";
pub const LOG: &str = "Haskell.ShowLog";
pub const RESTART: &str = "Haskell.RestartServer";
pub const TOOLCHAIN: &str = "Haskell.InstallToolchain";
pub const TOOLS: &str = "Haskell.InstallTools";
pub const RUN_MODE: &str = "Haskell.CycleRunMode";

const M: &str = "&Tools/&Haskell";

const COMMANDS: &[CommandSpec] = &[
    CommandSpec::new(BUILD_ALL, "Haskell: &Build All (cabal build all)")
        .menu(M)
        .group(1),
    CommandSpec::new(TEST_ALL, "Haskell: Run &Tests (cabal test)")
        .menu(M)
        .group(1),
    CommandSpec::new(BENCH, "Haskell: Run Benchmar&ks (cabal bench)")
        .menu(M)
        .group(1),
    CommandSpec::new(UPDATE, "Haskell: &Update the Package List (cabal update)")
        .menu(M)
        .group(2),
    CommandSpec::new(REPL, "Haskell: Start &GHCi (cabal repl)")
        .menu(M)
        .group(2),
    CommandSpec::new(
        RUN_MODE,
        "Haskell: Cycle the Run &Mode (Native, Bytecode, Interpreted)",
    )
    .menu(M)
    .group(2),
    CommandSpec::new(HOOGLE, "Haskell: &Hoogle Search...")
        .menu(M)
        .group(3),
    CommandSpec::new(LOG, "Haskell: Show HLS &Log")
        .menu(M)
        .group(3),
    CommandSpec::new(RESTART, "Haskell: &Restart Language Server")
        .menu(M)
        .group(3),
    CommandSpec::new(TOOLCHAIN, "Haskell: Install the Haskell Tool&chain (ghcup)")
        .menu(M)
        .group(4),
    CommandSpec::new(
        TOOLS,
        "Haskell: Install &Editor Tools (hlint, ormolu, hoogle)",
    )
    .menu(M)
    .group(4),
];

// ---- settings ---------------------------------------------------------------------

const FORMATTERS: [(&str, &str); 5] = [
    ("", "HLS' default (ormolu)"),
    ("ormolu", "ormolu"),
    ("fourmolu", "fourmolu"),
    ("stylish-haskell", "stylish-haskell"),
    ("none", "None (formatting off)"),
];
const CABAL_FORMATTERS: [(&str, &str); 3] = [
    ("", "HLS' default"),
    ("cabal-gild", "cabal-gild"),
    ("cabal-fmt", "cabal-fmt"),
];
const LENS: [(&str, &str); 3] = [
    ("always", "Every top-level binding without a signature"),
    ("exported", "Exported bindings only"),
    ("diagnostics", "Only when a warning asks for it"),
];
/// A setting's key and the field it sets.
type SettingKey = (&'static str, fn(&mut HaskellSettings) -> &mut String);
const KEYS: &[SettingKey] = &[
    ("haskell.build_args", |s| &mut s.build_args),
    ("haskell.test_args", |s| &mut s.test_args),
];
const SET_CHECK: &str = "haskell.check_project";
const SET_HLINT: &str = "haskell.hlint";
const SET_EVAL: &str = "haskell.eval";
const SET_MAX: &str = "haskell.max_completions";
const SET_RUN_MODE: &str = "haskell.run_mode";

/// The Haskell settings in the IDE's feature settings.
pub fn settings_of(values: &FeatureSettings) -> HaskellSettings {
    let mut s = HaskellSettings::default();
    for (key, field) in KEYS {
        *field(&mut s) = values.get(key).unwrap_or("").to_string();
    }
    s.formatter = values.get("haskell.formatter").unwrap_or("").to_string();
    s.cabal_formatter = values
        .get("haskell.cabal_formatter")
        .unwrap_or("")
        .to_string();
    s.type_lens = values
        .get("haskell.type_lens")
        .filter(|v| !v.is_empty())
        .unwrap_or("always")
        .to_string();
    s.check_project = values.get_bool(SET_CHECK, true);
    s.hlint = values.get_bool(SET_HLINT, true);
    s.eval = values.get_bool(SET_EVAL, true);
    s.run_mode = RunMode::parse(values.get(SET_RUN_MODE).unwrap_or(""));
    s.max_completions = values
        .get(SET_MAX)
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(40);
    s
}

#[derive(Default)]
pub struct HaskellOptions {
    edits: Vec<(&'static str, Handle<Edit>)>,
    formatter: Option<Handle<ComboBox>>,
    cabal_formatter: Option<Handle<ComboBox>>,
    lens: Option<Handle<ComboBox>>,
    max: Option<Handle<Edit>>,
    run_mode: Option<Handle<ComboBox>>,
    checks: Vec<(&'static str, Handle<CheckBox>, bool)>,
}

impl OptionsPage for HaskellOptions {
    fn caption(&self) -> &str {
        "Haskell"
    }

    fn build(&mut self, app: &mut App, page: &mut OptionsPageBuilder, values: &FeatureSettings) {
        let get = |k: &str| values.get(k).unwrap_or("").to_string();
        let at = |list: &[(&str, &str)], k: &str| {
            list.iter().position(|(v, _)| *v == k).unwrap_or(0) as i32
        };
        page.text(app, "These configure haskell-language-server (the haskell section of its settings) and the cabal commands the IDE starts. The paths of ghc and the language server are on the Languages page. Changes restart the language server.");
        page.group(app, "Formatting");
        self.formatter = Some(page.combo(
            app,
            "&Formatter:",
            FORMATTERS.iter().map(|(_, l)| l.to_string()).collect(),
            at(&FORMATTERS, &get("haskell.formatter")),
            Width::Fixed(320),
        ));
        self.cabal_formatter = Some(
            page.combo(
                app,
                "&Cabal file formatter:",
                CABAL_FORMATTERS
                    .iter()
                    .map(|(_, l)| l.to_string())
                    .collect(),
                at(&CABAL_FORMATTERS, &get("haskell.cabal_formatter")),
                Width::Fixed(320),
            ),
        );
        page.note(app, "HLS formats with the formatter you pick when it is built into it (ormolu, fourmolu, stylish-haskell are in the official binaries). Format on save is on the Editor page.");
        page.group(app, "Language server");
        let max = page.edit(
            app,
            "Ma&ximum completions:",
            values.get(SET_MAX).unwrap_or(""),
            Width::Fixed(120),
        );
        app[max].set_text_hint("40");
        self.max = Some(max);
        self.lens = Some(page.combo(
            app,
            "Type signature &lenses:",
            LENS.iter().map(|(_, l)| l.to_string()).collect(),
            at(&LENS, &get("haskell.type_lens")),
            Width::Fixed(420),
        ));
        for (key, label, default) in [
            (
                SET_CHECK,
                "Check the &whole project, not only the open files",
                true,
            ),
            (SET_HLINT, "Show &hlint suggestions", true),
            (
                SET_EVAL,
                "&Evaluate expressions in comments (-- >>> expr)",
                true,
            ),
        ] {
            let c = page.check(app, label, values.get_bool(key, default));
            self.checks.push((key, c, default));
        }
        page.group(app, "Run");
        let cur = RunMode::parse(values.get(SET_RUN_MODE).unwrap_or(""));
        self.run_mode = Some(page.combo(
            app,
            "Run &mode (F9, Run):",
            RunMode::ALL.iter().map(|m| m.label().to_string()).collect(),
            RunMode::ALL.iter().position(|m| *m == cur).unwrap_or(0) as i32,
            Width::Fixed(520),
        ));
        page.note(app, "Native (the default) compiles with GHC. Bytecode loads the program into GHC's bytecode interpreter in the build step (errors appear in Problems) and runs it there; Interpreted skips the build and runs from the sources with runghc, or cabal repl for a package (arguments reach a cabal package through RS_ARGS, split at spaces). Both skip native compilation and linking, for quick tests.");
        page.note(app, modes::MODES_NOTE);
        page.group(app, "Build");
        for (key, label, hint) in [
            (
                "haskell.build_args",
                "Extra cabal &build arguments:",
                "for example --ghc-options=-Wall",
            ),
            (
                "haskell.test_args",
                "Extra cabal t&est arguments:",
                "for example --test-show-details=streaming",
            ),
        ] {
            let e = page.edit(app, label, &get(key), Width::Fill);
            app[e].set_text_hint(hint);
            self.edits.push((key, e));
        }
    }

    fn apply(&mut self, app: &App, values: &mut FeatureSettings) {
        for (key, e) in &self.edits {
            values.set(key, app[*e].text().trim());
        }
        for (key, c, list) in [
            ("haskell.formatter", self.formatter, &FORMATTERS[..]),
            (
                "haskell.cabal_formatter",
                self.cabal_formatter,
                &CABAL_FORMATTERS[..],
            ),
            ("haskell.type_lens", self.lens, &LENS[..]),
        ] {
            if let Some(c) = c {
                let v = list
                    .get(app[c].item_index().max(0) as usize)
                    .map_or("", |(v, _)| *v);
                values.set(
                    key,
                    if key == "haskell.type_lens" && v == "always" {
                        ""
                    } else {
                        v
                    },
                );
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
        if let Some(m) = self.max {
            values.set(SET_MAX, app[m].text().trim());
        }
        for (key, c, default) in &self.checks {
            let on = app[*c].checked();
            values.set(
                key,
                if on == *default {
                    ""
                } else if on {
                    "true"
                } else {
                    "false"
                },
            );
        }
        hs::set_settings(settings_of(values));
    }
}

// ---- the feature -------------------------------------------------------------------

#[derive(Default)]
pub struct HaskellFeature {
    /// Editor tools are being installed: HLS restarts when that ends.
    installing: bool,
}

impl HaskellFeature {
    fn sync(&mut self, ide: &Ide) -> bool {
        let new = settings_of(&ide.settings.features);
        // The run mode does not configure HLS: changing it must not restart the server.
        let changed = hs::HaskellSettings {
            run_mode: new.run_mode,
            ..hs::settings()
        } != new;
        hs::set_settings(new);
        changed
    }

    /// The project folder to act on: the open project when it is Haskell, else the one above the active file.
    fn project(ide: &Ide, app: &App) -> Option<PathBuf> {
        let open = ide
            .project_root
            .clone()
            .filter(|r| crate::lang::of_project(r).is_some_and(|l| l.id() == "haskell"));
        open.or_else(|| {
            ide.active_path(app)
                .and_then(|p| crate::lang::find_project(&p))
                .filter(|(_, l)| l.id() == "haskell")
                .map(|(d, _)| d)
        })
    }

    fn run_tool(&mut self, ide: &mut Ide, app: &mut App, what: &str, tool: &str, args: &[&str]) {
        let Some(root) = Self::project(ide, app) else {
            ide.set_status(app, "Open a Haskell package (a folder with a .cabal file, cabal.project or stack.yaml) first.");
            return;
        };
        let configured = ide.settings.tool_paths("haskell").toolchain;
        let Some(program) = hs::find_tool(tool, if tool == "ghc" { &configured } else { "" })
        else {
            ide.set_status(
                app,
                format!(
                    "{tool} was not found. {}",
                    crate::lang::Toolchain::install_hint(&hs::Ghc)
                ),
            );
            return;
        };
        let mut args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        args.extend(hs::split_words(&if what.contains("test") {
            hs::settings().test_args
        } else {
            hs::settings().build_args
        }));
        let step = hs::ghc_step(&program, &args, &root);
        ide.run_steps_in_messages(
            app,
            &root,
            what,
            &crate::workflow::command_line(tool, &args),
            vec![step],
        );
    }

    /// The build tool of the project: `stack` for a Stack project, else `cabal`.
    fn tool_of(ide: &Ide, app: &App) -> &'static str {
        match Self::project(ide, app).map(|r| hs::build_tool(&r)) {
            Some(hs::BuildTool::Stack) => "stack",
            _ => "cabal",
        }
    }

    fn hoogle(&mut self, ide: &mut Ide, app: &mut App) {
        let query = ide
            .active_editor(app)
            .map(|e| app[e].selected_text())
            .filter(|t| !t.is_empty() && !t.contains('\n'))
            .unwrap_or_default();
        let Some(q) = crate::designer::ide::code::input_dialog(
            app,
            "Hoogle Search",
            "Search Haskell functions by name or type (map, a -> b, Maybe a -> Bool):",
            &query,
        ) else {
            return;
        };
        let q = q.trim().to_string();
        if q.is_empty() {
            return;
        }
        match hs::find_tool("hoogle", "") {
            Some(hoogle) => {
                let dir = Self::project(ide, app)
                    .or_else(crate::lang::home_dir)
                    .unwrap_or_else(std::env::temp_dir);
                let args = vec!["search".to_string(), "--count=40".into(), q.clone()];
                let step = BuildStep::Run {
                    program: hoogle,
                    args: args.clone(),
                    dir: dir.clone(),
                    env: hs::tool_env(),
                    read: Box::new(|_, l| LineKind::Status(l.to_string())),
                    on_line: None,
                };
                ide.run_steps_in_messages(
                    app,
                    &dir,
                    "Hoogle",
                    &crate::workflow::command_line("hoogle", &args),
                    vec![step],
                );
            }
            None => {
                let url = format!(
                    "https://hoogle.haskell.org/?hoogle={}",
                    q.replace('%', "%25")
                        .replace(' ', "%20")
                        .replace('&', "%26")
                        .replace('+', "%2B")
                        .replace('#', "%23")
                );
                if ccl::utils::open_url(&url) {
                    ide.set_status(app, "Hoogle opened in the browser. Tools > Haskell > Install Editor Tools installs the hoogle program to search here (hoogle generate downloads its database first).");
                } else {
                    ide.set_status(app, format!("Could not open {url}"));
                }
            }
        }
    }

    fn show_log(&mut self, ide: &mut Ide, app: &mut App) {
        let log = hs::hls_log_path();
        if log.is_file() {
            ide.open_file(app, &log, None);
        } else {
            ide.set_status(app, format!("The HLS log {} does not exist yet: it is written once the language server has started (open a Haskell file).", log.display()));
        }
    }

    /// Tools > Haskell > Cycle the Run Mode: Native, Bytecode, Interpreted.
    fn cycle_run_mode(&mut self, ide: &mut Ide, app: &mut App) {
        let next = RunMode::parse(ide.feature_setting(SET_RUN_MODE).unwrap_or("")).next();
        ide.set_feature_setting(app, SET_RUN_MODE, next.key());
        self.sync(ide);
        ide.set_status(
            app,
            format!("Haskell run mode: {}. {}", next.short(), next.help()),
        );
    }

    fn repl(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(root) = Self::project(ide, app) else {
            ide.set_status(app, "Open a Haskell package first.");
            return;
        };
        let (tool, args) = if Self::tool_of(ide, app) == "stack" {
            ("stack", vec!["ghci".to_string()])
        } else {
            ("cabal", vec!["repl".to_string()])
        };
        let Some(program) = hs::find_tool(tool, "") else {
            ide.set_status(app, crate::lang::Toolchain::install_hint(&hs::Ghc));
            return;
        };
        ide.with_feature::<super::terminal::TerminalFeature, _>(app, |t, ide, app| {
            t.run_program(ide, app, "GHCi", &program, args, (&root, &hs::tool_env()))
        });
    }

    fn install_tools(&mut self, ide: &mut Ide, app: &mut App) {
        if hs::find_tool("cabal", "").is_none() {
            ide.set_status(app, crate::lang::Toolchain::install_hint(&hs::Ghc));
            return;
        }
        let dir = crate::lang::home_dir().unwrap_or_else(std::env::temp_dir);
        let cabal = hs::find_tool("cabal", "").unwrap_or_else(|| PathBuf::from("cabal"));
        let steps: Vec<BuildStep> = ["hlint", "ormolu", "hoogle"]
            .iter()
            .map(|p| {
                hs::ghc_step(
                    &cabal,
                    &[
                        "install".to_string(),
                        "--overwrite-policy=always".into(),
                        p.to_string(),
                    ],
                    &dir,
                )
            })
            .collect();
        if ide.run_steps_in_messages(
            app,
            &dir,
            "Install Haskell tools",
            "cabal install hlint ormolu hoogle",
            steps,
        ) {
            self.installing = true;
        }
    }

    /// F9 / Ctrl+F9 on a `.hs` file with no package around it: compile with ghc and run.
    fn run_file(&mut self, ide: &mut Ide, app: &mut App) -> bool {
        let Some(file) = ide
            .active_path(app)
            .filter(|p| p.extension().is_some_and(|e| e == "hs"))
        else {
            return false;
        };
        if crate::lang::find_project(&file).is_some_and(|(_, l)| l.id() == "haskell")
            || ide
                .project_root
                .as_deref()
                .and_then(crate::lang::of_project)
                .is_some()
        {
            return false;
        }
        let Some(ghc) = hs::find_ghc(&ide.settings.tool_paths("haskell").toolchain) else {
            ide.set_status(app, crate::lang::Toolchain::install_hint(&hs::Ghc));
            return true;
        };
        let dir = file.parent().map(Path::to_path_buf).unwrap_or_default();
        let mode = hs::settings().run_mode;
        if mode != RunMode::Native
            && let Some(steps) = modes::file_steps(&file, mode, &modes::Tools::find(&ghc))
        {
            let line =
                crate::workflow::command_line("runghc", &[file.to_string_lossy().to_string()]);
            ide.run_steps_in_messages(
                app,
                &dir,
                &format!("runghc ({} mode)", mode.short()),
                &line,
                steps,
            );
            return true;
        }
        let stem = file
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "main".into());
        let cache = dir.join(".forge").join("ghc");
        // ghc makes its -outputdir but stops when the folder of -o does not exist.
        if let Err(e) = std::fs::create_dir_all(&cache) {
            ide.set_status(app, format!("Could not create {}: {e}", cache.display()));
            return true;
        }
        let out = cache.join(format!("{stem}{}", std::env::consts::EXE_SUFFIX));
        let mut args = hs::ghc_args(&file, &out, &dir, false);
        args[2] = cache.join("o").to_string_lossy().to_string();
        let compile = hs::ghc_step(&ghc, &args, &dir);
        let run = BuildStep::Run {
            program: out.clone(),
            args: Vec::new(),
            dir: dir.clone(),
            env: Vec::new(),
            read: Box::new(|_, l| LineKind::Status(l.to_string())),
            on_line: None,
        };
        ide.run_steps_in_messages(
            app,
            &dir,
            "ghc",
            &crate::workflow::command_line("ghc", &args),
            vec![compile, run],
        );
        true
    }
}

impl IdeFeature for HaskellFeature {
    fn id(&self) -> &'static str {
        "haskell"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn options_pages(&self) -> Vec<Box<dyn OptionsPage>> {
        vec![Box::new(HaskellOptions::default())]
    }

    fn setup(&mut self, ide: &mut Ide, _app: &mut App) {
        self.sync(ide);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        let tool = Self::tool_of(ide, app);
        match cmd {
            BUILD_ALL => self.run_tool(
                ide,
                app,
                "build all",
                tool,
                if tool == "stack" {
                    &["build"]
                } else {
                    &["build", "all"]
                },
            ),
            TEST_ALL => self.run_tool(
                ide,
                app,
                "tests",
                tool,
                if tool == "stack" {
                    &["test"]
                } else {
                    &["test", "all", "--test-show-details=direct"]
                },
            ),
            BENCH => self.run_tool(
                ide,
                app,
                "benchmarks",
                tool,
                if tool == "stack" {
                    &["bench"]
                } else {
                    &["bench", "all"]
                },
            ),
            UPDATE => self.run_tool(ide, app, "cabal update", "cabal", &["update"]),
            REPL => self.repl(ide, app),
            RUN_MODE => self.cycle_run_mode(ide, app),
            HOOGLE => self.hoogle(ide, app),
            LOG => self.show_log(ide, app),
            RESTART => ide.execute(app, IdeCommand::RestartLanguageServer),
            TOOLCHAIN => {
                ide.install_language_part(
                    app,
                    "haskell",
                    crate::lang::install::Part::Toolchain,
                    "",
                    None,
                    None,
                );
            }
            TOOLS => self.install_tools(ide, app),
            _ => {}
        }
    }

    fn claim_command(&mut self, ide: &mut Ide, app: &mut App, cmd: IdeCommand) -> bool {
        match cmd {
            IdeCommand::RunApp | IdeCommand::Compile => self.run_file(ide, app),
            _ => false,
        }
    }

    /// A form program built for the GHCi session (`bin/<name>.ghci-session`): its `main` runs there, with its output in
    /// the Output pane; Stop closes its windows and keeps the session.
    fn start_program(&mut self, ide: &mut Ide, app: &mut App, dir: &Path, exe: &Path) -> bool {
        if !crate::lang::haskell_session::is_marker(exe) {
            return false;
        }
        let name = exe
            .file_stem()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if let Some(lb) = ide.output {
            app[lb].items_mut().clear();
        }
        ide.add_output(
            app,
            format!("Running {name} in GHCi (bytecode, {})", dir.display()),
        );
        ide.show_bottom_page(app, ide.output_page);
        let args = crate::designer::ide::split_args(&ide.settings.run_parameters);
        let (sender, me) = (app.sender(), ide.me());
        ide.run_job = Some(crate::lang::haskell_session::start_run(
            dir,
            &args,
            move |ev| {
                sender.queue(move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.run_event(app, ev));
                });
            },
        ));
        ide.set_status(app, format!("Running {name} in GHCi. Ctrl+F2 stops it; F9 after an edit reloads and runs it again."));
        true
    }

    /// The project's GHCi sessions end with it (no `cabal repl` is left running).
    fn project_closed(&mut self, _ide: &mut Ide, _app: &mut App, change: ProjectChange) {
        if change == ProjectChange::Switched {
            crate::lang::haskell_session::end_all();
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
                        .is_some_and(|l| l.id() == "haskell")
                {
                    ide.execute(app, IdeCommand::RestartLanguageServer);
                }
            }
            IdeEvent::BuildFinished { success }
                if std::mem::take(&mut self.installing) && *success =>
            {
                ide.execute(app, IdeCommand::RestartLanguageServer);
                ide.set_status(
                    app,
                    "Haskell tools installed: the language server restarts.",
                );
            }
            _ => {}
        }
    }
}
