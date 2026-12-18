//! The Craw shared library template (the "craw_shared_library" project): a .dll (Windows) or .so (Linux) with a C ABI,
//! made from Craw functions.  The files are in templates/shared_library/; the README there says how it works.
//!
//! `craw build` has no library mode, so the project's `scripts/build.sh` / `scripts/build.ps1` run `craw build` (which
//! checks the project and writes the Rust) and then have rustc compile that Rust again as a cdylib.  Build in the IDE
//! runs the same script for a project whose `craw.toml` says `kind = "shared-library"` ([`steps`]).

use std::path::{Path, PathBuf};

use crate::designer::build::{BuildStep, LineKind};

/// The files of the project: path (relative to the project folder) and text.
pub const FILES: &[(&str, &str)] = &[
    (
        "src/mathlib.craw",
        include_str!("../../templates/shared_library/src/mathlib.craw"),
    ),
    (
        "src/rust/c_api.rs",
        include_str!("../../templates/shared_library/src/rust/c_api.rs"),
    ),
    (
        "include/mathlib.h",
        include_str!("../../templates/shared_library/include/mathlib.h"),
    ),
    (
        "examples/c/main.c",
        include_str!("../../templates/shared_library/examples/c/main.c"),
    ),
    (
        "examples/python/use.py",
        include_str!("../../templates/shared_library/examples/python/use.py"),
    ),
    (
        "scripts/build.sh",
        include_str!("../../templates/shared_library/scripts/build.sh"),
    ),
    (
        "scripts/build.ps1",
        include_str!("../../templates/shared_library/scripts/build.ps1"),
    ),
    (
        "README.md",
        include_str!("../../templates/shared_library/README.md"),
    ),
];

const IGNORE: &str = ".craw/\nsrc/.craw/\ndist/\nexamples/c/main\nexamples/c/main.exe\nexamples/c/*.so\nexamples/c/*.dll\nexamples/c/*.lib\nexamples/python/*.so\nexamples/python/*.dll\nexamples/python/*.lib\n";

/// `craw.toml`: `kind = "shared-library"` is what makes Build run the library script.
pub fn project_file(name: &str) -> String {
    format!(
        "# A Craw shared library with a C ABI. Build (F9) runs scripts/build.sh (scripts/build.ps1 on Windows): see README.md.\n[project]\nname = \"{name}\"\nentry = \"src/mathlib.craw\"\nkind = \"shared-library\"\n"
    )
}

/// Writes the template's files into `dir` (which has its `src/` folder) and returns the file to open.
pub fn write(dir: &Path, name: &str) -> std::io::Result<PathBuf> {
    std::fs::write(dir.join(super::craw::PROJECT_FILE), project_file(name))?;
    std::fs::write(dir.join(".gitignore"), IGNORE)?;
    for (path, text) in FILES {
        let destination = dir.join(path);
        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&destination, text)?;
    }
    make_executable(&dir.join("scripts/build.sh"))?;
    Ok(dir.join("src/mathlib.craw"))
}

#[cfg(unix)]
fn make_executable(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn make_executable(_: &Path) -> std::io::Result<()> {
    Ok(())
}

/// Whether the project's `craw.toml` declares `kind = "shared-library"`.
pub fn is_shared_library(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join(super::craw::PROJECT_FILE)).is_ok_and(|text| {
        super::craw::project_field(&text, "kind").as_deref() == Some("shared-library")
    })
}

/// The arguments of the library script for the platform: `(program, args)`.
fn script_command(windows: bool, release: bool) -> (&'static str, Vec<String>) {
    let profile = if release { "release" } else { "debug" };
    if windows {
        (
            "powershell",
            [
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                "scripts\\build.ps1",
                "-Profile",
                profile,
            ]
            .map(String::from)
            .to_vec(),
        )
    } else {
        (
            "bash",
            ["scripts/build.sh", profile].map(String::from).to_vec(),
        )
    }
}

/// Build for a shared library project: the project's script (`craw build`, then rustc as a cdylib), with `craw` and the
/// Rust toolchain given to it.  `None` for any other project, which builds as before.
pub fn steps(dir: &Path, craw: &Path, release: bool) -> Option<Vec<BuildStep>> {
    is_shared_library(dir).then(|| script_steps(dir, craw, release))
}

/// The one step that runs the project's `scripts/build.sh` (`scripts/build.ps1` on Windows); the Python extension
/// template builds the same way.
pub(super) fn script_steps(dir: &Path, craw: &Path, release: bool) -> Vec<BuildStep> {
    let (program, args) = script_command(cfg!(windows), release);
    let mut env = vec![("CRAW".to_string(), craw.to_string_lossy().to_string())];
    env.extend(super::craw::rust_path().map(|p| ("PATH".to_string(), p)));
    vec![BuildStep::Run {
        program: PathBuf::from(program),
        args,
        dir: dir.to_path_buf(),
        env,
        read: Box::new(|root, line| {
            let plain = String::from_utf8_lossy(&super::strip_ansi(line.as_bytes())).to_string();
            match super::parse_build_line(root, &plain) {
                Some(m) => LineKind::Message(m),
                None => LineKind::Status(plain.trim_start().to_string()),
            }
        }),
        on_line: None,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_script_is_bash_on_unix_and_powershell_on_windows() {
        assert_eq!(
            script_command(false, true),
            ("bash", vec!["scripts/build.sh".into(), "release".into()])
        );
        let (program, args) = script_command(true, false);
        assert_eq!(program, "powershell");
        assert_eq!(&args[args.len() - 2..], ["-Profile", "debug"]);
    }

    #[test]
    fn only_a_project_that_says_so_is_a_shared_library() {
        let dir = std::env::temp_dir().join(format!("rs-craw-shlib-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("craw.toml"),
            "[project]\nname = \"x\"\nentry = \"src/main.craw\"\n",
        )
        .unwrap();
        assert!(!is_shared_library(&dir));
        assert!(steps(&dir, Path::new("craw"), true).is_none());
        std::fs::write(dir.join("craw.toml"), project_file("x")).unwrap();
        assert!(is_shared_library(&dir));
        assert_eq!(
            steps(&dir, Path::new("craw"), true).map(|s| s.len()),
            Some(1)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
