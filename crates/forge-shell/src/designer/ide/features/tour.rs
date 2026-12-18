//! The language tours (`crate::lang::tours`): Help > Language Tours.
//!
//! * **Open a Language Tour...** (also on the Start page, and New Items'
//!   Samples page) copies the Rust, Nim, Zig, Craw or Go tour into a folder
//!   (`Documents\Final Forge\Tutorials\<Language>` unless another is
//!   chosen; a copy already there is continued) and opens its first
//!   lesson not done yet.
//! * In a tour, **F9** runs the lesson whose file is active (else the last
//!   one shown): Rust's as the run configuration `--bin <stem>`, Nim's
//!   `nim c lessons/<stem>.nim`, Zig's `zig build <stem>` and Go's
//!   `go build -o bin/<stem> ./lessons/<stem>`, then its
//!   program in the Output pane.
//! * **Next Lesson** / **Previous Lesson** (Ctrl+Alt+PgDn / PgUp) and
//!   **Lessons...** (Shift+Ctrl+Alt+L, the list with the lessons done ticked).
//! * **Check Lesson** (Ctrl+Alt+K) runs the lesson's tests with its
//!   exercises (`cargo test --bin <stem> -- --include-ignored`, `nim c -r
//!   -d:tryExercises`, `zig build test-<stem>`) in Messages; when they pass
//!   with none skipped, the lesson is marked done (`.rust-studio/tour-done.txt`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::*;
use crate::designer::build::{BuildStep, LineKind};
use crate::lang::tours::{self, Lesson, Tour};

pub const OPEN: &str = "Tour.Open";
pub const LESSONS: &str = "Tour.Lessons";
pub const NEXT: &str = "Tour.NextLesson";
pub const PREVIOUS: &str = "Tour.PreviousLesson";
pub const RUN: &str = "Tour.RunLesson";
pub const CHECK: &str = "Tour.CheckLesson";

const M: &str = "&Help/Language &Tours";

/// Check Lesson, running.
struct Checking {
    root: PathBuf,
    lesson: Lesson,
    output: Arc<Mutex<String>>,
}

#[derive(Default)]
pub struct TourFeature {
    /// The lesson shown last (F9 runs it while another file is active).
    last_lesson: Option<PathBuf>,
    checking: Option<Checking>,
    /// The lessons F9 ran (tests): `(language, stem)`.
    pub runs: Vec<(String, String)>,
    /// The last Check Lesson's verdict (tests): `(stem, passed)`.
    pub checked: Option<(String, bool)>,
}

impl IdeFeature for TourFeature {
    fn id(&self) -> &'static str {
        "tour"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(OPEN, "&Open a Language Tour...")
                .menu(M)
                .group(25),
            CommandSpec::new(LESSONS, "&Lessons...")
                .menu(M)
                .group(26)
                .key("Shift+Ctrl+Alt+L"),
            CommandSpec::new(NEXT, "&Next Lesson")
                .menu(M)
                .group(26)
                .key("Ctrl+Alt+PgDn"),
            CommandSpec::new(PREVIOUS, "&Previous Lesson")
                .menu(M)
                .group(26)
                .key("Ctrl+Alt+PgUp"),
            CommandSpec::new(RUN, "&Run Lesson").menu(M).group(27),
            CommandSpec::new(CHECK, "&Check Lesson's Exercises")
                .menu(M)
                .group(27)
                .key("Ctrl+Alt+K"),
        ]
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            OPEN => ide.open_language_tour(app, None),
            LESSONS => self.pick_lesson(ide, app),
            NEXT => self.step(ide, app, true),
            PREVIOUS => self.step(ide, app, false),
            RUN => {
                if !self.run_lesson(ide, app) {
                    ide.set_status(app, "Run Lesson runs a lesson of a language tour: open one (Help > Language Tours > Open a Language Tour).");
                }
            }
            CHECK => self.check_lesson(ide, app),
            _ => {}
        }
    }

    /// F9 in a tour runs the lesson.
    fn claim_command(&mut self, ide: &mut Ide, app: &mut App, cmd: IdeCommand) -> bool {
        cmd == IdeCommand::RunApp && self.run_lesson(ide, app)
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::ActiveFileChanged(Some(p)) => {
                let Some((root, tour)) = Self::tour(ide, app) else {
                    return;
                };
                let Some(i) = tour.lesson_index(&root, p) else {
                    return;
                };
                self.last_lesson = Some(p.to_path_buf());
                let s = Self::lesson_status(ide, &root, &tour, i);
                ide.set_status(app, s);
            }
            IdeEvent::ProjectClosed(_) => self.last_lesson = None,
            IdeEvent::BuildFinished { success } => self.check_finished(ide, app, *success),
            _ => {}
        }
    }
}

impl TourFeature {
    /// The tour open in the Projects tree: its root and `tour.toml`.
    fn tour(ide: &Ide, app: &App) -> Option<(PathBuf, Tour)> {
        if let Some(root) = ide.project_root.clone()
            && let Some(tour) = tours::load(&root)
        {
            return Some((root, tour));
        }
        // A lesson opened on its own (File > Open) still belongs to its tour.
        // FEATB-29: not for a project of its own that merely lies below a tour folder.
        let (root, tour) = tours::find(&ide.active_path(app)?)?;
        match &ide.project_root {
            None => Some((root, tour)),
            Some(p)
                if (p.starts_with(&root) || root.starts_with(p))
                    && ide
                        .active_path(app)
                        .and_then(|a| tour.lesson_index(&root, &a))
                        .is_some() =>
            {
                Some((root, tour))
            }
            Some(_) => None,
        }
    }

    /// The lesson to act on: the active file's, else the last shown.
    fn current(&self, ide: &Ide, app: &App, root: &Path, tour: &Tour) -> Option<usize> {
        ide.active_path(app)
            .and_then(|p| tour.lesson_index(root, &p))
            .or_else(|| {
                self.last_lesson
                    .as_deref()
                    .and_then(|p| tour.lesson_index(root, p))
            })
    }

    fn key(ide: &Ide, cmd: &'static str) -> String {
        let sc = ide.shortcut_of(IdeCommand::Ext(ExtCommand(cmd)));
        if sc.key.is_none() {
            String::new()
        } else {
            sc.to_string()
        }
    }

    fn lesson_status(ide: &Ide, root: &Path, tour: &Tour, i: usize) -> String {
        let l = &tour.lessons[i];
        let done = if tours::done(root).contains(&l.stem()) {
            " (done)"
        } else {
            ""
        };
        let run = {
            let sc = ide.shortcut_of(IdeCommand::RunApp);
            if sc.key.is_none() {
                "Run".to_string()
            } else {
                sc.to_string()
            }
        };
        format!(
            "{} lesson {} of {}{done}: {}. {run} runs it, {} checks its exercises, {} goes to the next.",
            tour.title,
            i + 1,
            tour.lessons.len(),
            l.title,
            Self::key(ide, CHECK),
            Self::key(ide, NEXT)
        )
    }

    fn open_lesson(&mut self, ide: &mut Ide, app: &mut App, root: &Path, tour: &Tour, i: usize) {
        let path = root.join(&tour.lessons[i].file);
        if ide.open_file(app, &path, None) {
            self.last_lesson = Some(path);
            let s = Self::lesson_status(ide, root, tour, i);
            ide.set_status(app, s);
        }
    }

    fn not_in_tour(ide: &mut Ide, app: &mut App) {
        ide.set_status(
            app,
            "No language tour is open: Help > Language Tours > Open a Language Tour makes one.",
        );
    }

    fn step(&mut self, ide: &mut Ide, app: &mut App, forward: bool) {
        let Some((root, tour)) = Self::tour(ide, app) else {
            return Self::not_in_tour(ide, app);
        };
        let current = self.current(ide, app, &root, &tour);
        match tour.step(current, forward) {
            Some(i) => self.open_lesson(ide, app, &root, &tour, i),
            None if forward => ide.set_status(
                app,
                format!("That was the last lesson of the {}. Well done!", tour.title),
            ),
            None => ide.set_status(app, "This is the first lesson."),
        }
    }

    fn pick_lesson(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((root, tour)) = Self::tour(ide, app) else {
            return Self::not_in_tour(ide, app);
        };
        let done = tours::done(&root);
        let rows: Vec<String> = tour
            .lessons
            .iter()
            .enumerate()
            .map(|(i, l)| {
                format!(
                    "{} {:02}  {}",
                    if done.contains(&l.stem()) {
                        "\u{2714}"
                    } else {
                        "  "
                    },
                    i + 1,
                    l.title
                )
            })
            .collect();
        let title = format!(
            "{}: {} of {} lessons done",
            tour.title,
            tour.lessons
                .iter()
                .filter(|l| done.contains(&l.stem()))
                .count(),
            tour.lessons.len()
        );
        if let Some(i) = quick_pick_dialog(app, &title, "Type a lesson", rows, false) {
            self.open_lesson(ide, app, &root, &tour, i);
        }
    }

    /// F9 / Run Lesson: false when no lesson is at hand (F9 then runs as
    /// usual).
    fn run_lesson(&mut self, ide: &mut Ide, app: &mut App) -> bool {
        let Some((root, tour)) = Self::tour(ide, app) else {
            return false;
        };
        // Another file of the tour (a helper module, the manifest) runs
        // the lesson shown last.
        let Some(i) = self.current(ide, app, &root, &tour) else {
            if ide.project_root.as_deref() != Some(root.as_path()) {
                return false; // let F9 run the project
            }
            ide.set_status(
                app,
                format!(
                    "Open a lesson of the {} to run it ({} lists them).",
                    tour.title,
                    Self::key(ide, LESSONS)
                ),
            );
            return true;
        };
        let lesson = tour.lessons[i].clone();
        let Some(language) = crate::lang::by_id(&tour.language) else {
            return false;
        };
        let name = format!("lesson {}", lesson.stem());
        self.runs.push((tour.language.clone(), lesson.stem()));
        // Craw: the interpreter (the compiler for a lesson that says so), its output in Messages.
        if let Some(own) = ide.features_tour_command(&tour.language, &root, &lesson.file) {
            let Some((tool, args)) = own else {
                ide.toolchain_missing(app, language, true);
                return true;
            };
            let how = crate::workflow::command_line(
                &tool
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default(),
                &args,
            );
            let mut step = BuildStep::run(&tool, &args, &root, crate::lang::parse_build_line);
            if let BuildStep::Run { env, .. } = &mut step {
                *env = Self::env(&tour.language, &tool);
            }
            ide.run_steps_in_messages(app, &root, &name, &how, vec![step]);
            return true;
        }
        match tours::run_build(&tour.language, &lesson) {
            None => {
                // Rust: the binary, as a run configuration builds and runs it.
                let mut config = crate::workflow::runconfig::RunConfig::new(&name);
                config.bin = lesson.stem();
                ide.with_feature::<super::runcfg::RunConfigFeature, _>(app, |f, ide, app| {
                    f.run_config(ide, app, config)
                });
            }
            Some((args, program)) => {
                let Some(tool) = Self::tool(ide, &tour.language) else {
                    ide.toolchain_missing(app, language, true);
                    return true;
                };
                let how = crate::workflow::command_line(tours::tool(&tour.language), &args);
                let mut step = BuildStep::run(&tool, &args, &root, Self::parser(&tour.language));
                if let BuildStep::Run { env, .. } = &mut step {
                    *env = Self::env(&tour.language, &tool);
                }
                let mut config = crate::workflow::runconfig::RunConfig::new(&name);
                config.program = root.join(program).to_string_lossy().into_owned();
                ide.with_feature::<super::runcfg::RunConfigFeature, _>(app, |f, ide, app| {
                    f.build_steps_and_run(
                        ide,
                        app,
                        &root,
                        config,
                        &how,
                        (tours::tool(&tour.language), vec![step]),
                    )
                });
            }
        }
        true
    }

    /// The program a lesson of `lang` builds with: cargo, Nim's compiler
    /// (beside nimble, else on the PATH) or zig.
    fn tool(ide: &Ide, lang: &str) -> Option<PathBuf> {
        match lang {
            "rust" => Some(crate::designer::toolchain::cargo_command()),
            "nim" => {
                let exe = format!("nim{}", std::env::consts::EXE_SUFFIX);
                let nimble = crate::lang::by_id("nim").and_then(|l| ide.toolchain_of(l));
                nimble
                    .map(|n| n.with_file_name(&exe))
                    .filter(|p| p.is_file())
                    .or_else(|| crate::lang::find_on_path("nim"))
            }
            other => crate::lang::by_id(other).and_then(|l| ide.toolchain_of(l)),
        }
    }

    /// The environment a lesson builds in: cargo's folder on the PATH for
    /// Rust; for Nim the MinGW gcc of a Nim installed from its archive
    /// (`<nim>/dist/mingw64/bin`), which its installer would have put
    /// on the PATH.
    fn env(lang: &str, tool: &Path) -> Vec<(String, String)> {
        if let Some(v) = crate::lang::by_id(lang).and_then(|l| l.tour_env(tool)) {
            return v;
        }
        let extra = match lang {
            "rust" => {
                return crate::designer::toolchain::path_with_cargo_bin()
                    .map(|p| vec![("PATH".to_string(), p.to_string_lossy().into_owned())])
                    .unwrap_or_default();
            }
            "nim" => tool
                .parent()
                .and_then(Path::parent)
                .map(|d| d.join("dist").join("mingw64").join("bin"))
                .filter(|d| d.is_dir()),
            _ => None,
        };
        let Some(extra) = extra else {
            return Vec::new();
        };
        let mut paths = vec![extra];
        paths.extend(
            std::env::var_os("PATH")
                .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
                .unwrap_or_default(),
        );
        std::env::join_paths(paths)
            .map(|p| vec![("PATH".to_string(), p.to_string_lossy().into_owned())])
            .unwrap_or_default()
    }

    fn parser(lang: &str) -> fn(&Path, &str) -> Option<crate::lang::BuildMessage> {
        crate::lang::by_id(lang)
            .and_then(|l| l.build_line_parser())
            .unwrap_or(crate::lang::parse_build_line)
    }

    fn check_lesson(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((root, tour)) = Self::tour(ide, app) else {
            return Self::not_in_tour(ide, app);
        };
        let Some(i) = self.current(ide, app, &root, &tour) else {
            ide.set_status(
                app,
                "Open a lesson first: Check Lesson runs the tests of the lesson in the editor.",
            );
            return;
        };
        let lesson = tour.lessons[i].clone();
        let Some(language) = crate::lang::by_id(&tour.language) else {
            return;
        };
        let command = if let Some(own) =
            ide.features_tour_command(&tour.language, &root, &lesson.file)
        {
            own
        } else {
            Self::tool(ide, &tour.language).map(|t| (t, tours::check_args(&tour.language, &lesson)))
        };
        let Some((tool, args)) = command else {
            ide.toolchain_missing(app, language, false);
            return;
        };
        let program = tool
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let output = Arc::new(Mutex::new(String::new()));
        let parse = Self::parser(&tour.language);
        let env = Self::env(&tour.language, &tool);
        let sink = output.clone();
        let step = BuildStep::Run {
            program: tool,
            args: args.clone(),
            dir: root.clone(),
            env,
            read: Box::new(move |dir, line| match parse(dir, line) {
                Some(m) => LineKind::Message(m),
                None => LineKind::Status(line.trim_start().to_string()),
            }),
            on_line: Some(Box::new(move |line| {
                let mut o = sink.lock().unwrap_or_else(|e| e.into_inner());
                o.push_str(line);
                o.push('\n');
            })),
        };
        let what = format!("the checks of lesson {}", i + 1);
        let command = crate::workflow::command_line(&program, &args);
        if ide.run_steps_in_messages(app, &root, &what, &command, vec![step]) {
            self.checking = Some(Checking {
                root,
                lesson,
                output,
            });
        }
    }

    fn check_finished(&mut self, ide: &mut Ide, app: &mut App, success: bool) {
        let Some(c) = self.checking.take() else {
            return;
        };
        let output = c.output.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let passed = tours::check_passed(success, &output);
        let stem = c.lesson.stem();
        self.checked = Some((stem.clone(), passed));
        if passed {
            let _ = tours::mark_done(&c.root, &stem);
            ide.set_status(
                app,
                format!(
                    "Lesson done: {}. Every check and exercise passes. {} goes to the next lesson.",
                    c.lesson.title,
                    Self::key(ide, NEXT)
                ),
            );
        } else if success {
            let n = tours::skipped(&output);
            ide.set_status(app, format!("The checks pass, but {n} exercise test(s) were skipped: finish the TODOs of {} and check again.", c.lesson.title));
        } else {
            ide.set_status(app, format!("Some checks of {} fail (Messages shows which; compiler errors are in Problems). Exercises not done yet fail too: solve the TODOs.", c.lesson.title));
        }
    }
}

impl Ide {
    /// Help > Language Tours > Open a Language Tour: the tour of `lang`
    /// (asked when `None`), in the default folder or one chosen.
    pub fn open_language_tour(&mut self, app: &mut App, lang: Option<&str>) {
        let def = match lang.and_then(tours::def) {
            Some(d) => d,
            None => {
                let rows: Vec<String> = tours::TOURS
                    .iter()
                    .map(|t| {
                        let tour = tours::embedded(t.lang).unwrap_or_default();
                        let found = crate::lang::by_id(t.lang)
                            .and_then(|l| self.toolchain_of(l))
                            .is_some();
                        format!(
                            "{}: {} lessons ({}){}",
                            tour.title,
                            tour.lessons.len(),
                            tour.written_for,
                            if found {
                                ""
                            } else {
                                "  - its compiler is not installed"
                            }
                        )
                    })
                    .collect();
                let Some(i) = quick_pick_dialog(
                    app,
                    "Language Tours",
                    "Which language do you want to learn?",
                    rows,
                    false,
                ) else {
                    return;
                };
                &tours::TOURS[i]
            }
        };
        let default = tours::default_dir(def.lang);
        let existing = default
            .as_deref()
            .filter(|d| tours::load(d).is_some_and(|t| t.language == def.lang));
        let mut rows = Vec::new();
        match (&default, existing) {
            (Some(d), Some(_)) => rows.push(format!("Continue the tour in {}", d.display())),
            (Some(d), None) => rows.push(format!("Make it in {}", d.display())),
            _ => {}
        }
        rows.push("Choose another folder...".to_string());
        let Some(i) = quick_pick_dialog(
            app,
            def.title,
            "Where the tour's files go",
            rows.clone(),
            false,
        ) else {
            return;
        };
        let dir = if i + 1 < rows.len() {
            default.unwrap()
        } else {
            let title = format!("{}: choose (or make) a folder for its lessons", def.title);
            let dlg = self.folder_dialog(app, "tour-lessons", &title);
            if let Some(t) = tours::tutorials_dir().filter(|t| t.is_dir()) {
                app[dlg].file_name = t.to_string_lossy().into_owned();
            }
            let chosen = app
                .with_taken_as::<ccl::dialogs::SelectDirectoryDialog, _>(dlg, |app, d| {
                    d.execute(app).then(|| d.file_name.clone())
                })
                .flatten();
            app.destroy(dlg);
            let Some(c) = chosen.filter(|c| !c.is_empty()) else {
                return;
            };
            tours::folder_for(def.lang, Path::new(&c))
        };
        match self.open_tour(app, def.lang, &dir) {
            Ok(msg) => self.set_status(app, msg),
            Err(e) => self.set_status(app, e),
        }
    }

    /// Opens the tour of `lang` in `dir`, writing it first unless it is
    /// there already, at its first lesson not done: what happened.
    pub fn open_tour(&mut self, app: &mut App, lang: &str, dir: &Path) -> Result<String, String> {
        let fresh = !tours::load(dir).is_some_and(|t| t.language == lang);
        if fresh {
            tours::create(lang, dir)
                .map_err(|e| format!("Could not make the {lang} tour in {}: {e}", dir.display()))?;
            // FEATB-03: a tour the IDE made itself keeps working in Restricted Mode.
            self.trust_created_folder(app, dir);
        }
        let tour = tours::load(dir).ok_or_else(|| format!("{} holds no tour.", dir.display()))?;
        if !self.confirm_discard(app) || !self.confirm_close_docs(app) {
            return Err("The tour is not opened: the open files are kept.".into());
        }
        self.close_project_now(app);
        // The tours have no forms: the designer has none to show.
        self.new_form(app);
        self.set_form_shown(app, false);
        if !self.open_project_dir(app, dir) {
            return Err(format!("Could not open {}.", dir.display()));
        }
        let done = tours::done(dir);
        let at = tour
            .lessons
            .iter()
            .position(|l| !done.contains(&l.stem()))
            .unwrap_or(0);
        if let Some(l) = tour.lessons.get(at) {
            self.open_file(app, &dir.join(&l.file), None);
        }
        let run = {
            let sc = self.shortcut_of(IdeCommand::RunApp);
            if sc.key.is_none() {
                "Run".to_string()
            } else {
                sc.to_string()
            }
        };
        let how = format!(
            "{run} runs the lesson in the editor; Help > Language Tours has Next Lesson, Lessons and Check Lesson."
        );
        Ok(if fresh {
            format!(
                "Made the {} ({} lessons) in {}. {how}",
                tour.title,
                tour.lessons.len(),
                dir.display()
            )
        } else {
            format!(
                "Continuing the {} in {} at lesson {} ({} done). {how}",
                tour.title,
                dir.display(),
                at + 1,
                done.len()
            )
        })
    }
}
