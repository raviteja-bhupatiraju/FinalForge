//! Faster Debug builds of Nim programs (Release builds are left as they are):
//!
//! * `nim c` itself in place of `nimble build` when nimble would only call the compiler: the
//!   `.nimble` file has plain fields, one program and no requirement but Nim ([`plain_package`]).
//!   nimble spends about 2.5 s resolving `requires "nim"` before every build. The command line is
//!   the one nimble runs ([`nim_args`]), so the program is the same file. A compile that cannot
//!   find a module ([`missing_module`]) is done again by nimble, which knows the packages.
//! * CCL's C library linked as a shared library (`-d:cclDynamic`, `bindings/nim/ccl.nim`) when the
//!   project's runtime has it ([`ccl_link`]): the link takes 0.06 s instead of 1.4 s and the program
//!   is 0.5 MB instead of 10. Linux finds the library through the rpath; on Windows the DLL is
//!   copied beside the program ([`files_beside`]), which also lets it start from Explorer.

use std::path::{Path, PathBuf};

use super::capi::{DLL_IMPLIB_NAME, DLL_NAME};
use super::install::Platform;

/// What a direct compile needs from the `.nimble` file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    pub version: String,
    pub src_dir: String,
    pub bin: String,
}

/// The fields nimble reads for packaging or for the build's paths, and nothing else.
const PLAIN_FIELDS: &[&str] = &[
    "version",
    "author",
    "description",
    "license",
    "srcdir",
    "bindir",
    "bin",
    "skipdirs",
    "skipfiles",
    "skipext",
    "installdirs",
    "installfiles",
    "installext",
];

/// The package of `text` (a `.nimble` file) when `nimble build` would only call the compiler:
/// every line a comment or a plain field whose value is a string or a list of strings (a comment
/// may follow), one program (`bin`), and no requirement but Nim.  A task, a hook, `namedBin`, a
/// backend, any other code or any other kind of value keeps nimble.
pub fn plain_package(text: &str) -> Option<Package> {
    let mut fields = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("requires")
            && rest.starts_with([' ', '\t', '('])
        {
            if !requires_only_nim(rest)? {
                return None;
            }
            continue;
        }
        let (key, value) = line.split_once('=')?;
        let key = nim_ident(key.trim());
        if !PLAIN_FIELDS.contains(&key.as_str()) {
            return None;
        }
        let value = match value.trim_start().strip_prefix("@[") {
            Some(list) => Value::List(strings(list, Some(']'))?),
            None => Value::One(string_value(value)?),
        };
        fields.push((key, value));
    }
    let field = |k: &str| fields.iter().find(|(f, _)| f == k).map(|(_, v)| v);
    let Some(Value::List(bins)) = field("bin") else {
        return None;
    };
    let [bin] = bins.as_slice() else {
        return None;
    };
    if bin.is_empty() || bin.contains(['/', '\\']) {
        return None;
    }
    let Some(Value::One(version)) = field("version").filter(|v| **v != Value::One(String::new()))
    else {
        return None;
    };
    let src_dir = match field("srcdir") {
        None => String::new(),
        Some(Value::One(s)) => s.clone(),
        Some(Value::List(_)) => return None,
    };
    Some(Package {
        version: version.clone(),
        src_dir,
        bin: bin.clone(),
    })
}

/// A plain field's value: a string or a list of strings (`@["a", "b"]`).
#[derive(PartialEq)]
enum Value {
    One(String),
    List(Vec<String>),
}

/// Nim compares identifiers without case (after the first letter) and underscores.
fn nim_ident(s: &str) -> String {
    s.chars()
        .filter(|c| *c != '_')
        .collect::<String>()
        .to_ascii_lowercase()
}

/// Whether a build with `extra` flags is a Release build (optimized: it keeps nimble and the
/// static link).
pub fn is_release_build(extra: &[&str]) -> bool {
    extra.iter().any(|f| {
        matches!(
            *f,
            "-d:release" | "-d:danger" | "--opt:speed" | "--opt:size"
        )
    })
}

/// The text of the plain string `"..."` that starts `s`, and what follows it; `None` for any
/// other kind of string (triple-quoted, with escapes) or none.
fn string_at(s: &str) -> Option<(&str, &str)> {
    let rest = s.strip_prefix('"')?;
    if rest.starts_with("\"\"") {
        return None;
    }
    let end = rest.find('"')?;
    let text = &rest[..end];
    (!text.contains('\\')).then_some((text, &rest[end + 1..]))
}

/// Whether `s` is the end of a line: nothing, or a comment.
fn is_end(s: &str) -> bool {
    let s = s.trim_start();
    s.is_empty() || s.starts_with('#')
}

/// A field's value when it is one plain string (a comment may follow): `"src"   # c` is `src`.
pub fn string_value(value: &str) -> Option<String> {
    let (text, after) = string_at(value.trim_start())?;
    is_end(after).then(|| text.to_string())
}

/// Plain strings separated by commas, up to `close` (`]`, `)`; `None`: the end of the line), and
/// then the end of the line.
fn strings(mut rest: &str, close: Option<char>) -> Option<Vec<String>> {
    let mut out = Vec::new();
    loop {
        let (text, after) = string_at(rest.trim_start())?;
        out.push(text.to_string());
        let after = after.trim_start();
        if let Some(next) = after.strip_prefix(',') {
            rest = next;
            continue;
        }
        let after = match close {
            Some(c) => after.strip_prefix(c)?,
            None => after,
        };
        return is_end(after).then_some(out);
    }
}

/// Whether the rest of a `requires` line names Nim and nothing else (`None`: it is not a plain
/// list of strings).
fn requires_only_nim(rest: &str) -> Option<bool> {
    let rest = rest.trim_start();
    let reqs = match rest.strip_prefix('(') {
        Some(inner) => strings(inner, Some(')'))?,
        None => strings(rest, None)?,
    };
    Some(reqs.iter().all(|r| {
        let name: String = r
            .trim()
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        name.eq_ignore_ascii_case("nim")
    }))
}

/// `nim c` as nimble (0.24) runs it for the package's program (`nimble build --verbose` shows it):
/// nimble's own `-d:release` (it always passes it) first, then the build's `flags`, the package
/// version, its source folder on the path, the program and the main module.
pub fn nim_args(dir: &Path, pkg: &Package, exe: &Path, flags: &[String]) -> Vec<String> {
    let src = match pkg.src_dir.as_str() {
        "" | "." => dir.to_path_buf(),
        s => dir.join(s),
    };
    let head = ["c", "--colors:off", "--noNimblePath", "-d:release"].map(str::to_string);
    head.into_iter()
        .chain(flags.iter().cloned())
        .chain([
            format!("-d:NimblePkgVersion={}", pkg.version),
            format!("--path:{}", src.display()),
            format!("-o:{}", exe.display()),
            src.join(format!("{}.nim", pkg.bin)).display().to_string(),
        ])
        .collect()
}

/// What a build runs, with its arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Compile {
    Nim { nim: PathBuf, args: Vec<String> },
    Nimble(Vec<String>),
}

/// The compile of the package in `dir` (`text` its `.nimble` file) to `exe` with `flags` (the
/// build's and the C compiler's) and CCL linked as `link`: `nim c` for a Debug build of a plain
/// package when Nim is found (`nim`), `nimble build` otherwise.
pub fn compile(
    dir: &Path,
    text: &str,
    exe: &Path,
    release: bool,
    nim: Option<&Path>,
    flags: &[String],
    link: CclLink,
) -> Compile {
    match (plain_package(text).filter(|_| !release), nim) {
        (Some(pkg), Some(nim)) => {
            let flags: Vec<String> = flags.iter().cloned().chain(link_switches(link)).collect();
            Compile::Nim {
                nim: nim.to_path_buf(),
                args: nim_args(dir, &pkg, exe, &flags),
            }
        }
        _ => Compile::Nimble(nimble_args(flags, link)),
    }
}

/// `nimble build` with `flags` and CCL linked as `link`.
pub fn nimble_args(flags: &[String], link: CclLink) -> Vec<String> {
    std::iter::once("build".to_string())
        .chain(flags.iter().cloned())
        .chain(link_switches(link))
        .collect()
}

/// Whether a line of a direct compile says an imported module was not found (`cannot open file:
/// x`): nimble may know its package.  A missing main module is another error (`cannot open
/// '<file>'`), which nimble would report as well.
pub fn missing_module(line: &str) -> bool {
    line.contains("Error: cannot open file:")
}

/// How a program links CCL's C library.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CclLink {
    /// The static library: a program that needs nothing beside it (Release, and the fallback).
    Static,
    /// The shared library (Debug builds): a fast link and a small program.
    Shared,
}

/// The files of the shared library in the runtime's `lib` folder a shared link needs: Windows
/// links the DLL through its import library; none where it is not supported (macOS).
pub fn shared_files(lib_dir: &Path, platform: Platform) -> Vec<PathBuf> {
    match platform {
        Platform::Linux => vec![lib_dir.join("libccl.so")],
        Platform::Windows => vec![
            lib_dir.join("dll").join(DLL_NAME),
            lib_dir.join("dll").join(DLL_IMPLIB_NAME),
        ],
        Platform::MacOs => Vec::new(),
    }
}

/// The link of a build: shared for a Debug build when the runtime's binding knows the define
/// (`binding`, an older runtime's does not) and every one of `files` ([`shared_files`]) is
/// `present`, static otherwise.
pub fn ccl_link(
    release: bool,
    binding: bool,
    files: &[PathBuf],
    present: impl Fn(&Path) -> bool,
) -> CclLink {
    if !release && binding && !files.is_empty() && files.iter().all(|f| present(f)) {
        CclLink::Shared
    } else {
        CclLink::Static
    }
}

/// The compiler switches of `link` (`bindings/nim/ccl.nim` reads the define).
pub fn link_switches(link: CclLink) -> Vec<String> {
    match link {
        CclLink::Static => Vec::new(),
        CclLink::Shared => vec!["-d:cclDynamic".to_string()],
    }
}

/// The files that go beside the program `exe` for it to start (from where, to where): the DLL on
/// Windows when it is linked; Linux finds the shared library through the rpath.
pub fn files_beside(
    link: CclLink,
    lib_dir: &Path,
    exe: &Path,
    platform: Platform,
) -> Vec<(PathBuf, PathBuf)> {
    match (link, platform, exe.parent()) {
        (CclLink::Shared, Platform::Windows, Some(out)) => {
            vec![(lib_dir.join("dll").join(DLL_NAME), out.join(DLL_NAME))]
        }
        _ => Vec::new(),
    }
}

/// The Output pane's line about the build: how it compiles and how it links CCL (`None`: no CCL).
pub fn build_line(direct: bool, link: Option<CclLink>) -> String {
    let compile = if direct {
        "nim c (the package needs nothing from nimble)"
    } else {
        "nimble build"
    };
    let link = match link {
        None => "",
        Some(CclLink::Shared) => ", CCL linked as a shared library",
        Some(CclLink::Static) => ", CCL linked statically",
    };
    format!("Debug build: {compile}{link}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const FORM_NIMBLE: &str = "# Package\n\nversion       = \"0.1.0\"\nauthor        = \"Jo\"\ndescription   = \"A program made with Final Forge\"\nlicense       = \"MIT\"\nsrcDir        = \"src\"\nbinDir        = \"bin\"\nbin           = @[\"project1\"]\n\n# Dependencies\n\nrequires \"nim >= 2.0.0\"\n";

    #[test]
    fn a_package_that_needs_only_nim_is_compiled_directly() {
        let pkg = plain_package(FORM_NIMBLE).expect("the IDE's own .nimble is plain");
        assert_eq!(
            pkg,
            Package {
                version: "0.1.0".into(),
                src_dir: "src".into(),
                bin: "project1".into()
            }
        );
        let crlf = FORM_NIMBLE.replace('\n', "\r\n");
        assert_eq!(plain_package(&crlf), Some(pkg.clone()));
        let spelled =
            "version = \"1.2\"\nsrc_dir = \".\"\nBin = @[\"app\"]\nrequires(\"Nim >= 1.6\")\n";
        assert_eq!(
            plain_package(spelled),
            Some(Package {
                version: "1.2".into(),
                src_dir: ".".into(),
                bin: "app".into()
            })
        );
        assert!(
            plain_package("version = \"1\"\nbin = @[\"a\"]\n").is_some(),
            "no requires at all"
        );
        let commented = "version = \"0.1.0\" # v\nsrcDir = \"src\"   # where\n\tbin\t=\t@[\"project1\"] # the program\r\nrequires \"nim >= 2.0.0\" # the compiler\ndescription = \"a # b\"\n";
        assert_eq!(
            plain_package(commented),
            Some(pkg.clone()),
            "comments after the values"
        );
    }

    #[test]
    fn values_are_plain_strings_or_nimble_is_kept() {
        let with = |line: &str| plain_package(&format!("bin = @[\"p\"]\n{line}\n"));
        for (line, src) in [
            ("version = \"1\"\nsrcDir = \"src\"   # c", "src"),
            ("version = \"1\"\nsrcDir = \"a # b\"", "a # b"),
            ("version = \"1\"\nsrcDir=\"src\"#c", "src"),
            ("version = \"1\"\r\nsrcDir = \"src\"\r", "src"),
            ("\tversion = \"1\"\t\n\tsrcDir\t= \"src\"\t", "src"),
            ("version = \"1\"\nsrcDir = \"\"", ""),
        ] {
            assert_eq!(
                with(line).map(|p| p.src_dir),
                Some(src.to_string()),
                "{line:?}"
            );
        }
        for line in [
            "version = '1'",
            "version = \"\"\"1\"\"\"",
            "version = r\"1\"",
            "version = \"1\\n\"",
            "version = \"1\" & \"2\"",
            "version = \"1\" x",
            "version = \"1",
            "version = 1",
            "version = \"1\"\nsrcDir = \"src\", \"b\"",
            "version = \"1\"\nsrcDir = @[\"src\"]",
            "version = \"1\"\nrequires \"nim\" & x",
            "version = \"1\"\nrequires(\"nim\"",
            "version = \"1\"\nrequires \"nim\" \"x\"",
            "version = \"1\"\nauthor = someone",
        ] {
            assert_eq!(with(line), None, "{line:?}");
        }
        let bins = |v: &str| plain_package(&format!("version = \"1\"\nbin = {v}\n")).map(|p| p.bin);
        assert_eq!(bins("@[\"p\"]  # c"), Some("p".into()));
        assert_eq!(bins("@[ \"p\" ]"), Some("p".into()));
        for odd in ["@[\"p\"] x", "@[\"p\"", "@['p']", "\"p\"", "@[\"p\",]"] {
            assert_eq!(bins(odd), None, "{odd}");
        }
        assert_eq!(string_value("  \"bin\" # out"), Some("bin".into()));
        assert_eq!(string_value("@[\"bin\"]"), None);
    }

    #[test]
    fn release_is_told_by_its_flags() {
        for release in [
            &["-d:release"][..],
            &["-d:danger"],
            &["--opt:speed"],
            &["--opt:size"],
        ] {
            assert!(is_release_build(release), "{release:?}");
        }
        for debug in [&[][..], &crate::lang::nim_debug::DEBUG_FLAGS[..]] {
            assert!(!is_release_build(debug), "{debug:?}");
        }
    }

    #[test]
    fn nimble_is_kept_for_dependencies_tasks_and_other_programs() {
        for (why, extra) in [
            ("a package", "requires \"nimpy >= 0.2.0\"\n"),
            ("one of two", "requires \"nim >= 2.0\", \"jester\"\n"),
            ("a url", "requires \"https://github.com/x/y\"\n"),
            ("computed", "requires deps\n"),
            ("a task", "task test, \"Runs it\":\n  exec \"x\"\n"),
            ("a hook", "before build:\n  echo 1\n"),
            ("a backend", "backend = \"cpp\"\n"),
            ("namedBin", "namedBin[\"a\"] = \"a.so\"\n"),
            ("code", "when defined(windows):\n  discard\n"),
            ("an import", "import std/os\n"),
        ] {
            assert_eq!(
                plain_package(&format!("{FORM_NIMBLE}{extra}")),
                None,
                "{why}"
            );
        }
        for bins in ["bin = @[\"a\", \"b\"]", "bin = @[]", "bin = @[\"tools/a\"]"] {
            let text = FORM_NIMBLE.replace("bin           = @[\"project1\"]", bins);
            assert_eq!(plain_package(&text), None, "{bins}");
        }
        let library = FORM_NIMBLE.replace("bin           = @[\"project1\"]\n", "");
        assert_eq!(plain_package(&library), None, "no program");
        let unversioned = FORM_NIMBLE.replace("version       = \"0.1.0\"\n", "");
        assert_eq!(plain_package(&unversioned), None, "nimble refuses it");
    }

    #[test]
    fn the_direct_command_is_nimbles() {
        let pkg = plain_package(FORM_NIMBLE).unwrap();
        let dir = Path::new("/p/project1");
        let flags = ["--debugger:native", "--nimcache:nimcache/debug"].map(str::to_string);
        let args = nim_args(dir, &pkg, &dir.join("bin/project1"), &flags);
        // As `nimble build --verbose --debugger:native --nimcache:nimcache/debug` runs it.
        assert_eq!(
            args,
            [
                "c",
                "--colors:off",
                "--noNimblePath",
                "-d:release",
                "--debugger:native",
                "--nimcache:nimcache/debug",
                "-d:NimblePkgVersion=0.1.0",
                "--path:/p/project1/src",
                "-o:/p/project1/bin/project1",
                "/p/project1/src/project1.nim",
            ]
        );
        let here = Package {
            src_dir: ".".into(),
            ..pkg
        };
        assert_eq!(
            nim_args(dir, &here, &dir.join("project1"), &[])
                .last()
                .unwrap(),
            "/p/project1/project1.nim"
        );
    }

    #[test]
    fn a_missing_module_falls_back_to_nimble() {
        assert!(missing_module(
            "/p/src/app.nim(3, 8) Error: cannot open file: nimpy"
        ));
        for other in [
            "/p/src/app.nim(3, 8) Error: undeclared identifier: 'x'",
            "Hint: used config file '/p/config.nims' [Conf]",
        ] {
            assert!(!missing_module(other), "{other}");
        }
    }

    #[test]
    fn debug_builds_link_the_shared_library_when_the_runtime_has_it() {
        let linux = Path::new("/rt/linux-x86_64-1/lib");
        let win = Path::new(r"C:\rt\windows-x86_64\lib");
        assert_eq!(
            shared_files(linux, Platform::Linux),
            [linux.join("libccl.so")]
        );
        assert_eq!(
            shared_files(win, Platform::Windows),
            [
                win.join("dll").join("ccl.dll"),
                win.join("dll").join("ccl.dll.lib")
            ]
        );
        assert!(shared_files(linux, Platform::MacOs).is_empty());
        let all = |_: &Path| true;
        let none = |_: &Path| false;
        let no_implib = |p: &Path| !p.to_string_lossy().ends_with(".dll.lib");
        for (platform, lib) in [(Platform::Linux, linux), (Platform::Windows, win)] {
            let files = shared_files(lib, platform);
            assert_eq!(
                ccl_link(false, true, &files, all),
                CclLink::Shared,
                "{platform:?}"
            );
            assert_eq!(
                ccl_link(true, true, &files, all),
                CclLink::Static,
                "Release is self-contained"
            );
            assert_eq!(
                ccl_link(false, true, &files, none),
                CclLink::Static,
                "an older runtime"
            );
        }
        let files = shared_files(win, Platform::Windows);
        assert_eq!(
            ccl_link(false, true, &files, no_implib),
            CclLink::Static,
            "the DLL alone"
        );
        assert_eq!(
            ccl_link(false, false, &files, all),
            CclLink::Static,
            "a binding without the define"
        );
        assert_eq!(ccl_link(false, true, &[], all), CclLink::Static, "macOS");
        assert_eq!(link_switches(CclLink::Shared), ["-d:cclDynamic"]);
        assert!(link_switches(CclLink::Static).is_empty());
    }

    #[test]
    fn the_dll_goes_beside_a_windows_program() {
        let (win, out) = (Path::new(r"C:\rt\lib"), Path::new(r"C:\p\bin"));
        let exe = out.join("project1.exe");
        assert_eq!(
            files_beside(CclLink::Shared, win, &exe, Platform::Windows),
            [(win.join("dll").join("ccl.dll"), out.join("ccl.dll"))]
        );
        assert!(files_beside(CclLink::Static, win, &exe, Platform::Windows).is_empty());
        let exe = Path::new("/p/bin/project1");
        assert!(
            files_beside(CclLink::Shared, Path::new("/rt/lib"), exe, Platform::Linux).is_empty()
        );
    }

    #[test]
    fn the_command_line_of_each_configuration_and_runtime() {
        let cc = |p: Platform| -> Vec<String> {
            if p == Platform::Windows {
                vec!["--cc:vcc".into()]
            } else {
                Vec::new()
            }
        };
        for (platform, dir, lib, exe) in [
            (
                Platform::Linux,
                Path::new("/p"),
                PathBuf::from("/rt/lib"),
                PathBuf::from("/p/bin/project1"),
            ),
            (
                Platform::Windows,
                Path::new(r"C:\p"),
                Path::new(r"C:\rt").join("lib"),
                Path::new(r"C:\p").join("bin").join("project1.exe"),
            ),
        ] {
            for release in [false, true] {
                for has_shared in [false, true] {
                    let link =
                        ccl_link(release, true, &shared_files(&lib, platform), |_| has_shared);
                    let mut flags: Vec<String> = if release {
                        vec!["-d:release".into()]
                    } else {
                        Vec::new()
                    };
                    flags.extend(cc(platform));
                    flags.push("--nimcache:nimcache/build".into());
                    let case = format!("{platform:?} release={release} shared={has_shared}");
                    let got = compile(
                        dir,
                        FORM_NIMBLE,
                        &exe,
                        release,
                        Some(Path::new("/nim/bin/nim")),
                        &flags,
                        link,
                    );
                    let args = match (&got, release) {
                        (Compile::Nim { args: a, .. }, false) => {
                            assert_eq!(
                                a[..4],
                                ["c", "--colors:off", "--noNimblePath", "-d:release"],
                                "{case}"
                            );
                            assert_eq!(a[a.len() - 2], format!("-o:{}", exe.display()), "{case}");
                            a
                        }
                        (Compile::Nimble(a), true) => {
                            assert_eq!(
                                a[..2],
                                ["build", "-d:release"],
                                "{case}: Release as before"
                            );
                            a
                        }
                        _ => panic!("{case}: {got:?}"),
                    };
                    assert_eq!(
                        args.contains(&"-d:cclDynamic".to_string()),
                        !release && has_shared,
                        "{case}: {args:?}"
                    );
                    assert_eq!(
                        args.contains(&"--cc:vcc".to_string()),
                        platform == Platform::Windows,
                        "{case}"
                    );
                }
            }
        }
        // Without nim beside nimble, or with a dependency: nimble, still linked as decided.
        let nimpy = format!("{FORM_NIMBLE}requires \"nimpy\"\n");
        for (text, nim) in [
            (FORM_NIMBLE, None),
            (nimpy.as_str(), Some(Path::new("/nim/bin/nim"))),
        ] {
            assert_eq!(
                compile(
                    Path::new("/p"),
                    text,
                    Path::new("/p/bin/project1"),
                    false,
                    nim,
                    &[],
                    CclLink::Shared
                ),
                Compile::Nimble(vec!["build".into(), "-d:cclDynamic".into()])
            );
        }
    }

    #[test]
    fn the_output_pane_says_how_it_built() {
        assert_eq!(
            build_line(true, Some(CclLink::Shared)),
            "Debug build: nim c (the package needs nothing from nimble), CCL linked as a shared library"
        );
        assert_eq!(
            build_line(false, Some(CclLink::Static)),
            "Debug build: nimble build, CCL linked statically"
        );
        assert_eq!(
            build_line(true, None),
            "Debug build: nim c (the package needs nothing from nimble)"
        );
    }
}
