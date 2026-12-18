//! Run modes of OCaml programs: the fast-iteration alternatives to the native `.exe`.
//!
//! * **Native** (the default): `dune build`, then `_build/default/bin/main.exe` runs (`ocamlfind ocamlopt` for a loose file).
//! * **Bytecode**: `dune build ./bin/main.bc` (`ocamlfind ocamlc` for a loose file), then `ocamlrun` runs it.  No
//!   native code generation or linking; dune's errors land in Problems as usual.
//! * **Interpreted**: no build step.  A loose file runs in the toplevel (`ocaml file.ml`); a dune project runs
//!   `dune exec ./bin/main.bc`, which builds the bytecode and starts it in one go every time.  (`dune utop` is
//!   interactive and stays a menu command.)
//!
//! The IDE runs one program file, so for a dune project the build leaves a launcher script (`bin/<name>-bytecode`,
//! `.cmd` on Windows) that starts `ocamlrun` / `dune exec` with the program's arguments.
//!
//! CCL form programs run as bytecode too: `ccl/dune` has the byte mode, so dune builds the stub library
//! (`_build/default/ccl/dllccl_stubs`) that `ocamlrun` loads through `CAML_LD_LIBRARY_PATH`; on Windows that DLL imports
//! `ccl.dll`, whose folder the launcher puts first on `PATH` ([`launcher_env`]).  On Windows the launcher is a `.cmd`, so
//! the program (`ocamlrun.exe`, the window's owner) is the child of `cmd.exe`: the run's job object holds both, and Stop
//! ends both.
//!
//! Not supported in a mode (the build then falls back to native and says so): executables without `byte` in their
//! dune `(modes ...)` (dune only makes `.bc` for those: write `(modes byte exe)`), and Release builds.  Debugging is
//! always native (the OCaml debugger adapter reads DWARF).

use std::path::{Path, PathBuf};

use super::ocaml::{self as oc, dune_step};
use super::ocaml_dune as dune;
use crate::designer::build::{BuildStep, LineKind};

/// How an OCaml program is built and run.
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
            "interpreted" | "interpret" | "toplevel" => RunMode::Interpreted,
            _ => RunMode::Auto,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            RunMode::Auto => {
                "Auto (Debug runs as bytecode when the program can, Release is native; the default)"
            }
            RunMode::Native => "Native (dune .exe)",
            RunMode::Bytecode => "Bytecode (dune .bc, run with ocamlrun)",
            RunMode::Interpreted => "Interpreted (no build: ocaml toplevel / dune exec .bc)",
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

    /// What the mode does, for the status line.
    pub fn help(self) -> &'static str {
        match self {
            RunMode::Auto => {
                "F9 in a Debug build runs the bytecode program (dune .bc, ocamlrun) when the executable has one ((modes byte exe)), else the native .exe; Release builds are always native."
            }
            RunMode::Native => {
                "F9 builds the native program (dune build, ocamlfind ocamlopt) and runs it."
            }
            RunMode::Bytecode => {
                "F9 builds the bytecode program (dune build ./bin/main.bc, ocamlfind ocamlc) and runs it with ocamlrun: no native code generation, so builds are faster and the program is slower. The executable needs (modes byte exe) in its dune file."
            }
            RunMode::Interpreted => {
                "F9 skips the build: a loose .ml file runs in the toplevel (ocaml file.ml), a dune project with dune exec ./bin/main.bc (the executable needs (modes byte exe))."
            }
        }
    }
}

/// The text of the Options page about the modes.
pub const MODES_NOTE: &str = "Auto (the default) runs Debug builds as the bytecode program when the executable has one ((modes byte exe) in its dune file; new form programs have it) and builds the native .exe otherwise; Release builds and debugging are native. Bytecode and Interpreted ask for those modes always. Native always builds the .exe.";

/// A program and its arguments.
pub type Cmd = (PathBuf, Vec<String>);

/// The tools a mode needs.
#[derive(Clone, Debug)]
pub struct Tools {
    pub dune: PathBuf,
    pub ocaml: PathBuf,
    pub ocamlrun: PathBuf,
    pub ocamlfind: PathBuf,
}

impl Tools {
    /// The tools of the switch of the project `dir`; `dune` is the one the build uses.
    pub fn find(dir: &Path, dune: &Path) -> Tools {
        let tool = |n: &str| oc::find_tool(n, dir, "").unwrap_or_else(|| PathBuf::from(n));
        Tools {
            dune: dune.to_path_buf(),
            ocaml: tool("ocaml"),
            ocamlrun: tool("ocamlrun"),
            ocamlfind: tool("ocamlfind"),
        }
    }
}

/// What a mode runs: an optional build and the run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub build: Option<Cmd>,
    pub run: Cmd,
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
    let stanzas = dune::project_stanzas(dir);
    let Some((s, exe)) = dune::main_executable(&stanzas) else {
        return Err(format!(
            "{name} mode needs an executable in a dune file: building native code."
        ));
    };
    if !s.builds_bytecode() {
        return Err(format!(
            "{name} mode needs a bytecode program: add (modes byte exe) to the executable {exe} in {}: building native code.",
            s.dir.join("dune").display()
        ));
    }
    Ok(wanted)
}

/// What the build output says when Auto builds a Debug form program native only because its executable has no bytecode
/// program (a `bin/dune` from before form programs ran as bytecode, changed since); `None` otherwise.
pub fn auto_hint(dir: &Path, wanted: RunMode, release: bool) -> Option<String> {
    if wanted != RunMode::Auto || release || !super::ocaml_forms::uses_ccl(dir) {
        return None;
    }
    effective(dir, RunMode::Bytecode, false)
        .err()
        .filter(|why| why.contains("(modes byte exe)"))
        .map(|_| {
            let stanzas = dune::project_stanzas(dir);
            let file = dune::main_executable(&stanzas)
                .map_or_else(|| dir.join("bin").join("dune"), |(s, _)| s.dir.join("dune"));
            format!(
                "Tip: add (modes byte exe) to the executable in {} and Debug runs of this form program start as bytecode, without a native link (Release and debugging stay native).",
                file.display()
            )
        })
}

/// The environment of the launcher of the project in `dir`, from the tools' `env`: a form program's bytecode needs its
/// stub library and CCL's DLL ([`super::ocaml_forms::bytecode_run_env`]).
pub fn launcher_env(dir: &Path, env: Vec<(String, String)>) -> Vec<(String, String)> {
    if !super::ocaml_forms::uses_ccl(dir) {
        return env;
    }
    let windows = cfg!(windows);
    let dll_dir = windows.then(|| super::capi::Runtime::for_project(dir).dll_dir());
    super::ocaml_forms::bytecode_run_env(env, dir, dll_dir.as_deref(), windows)
}

/// The commands of `mode` (not Native) for the dune project in `dir`; `extra` are the settings' dune arguments.
pub fn plan(dir: &Path, mode: RunMode, t: &Tools, extra: &[String]) -> Option<Plan> {
    if mode == RunMode::Native {
        return None;
    }
    let stanzas = dune::project_stanzas(dir);
    let (s, name) = dune::main_executable(&stanzas)?;
    let target = s.bytecode_target(name);
    Some(match mode {
        RunMode::Bytecode => {
            let mut build = vec!["build".to_string(), target];
            build.extend(extra.iter().cloned());
            Plan {
                build: Some((t.dune.clone(), build)),
                run: (
                    t.ocamlrun.clone(),
                    vec![
                        dir.join(s.bytecode_path(name))
                            .to_string_lossy()
                            .to_string(),
                    ],
                ),
            }
        }
        _ => {
            let mut run = vec!["exec".to_string(), "--no-print-directory".into()];
            run.extend(extra.iter().cloned());
            run.extend([target, "--".into()]);
            Plan {
                build: None,
                run: (t.dune.clone(), run),
            }
        }
    })
}

/// The commands of `mode` (not Native) for the loose file `file` that needs `packages`, writing bytecode to `out` (a
/// file in a scratch folder); with the note that a toplevel cannot load findlib packages by option, so it compiles instead.
pub fn file_plan(
    file: &Path,
    mode: RunMode,
    packages: &[String],
    out: &Path,
    t: &Tools,
) -> Option<(Plan, Option<String>)> {
    if mode == RunMode::Native {
        return None;
    }
    if mode == RunMode::Interpreted && packages.is_empty() {
        return Some((
            Plan {
                build: None,
                run: (t.ocaml.clone(), vec![file.to_string_lossy().to_string()]),
            },
            None,
        ));
    }
    let note = (mode == RunMode::Interpreted).then(|| {
        "The file names findlib packages: compiling to bytecode instead of using the toplevel."
            .to_string()
    });
    let args: Vec<String> = oc::single_file_args_with("ocamlc", file, out, packages)
        .into_iter()
        .skip(1)
        .collect();
    Some((
        Plan {
            build: Some((t.ocamlfind.clone(), args)),
            run: (t.ocamlrun.clone(), vec![out.to_string_lossy().to_string()]),
        },
        note,
    ))
}

/// A step that only prints `text` in the build output.
pub fn note_step(text: String) -> BuildStep {
    BuildStep::Work {
        status: text,
        work: Box::new(|| Ok(())),
    }
}

/// The steps of a build in `mode` (not Native) of the dune project in `dir` and the program they leave (the launcher).
pub fn steps(dir: &Path, mode: RunMode, dune_exe: &Path) -> Option<(Vec<BuildStep>, PathBuf)> {
    let extra = super::split_words(&oc::settings().build_args);
    let plan = plan(dir, mode, &Tools::find(dir, dune_exe), &extra)?;
    let stanzas = dune::project_stanzas(dir);
    let (_, name) = dune::main_executable(&stanzas)?;
    let windows = cfg!(windows);
    let launcher = super::launcher::path(dir, name, mode.key(), windows);
    let mut steps = super::ocaml_forms::runtime_steps(dir).unwrap_or_default();
    // No DLL copy beside the program (that is the native .exe's): `ocamlrun` finds CCL's DLL on the launcher's PATH.
    if let Some((prog, args)) = &plan.build {
        steps.push(dune_step(prog, args, dir, "error"));
    }
    let text = super::launcher::text(
        windows,
        mode.short(),
        dir,
        &launcher_env(dir, oc::tool_env(dir)),
        &plan.run.0,
        &plan.run.1,
        false,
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

/// The steps of F9 on a loose `.ml` file in `mode` (not Native): the compile when there is one, then the run.
pub fn file_steps(
    file: &Path,
    mode: RunMode,
    packages: &[String],
    out_dir: &Path,
    t: &Tools,
) -> Option<Vec<BuildStep>> {
    let dir = file.parent().map(Path::to_path_buf).unwrap_or_default();
    let stem = file
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "main".into());
    let out = out_dir.join(format!("{stem}.bc"));
    let (plan, note) = file_plan(file, mode, packages, &out, t)?;
    let mut steps = Vec::new();
    if let Some(n) = note {
        steps.push(note_step(n));
    }
    if let Some((prog, args)) = plan.build {
        let o = out_dir.to_path_buf();
        steps.push(BuildStep::Work {
            status: format!(
                "Building {} to bytecode with ocamlfind ocamlc",
                file.display()
            ),
            work: Box::new(move || {
                std::fs::create_dir_all(&o)
                    .map_err(|e| format!("cannot create {}: {e}", o.display()))
            }),
        });
        steps.push(dune_step(&prog, &args, &dir, "error"));
    }
    steps.push(BuildStep::Run {
        program: plan.run.0,
        args: plan.run.1,
        dir: dir.clone(),
        env: oc::tool_env(&dir),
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
            dune: "/o/dune".into(),
            ocaml: "/o/ocaml".into(),
            ocamlrun: "/o/ocamlrun".into(),
            ocamlfind: "/o/ocamlfind".into(),
        }
    }

    fn project(name: &str, dune_text: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rs-ml-modes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("bin")).unwrap();
        std::fs::write(d.join("dune-project"), "(lang dune 3.0)\n").unwrap();
        std::fs::write(d.join("bin/dune"), dune_text).unwrap();
        d
    }

    #[test]
    fn modes_parse_and_cycle_with_auto_as_the_default() {
        assert_eq!(RunMode::default(), RunMode::Auto);
        assert_eq!(RunMode::parse(""), RunMode::Auto);
        assert_eq!(RunMode::parse("what"), RunMode::Auto);
        assert_eq!(RunMode::parse("native"), RunMode::Native);
        for m in RunMode::ALL {
            assert_eq!(RunMode::parse(m.key()), m);
        }
        assert_eq!(RunMode::Auto.next().next().next().next(), RunMode::Auto);
        assert_eq!(oc::OcamlSettings::default().run_mode, RunMode::Auto);
    }

    /// Auto (the default): Debug runs the bytecode program when the executable has one, quietly native otherwise (no
    /// note: nobody asked for bytecode); Release is native.
    #[test]
    fn auto_is_bytecode_in_debug_when_it_can_and_quietly_native_otherwise() {
        let d = project("auto", "(executable (name main) (modes byte exe))");
        assert_eq!(effective(&d, RunMode::Auto, false), Ok(RunMode::Bytecode));
        assert_eq!(effective(&d, RunMode::Auto, true), Ok(RunMode::Native));
        std::fs::write(d.join("bin/dune"), "(executable (name main))").unwrap();
        assert_eq!(effective(&d, RunMode::Auto, false), Ok(RunMode::Native));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_dune_project_builds_a_bytecode_program_or_executes_it() {
        let d = project("dune", "(executable (name main) (modes byte exe))");
        let b = plan(
            &d,
            RunMode::Bytecode,
            &tools(),
            &["-j".to_string(), "2".into()],
        )
        .unwrap();
        assert_eq!(
            b.build,
            Some((
                PathBuf::from("/o/dune"),
                vec![
                    "build".into(),
                    "bin/main.bc".into(),
                    "-j".into(),
                    "2".into()
                ]
            ))
        );
        assert_eq!(
            b.run,
            (
                PathBuf::from("/o/ocamlrun"),
                vec![
                    d.join("_build")
                        .join("default")
                        .join("bin")
                        .join("main.bc")
                        .to_string_lossy()
                        .to_string()
                ]
            )
        );
        let i = plan(&d, RunMode::Interpreted, &tools(), &[]).unwrap();
        assert_eq!(i.build, None);
        assert_eq!(
            i.run,
            (
                PathBuf::from("/o/dune"),
                ["exec", "--no-print-directory", "bin/main.bc", "--"]
                    .map(String::from)
                    .to_vec()
            )
        );
        assert_eq!(plan(&d, RunMode::Native, &tools(), &[]), None);
        assert_eq!(
            effective(&d, RunMode::Interpreted, false),
            Ok(RunMode::Interpreted)
        );
        assert!(effective(&d, RunMode::Bytecode, true).is_err());
        assert_eq!(effective(&d, RunMode::Native, true), Ok(RunMode::Native));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_executable_without_the_byte_mode_stays_native() {
        let d = project("nobyte", "(executable (name main))");
        let why = effective(&d, RunMode::Bytecode, false).unwrap_err();
        assert!(
            why.contains("(modes byte exe)") && why.contains("main"),
            "{why}"
        );
        std::fs::write(
            d.join("bin/dune"),
            "(executable (name main) (modes (byte exe)))",
        )
        .unwrap();
        assert_eq!(
            effective(&d, RunMode::Bytecode, false),
            Ok(RunMode::Bytecode)
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A project with a form (an `.rfm`) whose `bin/dune` is `dune_text`.
    fn form_project(name: &str, dune_text: &str) -> PathBuf {
        let d = project(name, dune_text);
        std::fs::write(d.join("bin/unit1.rfm"), "").unwrap();
        assert!(super::super::ocaml_forms::uses_ccl(&d));
        d
    }

    /// CCL form programs run as bytecode like any other program (the spike of 2026-11-25): Auto picks it for Debug, Release
    /// and an explicit Native stay native.
    #[test]
    fn a_form_program_runs_as_bytecode_in_debug_and_natively_in_release() {
        let d = form_project(
            "form",
            "(executable\n (name main)\n (modes byte exe)\n (libraries ccl))\n",
        );
        assert_eq!(effective(&d, RunMode::Auto, false), Ok(RunMode::Bytecode));
        assert_eq!(effective(&d, RunMode::Auto, true), Ok(RunMode::Native));
        assert_eq!(effective(&d, RunMode::Native, false), Ok(RunMode::Native));
        assert_eq!(
            effective(&d, RunMode::Bytecode, false),
            Ok(RunMode::Bytecode)
        );
        assert_eq!(
            effective(&d, RunMode::Interpreted, false),
            Ok(RunMode::Interpreted)
        );
        assert!(effective(&d, RunMode::Bytecode, true).is_err());
        assert_eq!(auto_hint(&d, RunMode::Auto, false), None);
        let p = plan(&d, RunMode::Bytecode, &tools(), &[]).unwrap();
        assert_eq!(
            p.build.unwrap().1,
            ["build", "bin/main.bc"].map(String::from).to_vec()
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A form program made before bytecode runs (its `bin/dune` has no `byte` mode, and it is not the old template, so it
    /// is not upgraded): Auto quietly builds it native, and the build output says how to get bytecode.  Nothing is said for
    /// Release, for an explicit mode, or for a program without forms.
    #[test]
    fn a_form_program_without_the_byte_mode_is_native_and_the_build_says_how() {
        let d = form_project(
            "form-old",
            "(executable\n (name main)\n (libraries ccl counter_core))\n",
        );
        assert_eq!(effective(&d, RunMode::Auto, false), Ok(RunMode::Native));
        let hint = auto_hint(&d, RunMode::Auto, false).unwrap();
        assert!(
            hint.contains("(modes byte exe)") && hint.contains("bin"),
            "{hint}"
        );
        assert_eq!(auto_hint(&d, RunMode::Auto, true), None);
        assert_eq!(auto_hint(&d, RunMode::Native, false), None);
        assert_eq!(auto_hint(&d, RunMode::Bytecode, false), None);
        let plain = project("plain-old", "(executable (name main))");
        assert_eq!(auto_hint(&plain, RunMode::Auto, false), None);
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&plain);
    }

    /// The launcher of a form program tells `ocamlrun` where the stub library dune built is (`CAML_LD_LIBRARY_PATH`), and
    /// on Windows where CCL's DLL is (`PATH`); other programs keep the tools' environment as it is.
    #[test]
    fn a_form_program_launcher_finds_the_stubs() {
        let d = form_project(
            "form-env",
            "(executable (name main) (modes byte exe) (libraries ccl))",
        );
        let base = vec![(
            "CAML_LD_LIBRARY_PATH".to_string(),
            "/o/stublibs".to_string(),
        )];
        let env = launcher_env(&d, base.clone());
        let stubs = d.join("_build").join("default").join("ccl");
        let caml = &env
            .iter()
            .find(|(k, _)| k == "CAML_LD_LIBRARY_PATH")
            .unwrap()
            .1;
        assert!(
            caml.starts_with(&*stubs.to_string_lossy()) && caml.ends_with("/o/stublibs"),
            "{caml}"
        );
        let plain = project("plain-env", "(executable (name main) (modes byte exe))");
        assert_eq!(launcher_env(&plain, base.clone()), base);
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&plain);
    }

    fn alive(pid: u32) -> bool {
        if cfg!(windows) {
            std::process::Command::new("tasklist")
                .args(["/NH", "/FI", &format!("PID eq {pid}")])
                .output()
                .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains(&pid.to_string()))
        } else {
            std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| {
                !s.rsplit(')')
                    .next()
                    .unwrap_or("")
                    .trim_start()
                    .starts_with('Z')
            })
        }
    }

    /// Waits (at most `secs`) for `ok`.
    fn wait_for(secs: u64, mut ok: impl FnMut() -> bool) -> bool {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(secs);
        while std::time::Instant::now() < deadline {
            if ok() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    }

    /// Stop ends what a launcher started, not only the launcher: on Windows the launcher is `cmd.exe` and the program (the
    /// window's owner) is its child `ocamlrun.exe`.  The run's job object (Windows) or process group (Unix) holds both.
    #[test]
    fn stopping_a_launched_program_ends_the_program_the_launcher_started() {
        let d = project("stop", "(executable (name main) (modes byte exe))");
        let pid_file = d.join("child.pid");
        let p = pid_file.to_string_lossy().to_string();
        let windows = cfg!(windows);
        let (program, args): (PathBuf, Vec<String>) = if windows {
            (
                "powershell".into(),
                vec![
                    "-NoProfile".into(),
                    "-Command".into(),
                    format!("Set-Content -Path '{p}' -Value $PID; Start-Sleep 60"),
                ],
            )
        } else {
            (
                "/bin/sh".into(),
                vec!["-c".into(), format!("sleep 60 & echo $! > '{p}'; wait")],
            )
        };
        let launcher = super::super::launcher::path(&d, "main", "bytecode", windows);
        super::super::launcher::write(
            &launcher,
            &super::super::launcher::text(windows, "Bytecode", &d, &[], &program, &args, false),
        )
        .unwrap();
        let job = crate::designer::build::start_run(&launcher, &d, &[], |_| {});
        let mut pid = 0;
        assert!(
            wait_for(30, || {
                pid = std::fs::read_to_string(&pid_file)
                    .ok()
                    .and_then(|t| t.trim().parse().ok())
                    .unwrap_or(0);
                pid != 0
            }),
            "the launched program did not start"
        );
        assert!(alive(pid));
        job.kill();
        assert!(wait_for(10, || !alive(pid)), "{pid} still runs after Stop");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_loose_file_runs_in_the_toplevel_or_as_bytecode() {
        let (f, out) = (Path::new("/p/a.ml"), Path::new("/tmp/o/a.bc"));
        let (i, note) = file_plan(f, RunMode::Interpreted, &[], out, &tools()).unwrap();
        assert!(i.build.is_none() && note.is_none());
        assert_eq!(
            i.run,
            (PathBuf::from("/o/ocaml"), vec!["/p/a.ml".to_string()])
        );
        let (b, _) = file_plan(f, RunMode::Bytecode, &["lwt".to_string()], out, &tools()).unwrap();
        assert_eq!(
            b.build,
            Some((
                PathBuf::from("/o/ocamlfind"),
                [
                    "ocamlc",
                    "-g",
                    "-package",
                    "lwt",
                    "-linkpkg",
                    "a.ml",
                    "-o",
                    "/tmp/o/a.bc"
                ]
                .map(String::from)
                .to_vec()
            ))
        );
        assert_eq!(
            b.run,
            (
                PathBuf::from("/o/ocamlrun"),
                vec!["/tmp/o/a.bc".to_string()]
            )
        );
        let (p, note) =
            file_plan(f, RunMode::Interpreted, &["lwt".to_string()], out, &tools()).unwrap();
        assert!(p.build.is_some() && note.is_some());
        assert!(file_plan(f, RunMode::Native, &[], out, &tools()).is_none());
    }
}
