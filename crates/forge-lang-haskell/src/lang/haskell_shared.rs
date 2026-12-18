//! The `haskell_shared_library` template: a cabal package whose `foreign-library` stanza (`type: native-shared`) builds a C shared library
//! (`lib<name>.so` on Linux, `<name>.dll` on Windows) out of `foreign export ccall` functions, with a C stub that
//! starts the GHC runtime (`hs_init`), the C header, C and Python callers, an ABI test, build scripts and a README.
//! The files are `shared_library/...`, compiled in; `$NAME` (the package name) and `$ID` (it as a C
//! identifier) are replaced in their text and paths.

use std::path::{Path, PathBuf};

macro_rules! files {
    ($($path:literal),* $(,)?) => {
        &[$(($path, include_str!(concat!("shared_library/", $path)))),*]
    };
}

const FILES: &[(&str, &str)] = files!(
    "src/Exports.hs",
    "src/Logic.hs",
    "cbits/runtime.c",
    "tests/Spec.hs",
    "include/$ID.h",
    "examples/c/main.c",
    "examples/python/use.py",
    "tests/abi_test.c",
    "build.sh",
    "build.ps1",
    "README.md",
);

const GITIGNORE: &str = "dist-newstyle/\nbuild/\nexamples/c/main\nexamples/c/main.exe\ntests/abi_test\ntests/abi_test.exe\n*.so\n*.dll\n*.dylib\n*.o\n*.hi\n*.dyn_o\n*.dyn_hi\n__pycache__/\n.ghc.environment.*\n";

/// Makes the template in `dir` for the cabal package `name` (lower case, hyphens); returns the file
/// to open. Existing files are kept.
pub fn create(dir: &Path, name: &str) -> std::io::Result<PathBuf> {
    let id = name.replace('-', "_");
    let fill = |s: &str| s.replace("$NAME", name).replace("$ID", &id);
    let cabal = ("$NAME.cabal", include_str!("shared_library/cabal.tpl"));
    let extra = [cabal, (".gitignore", GITIGNORE)];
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
    Ok(dir.join("src/Exports.hs"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_template_fills_names_and_leaves_no_placeholder() {
        let dir = std::env::temp_dir()
            .join(format!("rs-hs-shared-{}", std::process::id()))
            .join("my-lib");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
        let open = create(&dir, "my-lib").unwrap();
        assert!(open.is_file());
        let cabal = std::fs::read_to_string(dir.join("my-lib.cabal")).unwrap();
        assert!(
            cabal.contains("name:               my-lib")
                && cabal.contains("foreign-library my_lib")
        );
        let exports = std::fs::read_to_string(dir.join("src/Exports.hs")).unwrap();
        assert!(exports.contains("foreign export ccall \"my_lib_add\""));
        assert!(dir.join("include/my_lib.h").is_file());
        for (path, text) in FILES {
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
