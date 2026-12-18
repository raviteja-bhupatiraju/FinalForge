//! The C compiler Nim needs.
//!
//! Nim turns a program into C and has a C compiler build it.  The compiler
//! is not part of Nim: on Windows the winget and zip installs of Nim have
//! none, and then everything that compiles Nim (a build, `nimble install
//! nimlangserver`) fails with `Error: invocation of external compiler
//! program failed ... Requested command not found: 'gcc.exe ...'`.  It is
//! the commonest first-run problem of Nim on Windows, so the IDE looks for
//! the compiler first ([`find`]), recognizes the failure in the output of
//! a tool ([`means_no_c_compiler`]) and says in plain words what to do
//! ([`explain`]): Tools > Install C Compiler for Nim installs MinGW-w64's
//! gcc (WinLibs) with winget (the `nim-cc` recipe of [`super::install`]).
//!
//! What counts as a compiler is the one Nim runs by default: `gcc` (`clang`
//! on macOS), found on the `PATH` or in the usual places, Nim's own
//! `dist\mingw64` among them.  A compiler Nim is configured for (`cc =` in
//! a `nim.cfg`) is the user's choice and is not questioned.
//!
//! Zig's `zig cc` also works as Nim's compiler (`--cc:clang
//! --clang.exe:<wrapper> --clang.linkerexe:<wrapper>` with a wrapper that
//! runs `zig cc "$@"`: `zig` alone does not, since Nim puts its options
//! before the `cc`), but its first compile is slow and it needs a wrapper
//! file, so it is mentioned nowhere in the IDE's messages.

use std::path::{Path, PathBuf};

use super::install::Platform;

/// The winget package of the compiler the IDE installs on Windows.
pub const WINGET_ID: &str = "BrechtSanders.WinLibs.POSIX.UCRT";
/// The manual command for Windows.
pub const WINGET_COMMAND: &str = "winget install --id BrechtSanders.WinLibs.POSIX.UCRT --exact";
/// The status bar's text while Nim has no compiler (a click installs it).
pub const MISSING_PANEL: &str = "nimlangserver: needs a C compiler - click to fix";

/// The compiler Nim runs when nothing says otherwise.
pub fn default_compiler(platform: Platform) -> &'static str {
    if platform == Platform::MacOs {
        "clang"
    } else {
        "gcc"
    }
}

/// Where the compiler was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub program: PathBuf,
    /// Its folder is on the `PATH` (else the IDE adds it for the programs it starts).
    pub on_path: bool,
}

/// The compiler `program` in `path` (the `PATH`'s folders), else in `extra` (the usual places);
/// `exists` says whether a file is there.
pub fn find_in(
    program: &str,
    platform: Platform,
    path: &[PathBuf],
    extra: &[PathBuf],
    exists: &dyn Fn(&Path) -> bool,
) -> Option<Found> {
    let file = if platform == Platform::Windows {
        format!("{program}.exe")
    } else {
        program.to_string()
    };
    let look = |dirs: &[PathBuf], on_path: bool| {
        dirs.iter()
            .map(|d| d.join(&file))
            .find(|p| exists(p))
            .map(|program| Found { program, on_path })
    };
    look(path, true).or_else(|| look(extra, false))
}

/// The usual places of a MinGW-w64 gcc on Windows, with `nim` (the compiler's program) and
/// `packages` (winget's `Packages` folder) giving two of them: Nim's own `dist\mingw64`, and
/// WinLibs as winget unpacks it.
pub fn candidate_dirs(
    nim: Option<&Path>,
    packages: Option<&Path>,
    platform: Platform,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(root) = nim.and_then(|n| n.parent()).and_then(|bin| bin.parent()) {
        for sub in [
            "dist/mingw64/bin",
            "dist/mingw32/bin",
            "mingw64/bin",
            "../mingw64/bin",
        ] {
            dirs.push(root.join(sub));
        }
    }
    if platform == Platform::Windows {
        if let Some(p) = packages {
            let mut found: Vec<PathBuf> = std::fs::read_dir(p)
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .starts_with("BrechtSanders.WinLibs")
                })
                .flat_map(|e| ["mingw64/bin", "mingw32/bin"].map(|s| e.path().join(s)))
                .collect();
            found.sort();
            dirs.extend(found);
        }
        for d in [
            "C:/msys64/ucrt64/bin",
            "C:/msys64/mingw64/bin",
            "C:/mingw64/bin",
            "C:/w64devkit/bin",
        ] {
            dirs.push(PathBuf::from(d));
        }
    }
    dirs
}

/// winget's `Packages` folder.
fn winget_packages() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(|l| {
            PathBuf::from(l)
                .join("Microsoft")
                .join("WinGet")
                .join("Packages")
        })
}

/// The usual places on this computer, for the Nim at `nim`.
pub fn usual_dirs(nim: Option<&Path>) -> Vec<PathBuf> {
    candidate_dirs(nim, winget_packages().as_deref(), Platform::current())
}

/// Whether the text of a Nim configuration file chooses the C compiler itself (`cc = vcc`,
/// `--cc:clang`, `gcc.exe = "..."`): then the default one is not needed.
pub fn config_chooses_compiler(text: &str) -> bool {
    text.lines()
        .map(|l| l.trim().to_ascii_lowercase())
        .any(|l| {
            let l = l.trim_start_matches('-');
            [
                "cc=",
                "cc ",
                "cc:",
                "gcc.exe",
                "gcc.path",
                "clang.exe",
                "clang.path",
                "vcc.exe",
                "vcc.path",
            ]
            .iter()
            .any(|p| l.starts_with(p))
        })
}

/// Whether a `nim.cfg` of the user's (or beside this Nim) chooses the compiler.
fn configured(nim: Option<&Path>) -> bool {
    let mut files: Vec<PathBuf> = Vec::new();
    if let Some(root) = nim.and_then(|n| n.parent()).and_then(|bin| bin.parent()) {
        files.push(root.join("config").join("nim.cfg"));
    }
    if let Some(h) = super::home_dir() {
        files.push(h.join(".config").join("nim").join("nim.cfg"));
    }
    if let Some(a) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
        files.push(PathBuf::from(a).join("nim").join("nim.cfg"));
    }
    files
        .iter()
        .filter_map(|f| std::fs::read_to_string(f).ok())
        .any(|t| config_chooses_compiler(&t))
}

/// The C compiler of this computer, as Nim will find it; `None`: Nim cannot build anything.
/// A configured compiler counts as found (as `Some` with an empty program).
pub fn find() -> Option<Found> {
    let nim = super::find_on_path("nim");
    let path: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    let platform = Platform::current();
    find_in(
        default_compiler(platform),
        platform,
        &path,
        &usual_dirs(nim.as_deref()),
        &|p| p.is_file(),
    )
    .or_else(|| {
        configured(nim.as_deref()).then(|| Found {
            program: PathBuf::new(),
            on_path: true,
        })
    })
}

/// Whether Nim has a C compiler here.
pub fn available() -> bool {
    find().is_some()
}

/// Puts a compiler found off the `PATH` (Nim's `dist\mingw64`, WinLibs) on the `PATH` of the IDE,
/// so that the programs it starts for Nim (builds, nimble, nimlangserver, the debugger) find it.
/// Call it on the UI thread.  Whether it changed the `PATH`.
pub fn put_on_path(found: &Found) -> bool {
    let Some(dir) = found
        .program
        .parent()
        .filter(|d| !found.on_path && !d.as_os_str().is_empty())
    else {
        return false;
    };
    let current = crate::workflow::child_env_var("PATH")
        .map(std::ffi::OsString::from)
        .unwrap_or_default();
    if std::env::split_paths(&current).any(|p| p == dir) {
        return false;
    }
    let joined = std::env::join_paths(
        std::iter::once(dir.to_path_buf()).chain(std::env::split_paths(&current)),
    );
    match joined {
        Ok(p) => {
            // XCUT-08: on Windows the environment API is thread-safe; elsewhere `setenv` races with
            // `getenv` on other threads, so the children get it through the IDE's child-env store.
            #[cfg(windows)]
            // SAFETY: the Windows environment is guarded by the system.
            unsafe {
                std::env::set_var("PATH", p)
            };
            #[cfg(not(windows))]
            crate::workflow::set_child_env("PATH", Some(p.to_string_lossy().into_owned()));
            true
        }
        Err(_) => false,
    }
}

/// Whether a line of a tool's output says that Nim found no C compiler to run.
pub fn means_no_c_compiler(line: &str) -> bool {
    let l = line.to_ascii_lowercase();
    l.contains("invocation of external compiler program failed")
        || ["gcc", "clang", "cc"].iter().any(|c| {
            l.contains(&format!("requested command not found: '{c}"))
                || l.contains(&format!("{c}: not found"))
                || l.contains(&format!("{c}: command not found"))
                || l.contains(&format!("'{c}' is not recognized"))
        })
        || (l.contains("external compiler program") && l.contains("cannot find the file specified"))
}

/// The manual way to get a compiler on `platform`: a command or two to type.
pub fn manual_commands(platform: Platform) -> Vec<String> {
    manual_commands_for(platform, &crate::sysdeps::Distro::detect())
}

/// [`manual_commands`] on Linux distribution `distro`.
pub fn manual_commands_for(platform: Platform, distro: &crate::sysdeps::Distro) -> Vec<String> {
    match platform {
        Platform::Windows => vec![WINGET_COMMAND.to_string()],
        Platform::MacOs => vec!["xcode-select --install".to_string()],
        Platform::Linux => crate::sysdeps::install_hint(&[crate::sysdeps::Dep::Compiler], distro),
    }
}

/// The plain explanation, for the Output pane: what is wrong, why, the one action, and the
/// manual way.
pub fn explain(platform: Platform) -> Vec<String> {
    explain_for(platform, &crate::sysdeps::Distro::detect())
}

/// [`explain`] on Linux distribution `distro`.
pub fn explain_for(platform: Platform, distro: &crate::sysdeps::Distro) -> Vec<String> {
    let compiler = default_compiler(platform);
    let mut lines = vec![
        format!("Nim cannot find a C compiler ({compiler}), so it cannot build programs with the default compiler or install packages such as nimlangserver."),
        "Nim turns your program into C and has a C compiler build it. The compiler is not part of Nim, and none is installed (or none is on the PATH).".to_string(),
    ];
    match platform {
        Platform::Windows => {
            lines.push("To fix it: Tools > Install C Compiler for Nim, or click the nimlangserver message in the status bar. It installs MinGW-w64 gcc (WinLibs) with winget, and Final Forge finds it by itself.".to_string());
            lines.push("Or run this in a terminal, then start Final Forge again:".to_string());
            lines.push(format!("    {WINGET_COMMAND}"));
            lines.push("Or download the MinGW-w64 build from https://nim-lang.org/install_windows.html and put its bin folder on the PATH.".to_string());
        }
        Platform::MacOs => {
            lines.push("To fix it: Tools > Install C Compiler for Nim, or click the nimlangserver message in the status bar. It starts Apple's command line tools installer.".to_string());
            lines.push("Or run this in a terminal:".to_string());
            lines.push("    xcode-select --install".to_string());
        }
        Platform::Linux => {
            lines.push("To fix it: Tools > Install C Compiler for Nim installs gcc with your system's package manager (after you click Install (administrator), your desktop asks for your password). Or run this yourself:".to_string());
            lines.extend(
                manual_commands_for(platform, distro)
                    .into_iter()
                    .map(|c| format!("    {c}")),
            );
            lines.push("Then build again.".to_string());
        }
    }
    lines
}

/// The one-line status when a build or the nimlangserver installation failed for lack of a compiler.
pub fn status_line(platform: Platform) -> String {
    match platform {
        Platform::Windows => "Nim needs a C compiler and none is installed: Tools > Install C Compiler for Nim.".to_string(),
        Platform::MacOs => "Nim needs a C compiler and none is installed: Tools > Install C Compiler for Nim (xcode-select --install).".to_string(),
        Platform::Linux => "Nim needs a C compiler and none is installed: Tools > Install C Compiler for Nim. See Output.".to_string(),
    }
}

/// The Start page's Nim row text when the compiler is missing.
pub fn start_page_text(platform: Platform) -> String {
    match platform {
        Platform::Windows => format!("no C compiler: Tools > Install C Compiler for Nim, or run: {WINGET_COMMAND}"),
        Platform::MacOs => "no C compiler: Tools > Install C Compiler for Nim, or run: xcode-select --install".to_string(),
        Platform::Linux => "no C compiler: Tools > Install C Compiler for Nim installs gcc with your package manager".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What nimble printed on a computer with Nim from winget and no gcc.
    const NIMBLE_OUTPUT: &str = r#"Installing nimlangserver...
> nimble install -y nimlangserver
      Info: using C:\Users\Lenovo\AppData\Local\Microsoft\WinGet\Packages\nim.nim_Microsoft.Winget.Source_8wekyb3d8bbwe\nim-2.2.12\bin\nim.exe for compilation
   Building testutils/ntu.exe using c backend
 Nim Output C:\Users\Lenovo\.nimble\buildtemp\testutils-0.8.2-c4a67c4ca30e1b0c7198b2912409e064e011d400\ntu.nim(61, 15) template/generic instantiation of `styledEcho` from here
        ... C:\Users\Lenovo\.nimble\buildtemp\testutils-0.8.2-c4a67c4ca30e1b0c7198b2912409e064e011d400\ntu.nim(62, 33) Warning: binary is deprecated [Deprecated]
        ... Error: invocation of external compiler program failed. The system cannot find the file specified.
        ... Additional info: Requested command not found: 'gcc.exe -c  -w -fmax-errors=3 -mno-ms-bitfields -fno-strict-aliasing -DWIN32_LEAN_AND_MEAN -O3 -fno-ident -fno-math-errno   -IC:\Users\Lenovo\AppData\Local\Microsoft\WinGet\Packages\nim.nim_Microsoft.Winget.Source_8wekyb3d8bbwe\nim-2.2.12\lib -o C:\Users\Lenovo\nimcache\ntu_r\@psystem@sexceptions.nim.c.o C:\Users\Lenovo\nimcache\ntu_r\@psystem@sexceptions.nim.c'. OS error: 2
       Tip: 100 messages have been suppressed, use --verbose to show them.
build.nim(176)           buildFromDir
    Error:  Build failed for the package: testutils
Could not install nimlangserver: nimble failed (exit code: 1)"#;

    #[test]
    fn the_failure_of_nimble_without_gcc_is_recognised() {
        let hits: Vec<&str> = NIMBLE_OUTPUT
            .lines()
            .filter(|l| means_no_c_compiler(l))
            .collect();
        assert_eq!(hits.len(), 2, "{hits:?}");
        assert!(hits[0].contains("invocation of external compiler program failed"));
        assert!(hits[1].contains("Requested command not found: 'gcc.exe"));
    }

    #[test]
    fn other_nim_output_is_not_taken_for_a_missing_compiler() {
        for line in [
            "Hint: /tmp/h [Exec]",
            "Error: execution of an external compiler program 'gcc -c -w' failed with exit code: 1",
            "unit1.nim(3, 5) Error: undeclared identifier: 'x'",
            "main.nim(1, 8) Error: cannot open file: missing",
            "   Compiling ccl v0.1.0",
            "Error: Build failed for the package: testutils",
        ] {
            assert!(!means_no_c_compiler(line), "{line}");
        }
        // Other ways a shell says it.
        assert!(means_no_c_compiler("sh: 1: gcc: not found"));
        assert!(means_no_c_compiler("/bin/sh: gcc: command not found"));
        assert!(means_no_c_compiler(
            "'gcc' is not recognized as an internal or external command"
        ));
    }

    fn files(set: &'static [&str]) -> impl Fn(&Path) -> bool {
        move |p: &Path| set.iter().any(|f| Path::new(f) == p)
    }

    #[test]
    fn the_compiler_is_looked_for_on_the_path_then_in_the_usual_places() {
        let path = vec![PathBuf::from("/usr/bin")];
        let extra = vec![PathBuf::from("/nim/dist/mingw64/bin")];
        let on_path = find_in(
            "gcc",
            Platform::Linux,
            &path,
            &extra,
            &files(&["/usr/bin/gcc"]),
        )
        .unwrap();
        assert_eq!(
            on_path,
            Found {
                program: PathBuf::from("/usr/bin/gcc"),
                on_path: true
            }
        );
        let off_path = find_in(
            "gcc",
            Platform::Linux,
            &path,
            &extra,
            &files(&["/nim/dist/mingw64/bin/gcc"]),
        )
        .unwrap();
        assert!(!off_path.on_path);
        assert_eq!(
            find_in("gcc", Platform::Linux, &path, &extra, &files(&[])),
            None
        );
        // Windows programs end in .exe; macOS uses clang.
        let win = vec![PathBuf::from("C:/tools/bin")];
        assert!(
            find_in(
                "gcc",
                Platform::Windows,
                &win,
                &[],
                &files(&["C:/tools/bin/gcc.exe"])
            )
            .is_some()
        );
        assert_eq!(default_compiler(Platform::MacOs), "clang");
        assert_eq!(default_compiler(Platform::Windows), "gcc");
    }

    #[test]
    fn nims_own_mingw_and_winlibs_are_among_the_usual_places() {
        let dir = std::env::temp_dir().join(format!("rs-nimcc-{}", std::process::id()));
        let packages = dir.join("Packages");
        std::fs::create_dir_all(
            packages
                .join("BrechtSanders.WinLibs.POSIX.UCRT_Microsoft.Winget.Source_8wekyb3d8bbwe")
                .join("mingw64")
                .join("bin"),
        )
        .unwrap();
        std::fs::create_dir_all(packages.join("nim.nim_Microsoft.Winget.Source_8wekyb3d8bbwe"))
            .unwrap();
        let nim = PathBuf::from("C:/nim-2.2.12/bin/nim.exe");
        let dirs = candidate_dirs(Some(&nim), Some(&packages), Platform::Windows);
        assert!(
            dirs.contains(&PathBuf::from("C:/nim-2.2.12/dist/mingw64/bin")),
            "{dirs:?}"
        );
        assert!(
            dirs.iter()
                .any(|d| d.to_string_lossy().contains("WinLibs") && d.ends_with("mingw64/bin")),
            "{dirs:?}"
        );
        assert!(
            !dirs
                .iter()
                .any(|d| d.to_string_lossy().contains("nim.nim_")),
            "only WinLibs' folders"
        );
        // Elsewhere there is no WinLibs and no msys.
        let linux = candidate_dirs(None, Some(&packages), Platform::Linux);
        assert!(linux.is_empty(), "{linux:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_configured_compiler_is_the_users_choice() {
        assert!(config_chooses_compiler("# my settings\ncc = vcc\n"));
        assert!(config_chooses_compiler("--cc:clang\n"));
        assert!(config_chooses_compiler(
            "  gcc.exe = \"D:\\tools\\gcc.exe\"\n"
        ));
        assert!(!config_chooses_compiler(
            "# cc = gcc is the default\n--hint[Processing]:off\n"
        ));
        assert!(!config_chooses_compiler(""));
    }

    #[test]
    fn a_compiler_off_the_path_goes_on_the_ides_path() {
        let dir = std::env::temp_dir().join(format!("rs-nimcc-path-{}", std::process::id()));
        let found = Found {
            program: dir.join("gcc.exe"),
            on_path: false,
        };
        assert!(put_on_path(&found));
        let path = crate::workflow::child_env_var("PATH")
            .map(std::ffi::OsString::from)
            .unwrap_or_default();
        assert_eq!(std::env::split_paths(&path).next(), Some(dir.clone()));
        // Once.
        assert!(!put_on_path(&found));
        // A compiler already on the PATH, or a configured one, changes nothing.
        assert!(!put_on_path(&Found {
            program: dir.join("gcc.exe"),
            on_path: true
        }));
        assert!(!put_on_path(&Found {
            program: PathBuf::new(),
            on_path: true
        }));
        // Put the PATH back.
        let rest: Vec<PathBuf> = std::env::split_paths(&path).skip(1).collect();
        let rest = std::env::join_paths(rest).unwrap();
        #[cfg(windows)]
        unsafe {
            std::env::set_var("PATH", rest)
        };
        #[cfg(not(windows))]
        crate::workflow::set_child_env("PATH", Some(rest.to_string_lossy().into_owned()));
    }

    #[test]
    fn the_explanation_says_what_to_do_and_the_manual_way() {
        let win = explain(Platform::Windows).join("\n");
        for part in [
            "C compiler (gcc)",
            "Tools > Install C Compiler for Nim",
            "status bar",
            WINGET_COMMAND,
            "nim-lang.org/install_windows",
        ] {
            assert!(win.contains(part), "{part}\n{win}");
        }
        let rel = |t: &str| {
            crate::sysdeps::Distro::from_release(
                &crate::sysdeps::distro::OsRelease::parse(t),
                Default::default(),
            )
        };
        let linux = explain_for(Platform::Linux, &rel("ID=debian\n")).join("\n");
        assert!(
            linux.contains("sudo apt install build-essential"),
            "{linux}"
        );
        assert!(
            explain_for(Platform::Linux, &rel("ID=arch\n"))
                .join("\n")
                .contains("sudo pacman -S --needed base-devel")
        );
        assert!(
            explain(Platform::MacOs)
                .join("\n")
                .contains("xcode-select --install")
        );
        assert!(status_line(Platform::Windows).contains("Install C Compiler for Nim"));
        assert!(start_page_text(Platform::Windows).contains(WINGET_ID));
    }
}
