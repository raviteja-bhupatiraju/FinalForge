//! Running the tests with coverage (on a worker thread): Rust here (with
//! `cargo llvm-cov` or the IDE's own instrumented run), Rust in WSL (with
//! `cargo llvm-cov` there), Zig and Nim with kcov (Linux or WSL).  Every
//! line the tools print goes to `report`; `stop` ends the run.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::*;
use crate::profile::sampler::StopFlag;

/// The error that means rustup's `llvm-tools` component is missing (the
/// IDE offers to add it).
pub const NEED_LLVM_TOOLS: &str = "The LLVM coverage tools (llvm-profdata, llvm-cov) were not found: they are rustup's llvm-tools component (rustup component add llvm-tools), or install cargo-llvm-cov (cargo install cargo-llvm-cov).";

/// Runs `cmd` to its end with its output lines (standard output and error
/// merged) to `each`; its exit code (`None`: killed or not started).
pub fn run_streaming(
    cmd: &mut Command,
    stop: &StopFlag,
    each: &mut dyn FnMut(String),
) -> Result<Option<i32>, String> {
    let (reader, writer) = std::io::pipe().map_err(|e| e.to_string())?;
    let w2 = writer.try_clone().map_err(|e| e.to_string())?;
    cmd.stdin(Stdio::null())
        .stdout(writer)
        .stderr(w2)
        .env("CARGO_TERM_COLOR", "never");
    crate::workflow::hide_console(cmd);
    crate::workflow::process_tree::prepare(cmd);
    let child = cmd.spawn().map_err(|e| {
        format!(
            "Could not start {}: {e}",
            cmd.get_program().to_string_lossy()
        )
    });
    // The writers went into the child: dropping ours (held by `cmd`) lets
    // the reader see the end with it.
    cmd.stdout(Stdio::null()).stderr(Stdio::null());
    let child = child?;
    // The test programs the command starts end with it when Stop is pressed (FEATB-02).
    let tree = std::sync::Arc::new(crate::workflow::process_tree::ProcessTree::attach(&child));
    let t2 = tree.clone();
    let child = std::sync::Arc::new(std::sync::Mutex::new(Some(child)));
    let (c2, s2) = (child.clone(), stop.clone());
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let d2 = done.clone();
    std::thread::spawn(move || {
        while !d2.load(std::sync::atomic::Ordering::SeqCst) {
            if s2.stopped() {
                t2.kill();
                if let Some(c) = c2
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .as_mut()
                {
                    let _ = c.kill();
                }
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    });
    for line in crate::workflow::lossy_lines(reader) {
        each(line.trim_end().to_string());
    }
    let code = child
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take()
        .and_then(|mut c| c.wait().ok())
        .and_then(|s| s.code());
    done.store(true, std::sync::atomic::Ordering::SeqCst);
    // What the command left behind ends with the tree (dropped with the watcher).
    tree.kill();
    Ok(code)
}

fn output(cmd: &mut Command) -> Result<(String, bool), String> {
    cmd.stdin(Stdio::null());
    crate::workflow::hide_console(cmd);
    let o = cmd.output().map_err(|e| {
        format!(
            "Could not start {}: {e}",
            cmd.get_program().to_string_lossy()
        )
    })?;
    let mut text = String::from_utf8_lossy(&o.stdout).into_owned();
    if !o.status.success() {
        text.push_str(&String::from_utf8_lossy(&o.stderr));
    }
    Ok((text, o.status.success()))
}

/// `--workspace` when the root manifest has a `[workspace]` table (as Run All Tests does).
fn workspace_args(root: &Path) -> &'static [&'static str] {
    let has = std::fs::read_to_string(root.join("Cargo.toml"))
        .is_ok_and(|t| t.lines().any(|l| l.trim_start().starts_with("[workspace]")));
    if has { &["--workspace"] } else { &[] }
}

/// What follows `cargo llvm-cov`: run every test, report even when some fail, write LCOV to the path that comes next.
const LLVM_COV_FLAGS: [&str; 3] = ["--ignore-run-fail", "--lcov", "--output-path"];

/// The tests of the Rust project in `root`, with coverage, here.
pub fn rust_local(
    root: &Path,
    cargo: &Path,
    stop: &StopFlag,
    report: &dyn Fn(String),
) -> Result<Coverage, String> {
    let dir = work_dir(root);
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    let path_env = crate::toolchain::path_with_cargo_bin();
    let mut cov = if find_cargo_llvm_cov().is_some() {
        let lcov = dir.join("lcov.info");
        let _ = std::fs::remove_file(&lcov);
        let mut c = Command::new(cargo);
        c.arg("llvm-cov")
            .args(LLVM_COV_FLAGS)
            .arg(&lcov)
            .current_dir(root);
        if let Some(p) = &path_env {
            c.env("PATH", p);
        }
        report(format!(
            "cargo llvm-cov {} {}",
            LLVM_COV_FLAGS.join(" "),
            lcov.display()
        ));
        c.args(workspace_args(root));
        run_streaming(&mut c, stop, &mut |l| report(l))?;
        if stop.stopped() {
            return Err("Coverage stopped.".into());
        }
        let text = std::fs::read_to_string(&lcov).map_err(|_| {
            "cargo llvm-cov wrote no report (did the tests build? see Messages).".to_string()
        })?;
        let mut cov = parse_lcov(&text, root, &|p| PathBuf::from(p));
        cov.tool = "cargo llvm-cov".into();
        cov
    } else {
        let (Some(profdata), Some(llvm_cov)) = (llvm_tool("llvm-profdata"), llvm_tool("llvm-cov"))
        else {
            return Err(NEED_LLVM_TOOLS.into());
        };
        let prof = dir.join("prof");
        let _ = std::fs::remove_dir_all(&prof);
        std::fs::create_dir_all(&prof).map_err(|e| e.to_string())?;
        let env = instrumented_env(root);
        let with_env = |c: &mut Command| {
            for (k, v) in &env {
                c.env(k, v);
            }
            if let Some(p) = &path_env {
                c.env("PATH", p);
            }
        };
        report("cargo test --no-fail-fast   (built with -C instrument-coverage into .rust-studio/coverage/target)".into());
        let mut t = Command::new(cargo);
        t.args(["test", "--no-fail-fast"])
            .args(workspace_args(root))
            .current_dir(root);
        with_env(&mut t);
        run_streaming(&mut t, stop, &mut |l| report(l))?;
        if stop.stopped() {
            return Err("Coverage stopped.".into());
        }
        let mut list = Command::new(cargo);
        list.args(["test", "--no-run", "--message-format=json"])
            .args(workspace_args(root))
            .current_dir(root);
        with_env(&mut list);
        let (json, _) = output(&mut list)?;
        let objects = test_executables(&json);
        if objects.is_empty() {
            return Err(
                "No test program was built (does the project have tests? see Messages).".into(),
            );
        }
        let raws: Vec<PathBuf> = std::fs::read_dir(&prof)
            .map_err(|e| e.to_string())?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "profraw"))
            .collect();
        if raws.is_empty() {
            return Err("The tests wrote no coverage data (did they run? see Messages).".into());
        }
        let merged = dir.join("merged.profdata");
        report(format!(
            "llvm-profdata merge -sparse ({} files)",
            raws.len()
        ));
        let mut m = Command::new(&profdata);
        m.args(["merge", "-sparse"])
            .args(&raws)
            .arg("-o")
            .arg(&merged);
        let (text, ok) = output(&mut m)?;
        if !ok {
            return Err(format!("llvm-profdata failed: {text}"));
        }
        report("llvm-cov export -format=lcov".into());
        let (lcov, ok) =
            output(Command::new(&llvm_cov).args(export_args(&merged, &objects, "lcov", false)))?;
        if !ok {
            return Err(format!("llvm-cov failed: {lcov}"));
        }
        if let Err(e) = std::fs::write(dir.join("lcov.info"), &lcov) {
            crate::workflow::report_problem(
                "Coverage",
                format!("Could not save {}: {e}", dir.join("lcov.info").display()),
            );
        }
        let mut cov = parse_lcov(&lcov, root, &|p| PathBuf::from(p));
        if let Ok((json, true)) =
            output(Command::new(&llvm_cov).args(export_args(&merged, &objects, "text", true)))
        {
            for (path, _, _, fc, ft) in parse_llvm_summary(&json) {
                if let Some(f) = cov
                    .files
                    .iter_mut()
                    .find(|f| crate::workspace::same_path(&f.path, &path))
                {
                    f.functions = Some((ft, fc));
                }
            }
        }
        cov.tool = "llvm-cov".into();
        cov
    };
    cov.retain_inside(root);
    Ok(cov)
}

/// The tests of the project in `root` with coverage inside WSL `distro`:
/// Rust with `cargo llvm-cov` there, Zig and Nim with kcov.
pub fn in_wsl(
    distro: &str,
    root: &Path,
    language: &str,
    stop: &StopFlag,
    report: &dyn Fn(String),
) -> Result<Coverage, String> {
    use crate::remote::wsl;
    const MARK: &str = "===RS-COVERAGE===";
    let map = crate::remote::PathMap::new(distro);
    let root_linux = map.remote(root);
    let name = crate::codegen::package_name(root);
    // A private directory made by the script itself (mktemp: mode 700, unpredictable name).
    let out = "\"$out\"";
    let mk = "out=$(mktemp -d \"${TMPDIR:-/tmp}/final-forge-cov.XXXXXX\") || exit 1; ";
    let script = match language {
        "rust" => format!(
            "command -v cargo-llvm-cov >/dev/null 2>&1 || {{ echo RS-NEED cargo-llvm-cov; exit 3; }}; {mk}export CARGO_TARGET_DIR={}; cargo llvm-cov {} {out}/cov.info; echo {MARK}; cat {out}/cov.info; rm -rf {out}",
            wsl::target_dir_expr(&name),
            LLVM_COV_FLAGS.join(" ")
        ),
        _ => {
            let files = test_files(root, language);
            if files.is_empty() {
                return Err(format!(
                    "No {language} file with tests was found in the project."
                ));
            }
            let mut s = format!(
                "command -v kcov >/dev/null 2>&1 || {{ echo RS-NEED kcov; exit 3; }}; {mk}"
            );
            for (i, f) in files.iter().enumerate() {
                let fl = map.remote(f);
                if language == "zig" {
                    s.push_str(&format!("zig test {} --test-cmd kcov --test-cmd --include-path={} --test-cmd {out} --test-cmd-bin; ", wsl::sh_quote(&fl), wsl::sh_quote(&root_linux)));
                } else {
                    let bin = format!("{out}/bin{i}");
                    s.push_str(&format!("nim c --debugger:native --hints:off -o:{bin} {} && kcov --include-path={} {out} {bin}; ", wsl::sh_quote(&fl), wsl::sh_quote(&root_linux)));
                }
            }
            s.push_str(&format!("echo {MARK}; f=$(ls {out}/kcov-merged/cobertura.xml 2>/dev/null || ls {out}/*/cobertura.xml 2>/dev/null | head -n1); cat \"$f\"; rc=$?; rm -rf {out}; exit $rc"));
            s
        }
    };
    let wsl_exe = wsl::wsl_exe().ok_or("WSL is not installed.")?;
    let mut cmd = Command::new(wsl_exe);
    cmd.args(wsl::script_args(distro, Some(&root_linux), &script));
    let mut after = false;
    let mut body = String::new();
    let mut need: Option<String> = None;
    run_streaming(&mut cmd, stop, &mut |l| {
        if after {
            body.push_str(&l);
            body.push('\n');
        } else if l.trim() == MARK {
            after = true;
        } else if let Some(t) = l.trim().strip_prefix("RS-NEED ") {
            need = Some(t.to_string());
        } else {
            report(map.local_text(&l));
        }
    })?;
    if stop.stopped() {
        return Err("Coverage stopped.".into());
    }
    if let Some(t) = need {
        return Err(format!(
            "{t} is not installed in WSL {distro}. {}",
            wsl::install_hint(&t)
        ));
    }
    let mut cov = if language == "rust" {
        parse_lcov(&body, root, &|p| map.local(p))
    } else {
        parse_cobertura(&body, &|p| map.local(p))
    };
    if cov.files.is_empty() {
        return Err(format!(
            "No coverage came back from WSL {distro} (see Messages)."
        ));
    }
    cov.tool = if language == "rust" {
        "cargo llvm-cov (WSL)".into()
    } else {
        "kcov (WSL)".into()
    };
    cov.retain_inside(root);
    Ok(cov)
}

/// Zig or Nim sources with tests (`test "..."` blocks; Nim's `unittest`).
pub fn test_files(root: &Path, language: &str) -> Vec<PathBuf> {
    let ext = if language == "zig" { "zig" } else { "nim" };
    let mut out = Vec::new();
    let walker = ignore::WalkBuilder::new(root).hidden(true).build();
    for e in walker.flatten() {
        let p = e.path();
        if !p.extension().is_some_and(|x| x == ext)
            || p.components().any(|c| {
                c.as_os_str() == "zig-cache"
                    || c.as_os_str() == ".zig-cache"
                    || c.as_os_str() == "zig-out"
            })
        {
            continue;
        }
        let text = std::fs::read_to_string(p).unwrap_or_default();
        let has = if language == "zig" {
            text.contains("test \"") || text.contains("test {")
        } else {
            text.contains("import unittest")
                || text.contains("import std/unittest")
                || p.file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with('t'))
                    && p.components().any(|c| c.as_os_str() == "tests")
        };
        if has {
            out.push(p.to_path_buf());
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zig_and_nim_test_files_are_found() {
        let dir = std::env::temp_dir().join(format!("rs_cov_files_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::create_dir_all(dir.join("tests")).unwrap();
        std::fs::write(
            dir.join("src/main.zig"),
            "pub fn main() void {}\ntest \"adds\" {}\n",
        )
        .unwrap();
        std::fs::write(dir.join("src/plain.zig"), "pub fn f() void {}\n").unwrap();
        std::fs::write(dir.join("tests/tmath.nim"), "import unittest\n").unwrap();
        assert_eq!(
            test_files(&dir, "zig"),
            vec![dir.join("src").join("main.zig")]
        );
        assert_eq!(
            test_files(&dir, "nim"),
            vec![dir.join("tests").join("tmath.nim")]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lines_stream_in_order() {
        let (p, a): (&str, Vec<&str>) = if cfg!(windows) {
            ("cmd", vec!["/C", "echo one&& echo two"])
        } else {
            ("sh", vec!["-c", "echo one; echo two"])
        };
        let mut lines = Vec::new();
        let code = run_streaming(Command::new(p).args(a), &StopFlag::default(), &mut |l| {
            lines.push(l.trim().to_string())
        })
        .unwrap();
        assert_eq!(code, Some(0));
        assert_eq!(lines, ["one", "two"]);
    }

    /// `cargo llvm-cov` 0.9 refuses `--ignore-run-fail` together with `--no-fail-fast` (the first already runs every test).
    #[test]
    fn the_llvm_cov_flags_do_not_ask_for_both_ways_of_running_every_test() {
        assert!(LLVM_COV_FLAGS.contains(&"--ignore-run-fail"));
        assert!(
            !LLVM_COV_FLAGS.contains(&"--no-fail-fast"),
            "{LLVM_COV_FLAGS:?}"
        );
        assert_eq!(
            LLVM_COV_FLAGS.last(),
            Some(&"--output-path"),
            "the path follows the flags"
        );
    }
}
