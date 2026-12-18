//! The `go_shared_library` template: a Go module built as a C shared library
//! (`go build -buildmode=c-shared`: `lib<name>.so` on Linux, `<name>.dll` on Windows),
//! with its C header, C and Python callers, an ABI test, build scripts and a README.
//! The files are `shared_library/...`, compiled in; `$NAME` (the module's last element) and
//! `$ID` (it as a C identifier) are replaced in their text and paths.

use std::path::{Path, PathBuf};

macro_rules! files {
    ($($path:literal),* $(,)?) => {
        &[$(($path, include_str!(concat!("shared_library/", $path)))),*]
    };
}

const FILES: &[(&str, &str)] = files!(
    "main.go",
    "logic.go",
    "logic_test.go",
    "exports.go",
    "include/$ID.h",
    "examples/c/main.c",
    "examples/python/use.py",
    "tests/abi_test.c",
    "build.sh",
    "build.ps1",
    "README.md",
);

const GITIGNORE: &str = "build/\nexamples/c/main\nexamples/c/main.exe\ntests/abi_test\ntests/abi_test.exe\n*.so\n*.dll\n*.dylib\n*.o\n*.obj\n__pycache__/\n*.test\n";

/// `name` as a C identifier: lower case, letters, digits and `_`, not starting with a digit.
fn c_ident(name: &str) -> String {
    let id: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let id = id.trim_matches('_');
    if id.is_empty() || id.starts_with(|c: char| c.is_ascii_digit()) {
        format!("lib_{id}").trim_end_matches('_').to_string()
    } else {
        id.to_string()
    }
}

/// Makes the template in `dir` for module `module`; returns the file to open.
/// Existing files are kept.
pub fn create(dir: &Path, module: &str) -> std::io::Result<PathBuf> {
    let name = super::go::binary_name_of(module);
    let id = c_ident(&name);
    let fill = |s: &str| s.replace("$NAME", &name).replace("$ID", &id);
    let go_mod = format!("module {module}\n\ngo {}\n", super::go::language_version());
    let extra = [("go.mod", go_mod.as_str()), (".gitignore", GITIGNORE)];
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
    Ok(dir.join("exports.go"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_are_c_identifiers() {
        assert_eq!(c_ident("My-Lib.v2"), "my_lib_v2");
        assert_eq!(c_ident("9lives"), "lib_9lives");
        assert_eq!(c_ident("--"), "lib");
    }

    #[test]
    fn the_template_fills_names_and_leaves_no_placeholder() {
        let dir = std::env::temp_dir()
            .join(format!("rs-go-shared-{}", std::process::id()))
            .join("my-lib");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
        let open = create(&dir, "example.com/my-lib").unwrap();
        assert!(open.is_file());
        for p in [
            "go.mod",
            "include/my_lib.h",
            "tests/abi_test.c",
            "build.sh",
            "build.ps1",
        ] {
            assert!(dir.join(p).is_file(), "{p}");
        }
        let header = std::fs::read_to_string(dir.join("include/my_lib.h")).unwrap();
        assert!(header.contains("int64_t my_lib_add(int64_t a, int64_t b);"));
        let exports = std::fs::read_to_string(dir.join("exports.go")).unwrap();
        assert!(exports.contains("//export my_lib_counter_new"));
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
