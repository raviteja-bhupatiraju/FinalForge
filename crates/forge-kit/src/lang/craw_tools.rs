//! The Craw tools: one executable, `craw`, whose modes `craw repl`, `craw lsp` and `craw dap` are the
//! interpreter, the language server and the debug adapter. Before, these were the executables
//! `crawler`, `craw-lsp` and `craw-dap`, which an older Craw folder still has beside a `craw` that knows
//! no modes. Which program runs a mode, and with which leading arguments, is decided here:
//!
//! * no former executable beside the `craw` found: `craw <mode>` (nothing is run to decide);
//! * a former executable beside it: the `craw` is asked once (per binary) whether it knows modes
//!   (`craw repl --capabilities` answers with JSON); yes (a new `craw` beside stale copies, as in a
//!   Craw build folder): `craw <mode>`; no, or no answer: the older Craw's own executable;
//! * no `craw`: the former executable, when there is one.

use std::path::{Path, PathBuf};

/// A tool the `craw` executable runs as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Repl,
    Lsp,
    Dap,
}

impl Mode {
    /// The first argument that selects it: `craw lsp`.
    pub fn word(self) -> &'static str {
        match self {
            Mode::Repl => "repl",
            Mode::Lsp => "lsp",
            Mode::Dap => "dap",
        }
    }

    /// The executable it was before (`craw-lsp`).
    pub fn legacy_name(self) -> &'static str {
        match self {
            Mode::Repl => "crawler",
            Mode::Lsp => "craw-lsp",
            Mode::Dap => "craw-dap",
        }
    }

    /// How messages name it: `craw lsp`.
    pub fn command(self) -> &'static str {
        match self {
            Mode::Repl => "craw repl",
            Mode::Lsp => "craw lsp",
            Mode::Dap => "craw dap",
        }
    }
}

/// Whether a former executable is beside `craw` (`exists` says whether a file is there): then `craw`
/// may be an older Craw's, without modes.
pub fn has_former_tools_beside(craw: &Path, exists: impl Fn(&Path) -> bool) -> bool {
    let suffix = craw
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    [Mode::Repl, Mode::Lsp, Mode::Dap]
        .iter()
        .any(|m| exists(&craw.with_file_name(format!("{}{suffix}", m.legacy_name()))))
}

/// The program that runs a mode, from the `craw` found and the mode's former executable found (see the
/// module's rule): `craw`, unless a former executable is beside it ([`has_former_tools_beside`]) and
/// `knows_modes` says it has no modes, or no `craw` is found: then the former executable.
pub fn choose(
    craw: Option<PathBuf>,
    legacy: Option<PathBuf>,
    exists: impl Fn(&Path) -> bool,
    knows_modes: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    match craw {
        Some(c) if !has_former_tools_beside(&c, exists) || knows_modes(&c) => Some(c),
        _ => legacy,
    }
}

/// The leading arguments `program` needs to run `mode`: the mode word for `craw` (`craw.exe`, or a
/// `craw.cmd` / `craw.bat` wrapper, any case), none for a former executable or any other program.
pub fn mode_args(program: &Path, mode: Mode) -> Vec<String> {
    let text = program.to_string_lossy();
    let file = text
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let stem = [".exe", ".cmd", ".bat"]
        .iter()
        .find_map(|e| file.strip_suffix(e))
        .unwrap_or(&file);
    if stem == "craw" {
        vec![mode.word().to_string()]
    } else {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Folders and the files in them.
    type Dirs<'a> = &'a [(&'a str, &'a [&'a str])];
    /// The folders, the mode, the executable suffix, whether their `craw` knows modes (answers
    /// `craw repl --capabilities`) and the program and arguments wanted.
    type Case<'a> = (
        Dirs<'a>,
        Mode,
        &'a str,
        bool,
        Option<(&'a str, &'a [&'a str])>,
    );

    /// What the search finds for tool `name` when `dirs` hold these files (`suffix`: `.exe` on Windows).
    fn found(dirs: Dirs, name: &str, suffix: &str) -> Option<PathBuf> {
        let file = format!("{name}{suffix}");
        dirs.iter()
            .find(|(_, files)| files.contains(&file.as_str()))
            .map(|(d, _)| Path::new(d).join(&file))
    }

    fn exists(dirs: Dirs, path: &Path) -> bool {
        dirs.iter()
            .any(|(d, files)| files.iter().any(|f| Path::new(d).join(f) == path))
    }

    /// The program and arguments for `mode`, and how often the probe ran.
    fn command(
        dirs: Dirs,
        mode: Mode,
        suffix: &str,
        knows: bool,
    ) -> (Option<(PathBuf, Vec<String>)>, usize) {
        let probes = std::cell::Cell::new(0);
        let program = choose(
            found(dirs, "craw", suffix),
            found(dirs, mode.legacy_name(), suffix),
            |p| exists(dirs, p),
            |_| {
                probes.set(probes.get() + 1);
                knows
            },
        );
        let found = program.map(|p| {
            let args = mode_args(&p, mode);
            (p, args)
        });
        (found, probes.get())
    }

    #[test]
    fn the_files_found_choose_the_program_and_its_mode_argument() {
        let new_unix: &[&str] = &["craw"];
        let old_unix: &[&str] = &["craw", "crawler", "craw-lsp", "craw-dap"];
        let new_win: &[&str] = &["craw.exe", "ui.craw", "ccl.dll"];
        let old_win: &[&str] = &["craw.exe", "crawler.exe", "craw-lsp.exe", "craw-dap.exe"];
        let legacy_only: &[&str] = &["craw-lsp"];
        // An older Craw installed without its debug adapter.
        let old_partial: &[&str] = &["craw", "crawler", "craw-lsp"];
        // A `craw` beside a copy named after a former executable.
        let with_copy: &[&str] = &["craw", "crawler"];
        // `knows`: the `craw` answers `craw repl --capabilities` (false also stands for a failed or
        // timed-out probe).
        let cases: &[Case] = &[
            (
                &[("/t", new_unix)],
                Mode::Lsp,
                "",
                false,
                Some(("/t/craw", &["lsp"])),
            ),
            (
                &[("/t", new_unix)],
                Mode::Dap,
                "",
                false,
                Some(("/t/craw", &["dap"])),
            ),
            (
                &[("/t", new_unix)],
                Mode::Repl,
                "",
                false,
                Some(("/t/craw", &["repl"])),
            ),
            // An older Craw: its `craw` does not answer, so its own tools run.
            (
                &[("/t", old_unix)],
                Mode::Lsp,
                "",
                false,
                Some(("/t/craw-lsp", &[])),
            ),
            (
                &[("/t", old_unix)],
                Mode::Dap,
                "",
                false,
                Some(("/t/craw-dap", &[])),
            ),
            (
                &[("/t", old_unix)],
                Mode::Repl,
                "",
                false,
                Some(("/t/crawler", &[])),
            ),
            // A new `craw` beside stale former executables (a Craw build folder): `craw`, with its mode.
            (
                &[("/t", old_unix)],
                Mode::Lsp,
                "",
                true,
                Some(("/t/craw", &["lsp"])),
            ),
            (
                &[("/t", old_unix)],
                Mode::Dap,
                "",
                true,
                Some(("/t/craw", &["dap"])),
            ),
            (
                &[("/t", old_unix)],
                Mode::Repl,
                "",
                true,
                Some(("/t/craw", &["repl"])),
            ),
            (
                &[("/t", legacy_only)],
                Mode::Lsp,
                "",
                false,
                Some(("/t/craw-lsp", &[])),
            ),
            (&[("/t", legacy_only)], Mode::Repl, "", false, None),
            (&[("/t", old_partial)], Mode::Dap, "", false, None),
            (
                &[("/t", old_partial), ("/o", &["craw-dap"])],
                Mode::Dap,
                "",
                false,
                Some(("/o/craw-dap", &[])),
            ),
            (
                &[("/t", with_copy)],
                Mode::Repl,
                "",
                false,
                Some(("/t/crawler", &[])),
            ),
            (&[("/t", with_copy)], Mode::Lsp, "", false, None),
            (
                &[("/t", with_copy)],
                Mode::Lsp,
                "",
                true,
                Some(("/t/craw", &["lsp"])),
            ),
            (&[("/t", &[])], Mode::Lsp, "", false, None),
            (&[("/t", new_unix)], Mode::Lsp, ".exe", false, None),
            (
                &[("C:/app/craw", new_win)],
                Mode::Lsp,
                ".exe",
                false,
                Some(("C:/app/craw/craw.exe", &["lsp"])),
            ),
            (
                &[("C:/app/craw", new_win)],
                Mode::Repl,
                ".exe",
                false,
                Some(("C:/app/craw/craw.exe", &["repl"])),
            ),
            (
                &[("C:/app/craw", old_win)],
                Mode::Dap,
                ".exe",
                false,
                Some(("C:/app/craw/craw-dap.exe", &[])),
            ),
            (
                &[("C:/app/craw", old_win)],
                Mode::Repl,
                ".exe",
                false,
                Some(("C:/app/craw/crawler.exe", &[])),
            ),
            (
                &[("C:/Code/Craw/target/release", old_win)],
                Mode::Dap,
                ".exe",
                true,
                Some(("C:/Code/Craw/target/release/craw.exe", &["dap"])),
            ),
            // A new `craw` here, an older `cargo install` there: the new one, with its mode.
            (
                &[("/app/craw", new_unix), ("/home/u/.cargo/bin", old_unix)],
                Mode::Lsp,
                "",
                false,
                Some(("/app/craw/craw", &["lsp"])),
            ),
            (
                &[("/a", &["crawler"]), ("/b", new_unix)],
                Mode::Repl,
                "",
                false,
                Some(("/b/craw", &["repl"])),
            ),
        ];
        for (dirs, mode, suffix, knows, want) in cases {
            let want = want.map(|(p, a)| {
                (
                    PathBuf::from(p),
                    a.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
                )
            });
            assert_eq!(
                command(dirs, *mode, suffix, *knows).0,
                want,
                "{dirs:?} {mode:?} {suffix:?} {knows}"
            );
        }
    }

    #[test]
    fn the_probe_runs_only_for_a_craw_with_former_executables_beside_it() {
        let cases: &[(Dirs, usize)] = &[
            (&[("/t", &["craw"])], 0),
            (&[("/t", &["craw"]), ("/o", &["craw", "craw-lsp"])], 0),
            (&[("/t", &["craw-lsp"])], 0),
            (&[("/t", &["craw", "craw-dap"])], 1),
            (&[("/t", &["craw", "crawler", "craw-lsp", "craw-dap"])], 1),
        ];
        for (dirs, probes) in cases {
            for knows in [false, true] {
                assert_eq!(
                    command(dirs, Mode::Lsp, "", knows).1,
                    *probes,
                    "{dirs:?} {knows}"
                );
            }
        }
    }

    #[test]
    fn only_craw_by_name_takes_the_mode_word() {
        let cases: &[(&str, Mode, &[&str])] = &[
            ("/t/craw", Mode::Lsp, &["lsp"]),
            (r"C:\Craw\CRAW.EXE", Mode::Dap, &["dap"]),
            ("craw.exe", Mode::Repl, &["repl"]),
            ("/t/craw-lsp", Mode::Lsp, &[]),
            ("/t/crawler", Mode::Repl, &[]),
            ("/t/my-server.sh", Mode::Lsp, &[]),
            (r"C:\Tools\craw.cmd", Mode::Lsp, &["lsp"]),
            ("C:/Tools/CRAW.BAT", Mode::Repl, &["repl"]),
            ("/t/craw.sh", Mode::Lsp, &[]),
            ("/t/craw-lsp.cmd", Mode::Lsp, &[]),
        ];
        for (program, mode, want) in cases {
            assert_eq!(mode_args(Path::new(program), *mode), *want, "{program}");
        }
    }

    #[test]
    fn modes_have_their_word_former_name_and_command() {
        assert_eq!(
            [Mode::Repl, Mode::Lsp, Mode::Dap].map(|m| (m.word(), m.legacy_name(), m.command())),
            [
                ("repl", "crawler", "craw repl"),
                ("lsp", "craw-lsp", "craw lsp"),
                ("dap", "craw-dap", "craw dap")
            ]
        );
    }
}
