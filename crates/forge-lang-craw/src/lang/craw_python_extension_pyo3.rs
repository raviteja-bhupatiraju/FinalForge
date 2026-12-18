//! The Craw Python extension template (the "craw_python_extension_pyo3" project): a native Python module whose functions and
//! class are written in Craw and exposed with PyO3.  The files are in templates/python_extension_pyo3/; the README there says
//! how it works.
//!
//! Like the shared library template, it builds with its own script (`craw build`, then rustc as a cdylib against the crates
//! Craw built from the `[dependencies]` of craw.toml): Build in the IDE runs that script for a project whose `craw.toml`
//! says `kind = "python-extension"` ([`steps`]).

use std::path::{Path, PathBuf};

use crate::designer::build::BuildStep;

/// The files of the project: path (relative to the project folder) and text.
pub const FILES: &[(&str, &str)] = &[
    (
        "src/craw_ext.craw",
        include_str!("../../templates/python_extension_pyo3/src/craw_ext.craw"),
    ),
    (
        "src/rust/py_api.rs",
        include_str!("../../templates/python_extension_pyo3/src/rust/py_api.rs"),
    ),
    (
        "src/rust/registry.rs",
        include_str!("../../templates/python_extension_pyo3/src/rust/registry.rs"),
    ),
    (
        "src/rust/bits.rs",
        include_str!("../../templates/python_extension_pyo3/src/rust/bits.rs"),
    ),
    (
        "tests/test_module.py",
        include_str!("../../templates/python_extension_pyo3/tests/test_module.py"),
    ),
    (
        "tests/conftest.py",
        include_str!("../../templates/python_extension_pyo3/tests/conftest.py"),
    ),
    (
        "scripts/build.sh",
        include_str!("../../templates/python_extension_pyo3/scripts/build.sh"),
    ),
    (
        "scripts/build.ps1",
        include_str!("../../templates/python_extension_pyo3/scripts/build.ps1"),
    ),
    (
        "README.md",
        include_str!("../../templates/python_extension_pyo3/README.md"),
    ),
];

const IGNORE: &str = ".craw/\nsrc/.craw/\ndist/\n.venv/\n__pycache__/\n.pytest_cache/\n";

/// The value of `kind` in craw.toml that makes Build run the extension script.
const KIND: &str = "python-extension";

/// `craw.toml`: `kind = "python-extension"` makes Build run the script; `[dependencies]` names pyo3, which `craw build` builds.
pub fn project_file(name: &str) -> String {
    format!(
        "# A Python extension module written in Craw (PyO3). Build (F9) runs scripts/build.sh (scripts/build.ps1 on Windows): see README.md.\n[project]\nname = \"{name}\"\nentry = \"src/craw_ext.craw\"\nkind = \"{KIND}\"\n\n[dependencies]\npyo3 = {{ version = \"0.30\", default-features = false, features = [\"macros\", \"extension-module\", \"abi3-py39\"] }}\n"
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
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            dir.join("scripts/build.sh"),
            std::fs::Permissions::from_mode(0o755),
        )?;
    }
    Ok(dir.join("src/craw_ext.craw"))
}

/// Whether the project's `craw.toml` declares `kind = "python-extension"`.
pub fn is_python_extension(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join(super::craw::PROJECT_FILE))
        .is_ok_and(|text| super::craw::project_field(&text, "kind").as_deref() == Some(KIND))
}

/// Build for a Python extension project: the project's script.  `None` for any other project, which builds as before.
pub fn steps(dir: &Path, craw: &Path, release: bool) -> Option<Vec<BuildStep>> {
    is_python_extension(dir).then(|| super::craw_shared_library::script_steps(dir, craw, release))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_project_that_says_so_is_a_python_extension() {
        let dir = std::env::temp_dir().join(format!("rs-craw-pyext-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("craw.toml"),
            "[project]\nname = \"x\"\nentry = \"src/main.craw\"\n",
        )
        .unwrap();
        assert!(!is_python_extension(&dir));
        assert!(steps(&dir, Path::new("craw"), true).is_none());
        std::fs::write(dir.join("craw.toml"), project_file("x")).unwrap();
        assert!(is_python_extension(&dir));
        assert!(!super::super::craw_shared_library::is_shared_library(&dir));
        assert_eq!(
            steps(&dir, Path::new("craw"), true).map(|s| s.len()),
            Some(1)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_craw_function_the_layer_calls_is_exported() {
        let layer = FILES
            .iter()
            .find(|(p, _)| *p == "src/rust/py_api.rs")
            .unwrap()
            .1;
        let craw = FILES
            .iter()
            .find(|(p, _)| *p == "src/craw_ext.craw")
            .unwrap()
            .1;
        let exported = craw
            .split("registry::export!(")
            .nth(1)
            .unwrap()
            .split(')')
            .next()
            .unwrap();
        let called = layer
            .match_indices("call(\"")
            .map(|(at, m)| layer[at + m.len()..].split('"').next().unwrap());
        for name in called {
            assert!(
                exported.split(',').any(|e| e.trim() == name),
                "{name} is called but not exported"
            );
            assert!(
                craw.contains(&format!("def {name}(")),
                "{name} is not defined"
            );
        }
    }
}
