//! The `ocaml_shared_library` template: a dune project built as a C shared library: OCaml functions registered with
//! `Callback.register`, C stubs that export them and start the runtime (`caml_startup`), linked by
//! `(modes shared_object)` into `lib<name>.so` / `<name>.dll`, with the C header, C and Python callers, an ABI
//! test, build scripts and a README.
//! The files are `shared_library/...`, compiled in; `$NAME` (the project name) and `$ID` (it as a C
//! identifier) are replaced in their text and paths.

use std::path::{Path, PathBuf};

macro_rules! files {
    ($($path:literal),* $(,)?) => {
        &[$(($path, include_str!(concat!("shared_library/", $path)))),*]
    };
}

const FILES: &[(&str, &str)] = files!(
    "src/logic.ml",
    "src/exports.ml",
    "src/stubs.c",
    "tests/test_logic.ml",
    "include/$ID.h",
    "examples/c/main.c",
    "examples/python/use.py",
    "tests/abi_test.c",
    "build.sh",
    "build.ps1",
    "README.md",
);

const DUNE_PROJECT: &str = "(lang dune 3.0)\n\n(name $ID)\n";
const SRC_DUNE: &str = include_str!("shared_library/src_dune.tpl");
const TESTS_DUNE: &str =
    "(test\n (name test_logic)\n (modules test_logic)\n (libraries $ID_logic))\n";
const GITIGNORE: &str = "_build/\n_opam/\n*.install\n.merlin\nbuild/\nexamples/c/main\nexamples/c/main.exe\ntests/abi_test\ntests/abi_test.exe\n*.so\n*.dll\n*.dylib\n*.o\n__pycache__/\n";

/// Makes the template in `dir` for the project `name` (lower case, `_`); returns the file to open.
/// Existing files are kept.
pub fn create(dir: &Path, name: &str) -> std::io::Result<PathBuf> {
    let fill = |s: &str| s.replace("$NAME", name).replace("$ID", name);
    let extra = [
        ("dune-project", DUNE_PROJECT),
        ("src/dune", SRC_DUNE),
        ("tests/dune", TESTS_DUNE),
        (".ocamlformat", "profile = default\n"),
        (".gitignore", GITIGNORE),
    ];
    for (path, text) in FILES.iter().chain(&extra) {
        let target = dir.join(fill(path));
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if !target.exists() {
            std::fs::write(&target, fill(&text.replace("\r\n", "\n")))?;
            #[cfg(unix)]
            if path.ends_with(".sh") {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755))?;
            }
        }
    }
    Ok(dir.join("src/logic.ml"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_template_fills_names_and_leaves_no_placeholder() {
        let dir = std::env::temp_dir()
            .join(format!("rs-ml-shared-{}", std::process::id()))
            .join("my_lib");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
        let open = create(&dir, "my_lib").unwrap();
        assert!(open.is_file());
        let stubs = std::fs::read_to_string(dir.join("src/stubs.c")).unwrap();
        assert!(stubs.contains("API int64_t my_lib_add(int64_t a, int64_t b)"));
        let dune = std::fs::read_to_string(dir.join("src/dune")).unwrap();
        assert!(dune.contains("(name my_lib_logic)") && dune.contains("shared_object"));
        assert!(dir.join("include/my_lib.h").is_file());
        for (path, text) in FILES
            .iter()
            .chain(&[("src/dune", SRC_DUNE), ("tests/dune", TESTS_DUNE)])
        {
            let made = std::fs::read_to_string(dir.join(path.replace("$ID", "my_lib"))).unwrap();
            assert!(!made.contains("$ID") && !made.contains("$NAME"), "{path}");
            assert!(!made.contains('\r'), "{path}");
            assert_eq!(
                text.contains("$ID") || text.contains("$NAME"),
                made != *text,
                "{path}"
            );
        }
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}
