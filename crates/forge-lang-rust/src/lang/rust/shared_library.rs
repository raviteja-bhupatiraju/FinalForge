//! The "Rust: Shared Library (C ABI)" template: a `cdylib` with C-ABI functions, a hand-written header, C and
//! Python examples, a Rust test and build scripts.  The files are `templates/shared_library/...`, compiled in;
//! `$NAME` (the folder as a package name) and `$ID` (as an identifier) are replaced in their text and paths.

use std::path::{Path, PathBuf};

macro_rules! files {
    ($($path:literal),* $(,)?) => {
        [$(($path, include_str!(concat!("templates/shared_library/", $path)))),*]
    };
}

/// The template's files: (path, text), both with `$NAME` and `$ID`.
const FILES: &[(&str, &str)] = &files![
    "Cargo.toml",
    ".gitignore",
    "README.md",
    "build.sh",
    "build.ps1",
    "src/lib.rs",
    "include/$ID.h",
    "tests/abi.rs",
    "examples/c/main.c",
    "examples/python/use.py",
];

/// Makes the template in `dir`: the path of `src/lib.rs`.
pub fn create(dir: &Path) -> std::io::Result<PathBuf> {
    let name = crate::designer::codegen::package_name(dir);
    let id = name.replace('-', "_");
    let fill = |s: &str| s.replace("$NAME", &name).replace("$ID", &id);
    for (path, text) in FILES {
        let target = dir.join(fill(path));
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // LF endings whatever the checkout has.
        std::fs::write(&target, fill(&text.replace("\r\n", "\n")))?;
        #[cfg(unix)]
        if path.ends_with(".sh") {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755))?;
        }
    }
    Ok(dir.join("src/lib.rs"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_the_files_with_the_names_filled_in() {
        let dir = std::env::temp_dir()
            .join(format!("ff-rust-shared-{}", std::process::id()))
            .join("My Lib");
        let main = create(&dir).unwrap();
        assert!(main.is_file());
        for (path, _) in FILES {
            let made = dir.join(path.replace("$ID", "my_lib"));
            let text = std::fs::read_to_string(&made).unwrap();
            assert!(
                !text.contains("$NAME") && !text.contains("$ID"),
                "a placeholder is left in {path}"
            );
        }
        let lib = std::fs::read_to_string(&main).unwrap();
        assert!(lib.contains("pub extern \"C\" fn my_lib_add") && lib.contains("catch_unwind"));
        assert!(
            std::fs::read_to_string(dir.join("Cargo.toml"))
                .unwrap()
                .contains("crate-type = [\"cdylib\", \"rlib\"]")
        );
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}
