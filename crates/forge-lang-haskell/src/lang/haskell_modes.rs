//! Run modes of Haskell programs: the fast-iteration alternatives to the native build.
//!
//! * **Native** (the default): `cabal build` / `stack build` / `ghc`, then the program runs.
//! * **Bytecode**: nothing is compiled to machine code.  The build step loads the program into GHC's bytecode
//!   interpreter once (`ghc -fbyte-code -e "return ()"`, or `cabal repl` for a package) so GHC's errors land in
//!   Problems and nothing starts when the program does not compile; then the program runs in the interpreter.
//! * **Interpreted**: no build step at all.  The program runs straight from its sources (`runghc` for a loose file,
//!   `cabal repl exe:<name> -e main` for a cabal package, `stack exec runghc` for a stack package).
//!
//! The IDE runs one program file, so for a package the build leaves a small launcher script (`bin/<name>-bytecode`,
//! `.cmd` on Windows) that starts the interpreter with the program's arguments.  A cabal package gets its arguments
//! through the environment variable `RS_ARGS` (cabal's `--repl-options` cannot carry them; they are split at spaces).
//!
//! A CCL form program runs in a GHCi session the IDE keeps per project instead (`super::haskell_session`): F9 reloads
//! what changed and starts `main` again there.  Not supported in a mode (the build then falls back to native and says
//! so): form programs of a stack package or on the Skia or terminal widgetset, and Release builds (always native).

use std::path::{Path, PathBuf};

use super::haskell::{self as hs, BuildTool};
use crate::designer::build::{BuildStep, LineKind};

/// `base` joined with the package-file path `rel`; `None` when `rel` is absolute or climbs out of
/// `base` with `..` (a hostile or broken cabal/hpack file).
fn inside(base: &Path, rel: &str) -> Option<PathBuf> {
    use std::path::Component;
    let rel = Path::new(rel);
    if rel.is_absolute() || rel.has_root() {
        return None;
    }
    let mut depth = 0usize;
    for part in rel.components() {
        match part {
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            Component::ParentDir => depth = depth.checked_sub(1)?,
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(base.join(rel))
}

/// How a Haskell program is built and run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RunMode {
    /// The default: Debug builds run as bytecode when the program can, else native; Release builds are native.
    #[default]
    Auto,
    Native,
    Bytecode,
    Interpreted,
}

impl RunMode {
    pub const ALL: [RunMode; 4] = [
        RunMode::Auto,
        RunMode::Native,
        RunMode::Bytecode,
        RunMode::Interpreted,
    ];

    /// The value stored in the settings (`Auto` is the empty default).
    pub fn key(self) -> &'static str {
        match self {
            RunMode::Auto => "",
            RunMode::Native => "native",
            RunMode::Bytecode => "bytecode",
            RunMode::Interpreted => "interpreted",
        }
    }

    pub fn parse(text: &str) -> RunMode {
        match text.trim().to_ascii_lowercase().as_str() {
            "native" => RunMode::Native,
            "bytecode" | "byte" => RunMode::Bytecode,
            "interpreted" | "interpret" | "runghc" => RunMode::Interpreted,
            _ => RunMode::Auto,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            RunMode::Auto => {
                "Auto (Debug runs as bytecode when the program can, Release is native; the default)"
            }
            RunMode::Native => "Native (compile with GHC)",
            RunMode::Bytecode => {
                "Bytecode (check with GHC's bytecode compiler, run in the interpreter)"
            }
            RunMode::Interpreted => {
                "Interpreted (no build: run from the sources with runghc / GHCi)"
            }
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            RunMode::Auto => "Auto",
            RunMode::Native => "Native",
            RunMode::Bytecode => "Bytecode",
            RunMode::Interpreted => "Interpreted",
        }
    }

    /// The next mode, for the cycle command.
    pub fn next(self) -> RunMode {
        match self {
            RunMode::Auto => RunMode::Native,
            RunMode::Native => RunMode::Bytecode,
            RunMode::Bytecode => RunMode::Interpreted,
            RunMode::Interpreted => RunMode::Auto,
        }
    }

    /// What the mode does, for the Options page and the status line.
    pub fn help(self) -> &'static str {
        match self {
            RunMode::Auto => {
                "F9 in a Debug build loads the program into GHC's bytecode interpreter when it can (faster to rebuild than native code), else compiles native code; Release builds are always native."
            }
            RunMode::Native => {
                "F9 compiles native code (cabal build, stack build or ghc) and runs it."
            }
            RunMode::Bytecode => {
                "F9 loads the program into GHC's bytecode interpreter in the build step (errors appear in Problems, nothing starts when it does not compile), then runs it there. No object code or linking; startup is fast, the program runs slower."
            }
            RunMode::Interpreted => {
                "F9 runs the program straight from its sources with runghc (a loose file) or cabal repl (a package): no build step, GHC's errors appear in the Run output. Fastest to start, slowest to run."
            }
        }
    }
}

/// The text of the Options page about the modes.
pub const MODES_NOTE: &str = "Auto (the default) runs Debug builds in GHC's bytecode interpreter when the program allows it and compiles native code otherwise; Release builds are native. Bytecode and Interpreted ask for those modes always. A CCL form program runs in a GHCi session kept between runs: F9 reloads what changed and opens the form again (closing the one still open). Native always compiles.";

/// A program and its arguments.
pub type Cmd = (PathBuf, Vec<String>);

/// The tools a mode needs.
#[derive(Clone, Debug)]
pub struct Tools {
    pub ghc: PathBuf,
    pub runghc: PathBuf,
    pub cabal: PathBuf,
    pub stack: PathBuf,
}

impl Tools {
    /// The tools found (ghcup's folders included); `ghc` is the compiler found by the caller.
    pub fn find(ghc: &Path) -> Tools {
        let runghc = hs::find_tool("runghc", "").unwrap_or_else(|| {
            ghc.with_file_name(format!("runghc{}", std::env::consts::EXE_SUFFIX))
        });
        Tools {
            ghc: ghc.to_path_buf(),
            runghc,
            cabal: hs::find_tool("cabal", "").unwrap_or_else(|| PathBuf::from("cabal")),
            stack: hs::find_tool("stack", "").unwrap_or_else(|| PathBuf::from("stack")),
        }
    }
}

/// What a mode runs: an optional check (Bytecode) and the run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invocation {
    pub check: Option<Cmd>,
    pub run: Cmd,
    /// The program's arguments travel in `RS_ARGS` (cabal repl), not on the command line.
    pub env_args: bool,
}

/// The mode a build really uses: `Err` carries the reason it is native instead.
pub fn effective(dir: &Path, wanted: RunMode, release: bool) -> Result<RunMode, String> {
    if wanted == RunMode::Auto {
        // Nobody asked for bytecode: when the program cannot run that way it is native without a note.
        return Ok(if release {
            RunMode::Native
        } else {
            effective(dir, RunMode::Bytecode, false).unwrap_or(RunMode::Native)
        });
    }
    if wanted == RunMode::Native {
        return Ok(RunMode::Native);
    }
    let name = wanted.short();
    if release {
        return Err(format!(
            "{name} mode is for quick tests: a Release build is always native."
        ));
    }
    // A CCL form program runs in the project's GHCi session (`haskell_session`): a cabal package, on the platform's
    // own widgetset (the others were not tried in GHCi).
    if super::haskell_forms::is_ccl_project(dir) {
        if hs::build_tool(dir) != BuildTool::Cabal {
            return Err(format!(
                "{name} mode runs CCL form programs of cabal packages only: building native code."
            ));
        }
        if super::capi::wants_skia(dir) || super::capi::wants_tui(dir) {
            return Err(format!(
                "{name} mode runs CCL form programs on the platform's own widgetset only (not Skia or the terminal one): building native code."
            ));
        }
    }
    let can = match hs::build_tool(dir) {
        BuildTool::Ghc => hs::lone_main(dir).is_some(),
        _ => hs::main_executable(dir).is_some(),
    };
    if !can {
        return Err(format!(
            "{name} mode needs an executable (a Main.hs, or an executable in the cabal file): building native code."
        ));
    }
    Ok(wanted)
}

/// The expression cabal repl evaluates: the program's `main` with the words of `RS_ARGS` as its arguments.  It has no
/// spaces (cabal splits `--repl-options` at spaces) and no double quote or shell character, so it survives `cmd.exe`
/// when it is inside double quotes.
pub const CABAL_EXPR: &str = "System.Environment.getEnv['R','S','_','A','R','G','S']>>=flip(System.Environment.withArgs)main.words";

fn repl_args(target: &str, expr: &str) -> Vec<String> {
    [
        "repl",
        "-v0",
        target,
        "--repl-options=-ignore-dot-ghci",
        "--repl-options=-fbyte-code",
        "--repl-options=-e",
    ]
    .iter()
    .map(|s| s.to_string())
    .chain([format!("--repl-options={expr}")])
    .collect()
}

/// The commands of `mode` for the project (or loose file's folder) `dir`.
pub fn invocation(dir: &Path, mode: RunMode, t: &Tools) -> Option<Invocation> {
    if mode == RunMode::Native {
        return None;
    }
    let byte = mode == RunMode::Bytecode;
    match hs::build_tool(dir) {
        BuildTool::Ghc => file_invocation(&hs::lone_main(dir)?, mode, t),
        BuildTool::Cabal => {
            let (_, name) = hs::main_executable(dir)?;
            let target = format!("exe:{name}");
            Some(Invocation {
                check: byte.then(|| (t.cabal.clone(), repl_args(&target, "return()"))),
                run: (t.cabal.clone(), repl_args(&target, CABAL_EXPR)),
                env_args: true,
            })
        }
        BuildTool::Stack => {
            let (pkg_dir, pkg) = hs::packages(dir)
                .into_iter()
                .find(|(_, p)| {
                    p.components
                        .iter()
                        .any(|c| c.kind == hs::ComponentKind::Executable)
                })
                .or_else(|| hs::hpack_package(dir))?;
            let exe = pkg
                .components
                .iter()
                .find(|c| c.kind == hs::ComponentKind::Executable)?;
            let src = exe.source_dirs.first().map(String::as_str).unwrap_or(".");
            let src_dir = inside(&pkg_dir, src)?;
            let main = inside(&src_dir, &exe.main_is)?;
            if !main.starts_with(&pkg_dir) {
                return None;
            }
            let mut ghc_args: Vec<String> = Vec::new();
            for c in pkg.components.iter().filter(|c| {
                matches!(
                    c.kind,
                    hs::ComponentKind::Library | hs::ComponentKind::Executable
                )
            }) {
                for s in &c.source_dirs {
                    let Some(dir) = inside(&pkg_dir, s) else {
                        continue;
                    };
                    let flag = format!("-i{}", dir.to_string_lossy());
                    if !ghc_args.contains(&flag) {
                        ghc_args.push(flag);
                    }
                }
            }
            ghc_args.push("-fbyte-code".into());
            let with = |tail: Vec<String>| -> Cmd {
                let mut a = vec!["exec".to_string(), "--".into()];
                a.extend(tail);
                (t.stack.clone(), a)
            };
            let mut check = vec!["ghc".to_string()];
            check.extend(ghc_args.clone());
            check.extend([
                "-e".to_string(),
                "return ()".into(),
                main.to_string_lossy().to_string(),
            ]);
            let mut run = vec!["runghc".to_string(), "--".into()];
            run.extend(ghc_args);
            run.push(main.to_string_lossy().to_string());
            Some(Invocation {
                check: byte.then(|| with(check)),
                run: with(run),
                env_args: false,
            })
        }
    }
}

/// The commands of `mode` for the loose file `main` (`runghc`, with the compiler pinned to the one found).
pub fn file_invocation(main: &Path, mode: RunMode, t: &Tools) -> Option<Invocation> {
    if mode == RunMode::Native {
        return None;
    }
    let byte = mode == RunMode::Bytecode;
    let file = main.to_string_lossy().to_string();
    let mut run = vec!["-f".to_string(), t.ghc.to_string_lossy().to_string()];
    if byte {
        run.push("--ghc-arg=-fbyte-code".into());
    }
    run.push(file.clone());
    let check = byte.then(|| {
        (
            t.ghc.clone(),
            vec![
                "-fbyte-code".to_string(),
                "-e".into(),
                "return ()".into(),
                file,
            ],
        )
    });
    Some(Invocation {
        check,
        run: (t.runghc.clone(), run),
        env_args: false,
    })
}

// ---- the launcher (the shared script writer is `super::launcher`) --------------------------------------------

/// A step that only prints `text` in the build output.
pub fn note_step(text: String) -> BuildStep {
    BuildStep::Work {
        status: text,
        work: Box::new(|| Ok(())),
    }
}

/// The steps of a build in `mode` (not Native) of the project in `dir` and the program they leave (the launcher).
pub fn steps(dir: &Path, mode: RunMode, t: &Tools) -> Option<(Vec<BuildStep>, PathBuf)> {
    let inv = invocation(dir, mode, t)?;
    let name = match hs::build_tool(dir) {
        BuildTool::Ghc => {
            hs::lone_main(dir).and_then(|m| m.file_stem().map(|s| s.to_string_lossy().to_string()))
        }
        _ => hs::main_executable(dir).map(|(_, n)| n),
    }
    .unwrap_or_else(|| "main".into());
    let windows = cfg!(windows);
    let launcher = super::launcher::path(dir, &name, mode.key(), windows);
    let mut steps = Vec::new();
    if let Some((prog, args)) = &inv.check {
        steps.push(hs::ghc_step(prog, args, dir));
    }
    let text = super::launcher::text(
        windows,
        mode.short(),
        dir,
        &hs::tool_env(),
        &inv.run.0,
        &inv.run.1,
        inv.env_args,
    );
    let path = launcher.clone();
    steps.push(BuildStep::Work {
        status: format!(
            "Writing the {} launcher {}",
            mode.short(),
            launcher.display()
        ),
        work: Box::new(move || super::launcher::write(&path, &text)),
    });
    Some((steps, launcher))
}

/// The steps of F9 on a loose `.hs` file in `mode` (not Native): the check, then the run.
pub fn file_steps(file: &Path, mode: RunMode, t: &Tools) -> Option<Vec<BuildStep>> {
    let inv = file_invocation(file, mode, t)?;
    let dir = file.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut steps = Vec::new();
    if let Some((prog, args)) = &inv.check {
        steps.push(hs::ghc_step(prog, args, &dir));
    }
    steps.push(BuildStep::Run {
        program: inv.run.0,
        args: inv.run.1,
        dir,
        env: hs::tool_env(),
        read: Box::new(|_, l| LineKind::Status(l.to_string())),
        on_line: None,
    });
    Some(steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tools() -> Tools {
        Tools {
            ghc: "/g/ghc".into(),
            runghc: "/g/runghc".into(),
            cabal: "/g/cabal".into(),
            stack: "/g/stack".into(),
        }
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rs-hs-modes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn modes_parse_and_cycle_with_auto_as_the_default() {
        assert_eq!(RunMode::default(), RunMode::Auto);
        assert_eq!(RunMode::parse(""), RunMode::Auto);
        assert_eq!(RunMode::parse("junk"), RunMode::Auto);
        assert_eq!(RunMode::parse("native"), RunMode::Native);
        for m in RunMode::ALL {
            assert_eq!(RunMode::parse(m.key()), m);
        }
        assert_eq!(RunMode::Auto.next().next().next().next(), RunMode::Auto);
        assert_eq!(hs::HaskellSettings::default().run_mode, RunMode::Auto);
    }

    /// Auto (the default): Debug runs in the fastest mode the program allows (Bytecode), quietly native when it cannot
    /// (no note: nobody asked for bytecode); Release is native.
    #[test]
    fn auto_is_bytecode_in_debug_when_it_can_and_quietly_native_otherwise() {
        let d = tmp("auto");
        std::fs::write(d.join("demo.cabal"), "cabal-version: 2.4\nname: demo\nversion: 0.1\nexecutable demo\n  main-is: Main.hs\n  hs-source-dirs: app\n  build-depends: base\n").unwrap();
        assert_eq!(effective(&d, RunMode::Auto, false), Ok(RunMode::Bytecode));
        assert_eq!(effective(&d, RunMode::Auto, true), Ok(RunMode::Native));
        let empty = tmp("auto-empty");
        assert_eq!(effective(&empty, RunMode::Auto, false), Ok(RunMode::Native));
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&empty);
    }

    #[test]
    fn a_loose_file_runs_with_runghc() {
        let f = Path::new("/p/Main.hs");
        let i = file_invocation(f, RunMode::Interpreted, &tools()).unwrap();
        assert_eq!(i.check, None);
        assert_eq!(
            i.run,
            (
                PathBuf::from("/g/runghc"),
                vec!["-f".into(), "/g/ghc".into(), "/p/Main.hs".into()]
            )
        );
        let b = file_invocation(f, RunMode::Bytecode, &tools()).unwrap();
        assert_eq!(
            b.check,
            Some((
                PathBuf::from("/g/ghc"),
                vec![
                    "-fbyte-code".into(),
                    "-e".into(),
                    "return ()".into(),
                    "/p/Main.hs".into()
                ]
            ))
        );
        assert_eq!(
            b.run.1,
            ["-f", "/g/ghc", "--ghc-arg=-fbyte-code", "/p/Main.hs"]
        );
        assert_eq!(file_invocation(f, RunMode::Native, &tools()), None);
    }

    #[test]
    fn a_cabal_package_runs_through_cabal_repl() {
        let d = tmp("cabal");
        std::fs::write(d.join("demo.cabal"), "cabal-version: 2.4\nname: demo\nversion: 0.1\nexecutable demo\n  main-is: Main.hs\n  hs-source-dirs: app\n  build-depends: base\n").unwrap();
        let i = invocation(&d, RunMode::Interpreted, &tools()).unwrap();
        assert!(i.env_args && i.check.is_none());
        assert_eq!(i.run.0, PathBuf::from("/g/cabal"));
        assert_eq!(&i.run.1[..3], ["repl", "-v0", "exe:demo"]);
        assert_eq!(
            i.run.1.last().unwrap(),
            &format!("--repl-options={CABAL_EXPR}")
        );
        assert!(!CABAL_EXPR.contains(' ') && !CABAL_EXPR.contains('"'));
        let b = invocation(&d, RunMode::Bytecode, &tools()).unwrap();
        assert_eq!(
            b.check.unwrap().1.last().unwrap(),
            "--repl-options=return()"
        );
        assert_eq!(
            effective(&d, RunMode::Bytecode, false),
            Ok(RunMode::Bytecode)
        );
        assert!(effective(&d, RunMode::Bytecode, true).is_err());
        assert_eq!(effective(&d, RunMode::Native, true), Ok(RunMode::Native));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// CCL form programs of a cabal package run in the GHCi session (Auto picks it in Debug); a widgetset the session
    /// was not tried with (Skia, the terminal) and Release stay native; an empty folder has nothing to run.
    #[test]
    fn form_programs_run_in_the_session_on_the_platform_widgetset() {
        let d = tmp("forms");
        assert!(effective(&d, RunMode::Interpreted, false).is_err());
        std::fs::write(d.join("cabal.project"), "-- CCL runtime\npackages: .\n").unwrap();
        std::fs::write(
            d.join("demo.cabal"),
            "name: demo\nversion: 0.1\nexecutable demo\n  main-is: Main.hs\n",
        )
        .unwrap();
        assert_eq!(
            effective(&d, RunMode::Interpreted, false),
            Ok(RunMode::Interpreted)
        );
        assert_eq!(
            effective(&d, RunMode::Bytecode, false),
            Ok(RunMode::Bytecode)
        );
        assert_eq!(effective(&d, RunMode::Auto, false), Ok(RunMode::Bytecode));
        assert_eq!(effective(&d, RunMode::Auto, true), Ok(RunMode::Native));
        std::fs::write(d.join("ccl-widgetset"), "skia\n").unwrap();
        let why = effective(&d, RunMode::Bytecode, false).unwrap_err();
        assert!(why.contains("Skia"), "{why}");
        assert_eq!(effective(&d, RunMode::Auto, false), Ok(RunMode::Native));
        std::fs::remove_file(d.join("ccl-widgetset")).unwrap();
        // A stack package: the session is cabal's.
        std::fs::write(d.join("stack.yaml"), "resolver: lts-22.0\n").unwrap();
        let why = effective(&d, RunMode::Bytecode, false).unwrap_err();
        assert!(why.contains("cabal"), "{why}");
        let _ = std::fs::remove_dir_all(&d);
    }
}
