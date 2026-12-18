//! Polyglot project templates: native modules for interpreted languages
//! (Python, Node.js, Lua) written in Zig, Nim and Rust, and shared libraries
//! with a C ABI (Zig and Nim).  Each is a small,
//! real module with the same API in every pair (`word_count`, `checksum`
//! over a buffer, `stats` with its errors, a `Counter` class) and tests in
//! the host language, so the techniques compare side by side.
//!
//! The files are `polyglot/<template>/...`, compiled in; `$NAME` (the
//! project folder's name, as a package name) and `$ID` (it as an
//! identifier) are replaced in their text and paths.  The samples in
//! `samples/polyglot/extensions` are these templates made once (a test
//! checks that they agree).

use std::path::{Path, PathBuf};

/// A template's files: (path, text), both with `$NAME` and `$ID`.
type Files = &'static [(&'static str, &'static str)];

macro_rules! files {
    ($dir:literal: $($path:literal),* $(,)?) => {
        &[$(($path, include_str!(concat!("polyglot/", $dir, "/", $path)))),*]
    };
}

/// A shared-library template's files: its own and the common ones (the C header and examples, the same for
/// every language: `polyglot/shared_library`).
macro_rules! shared_files {
    ($dir:literal: $($path:literal),* $(,)?) => {
        &[
            $(($path, include_str!(concat!("polyglot/", $dir, "/", $path)))),*,
            ("include/$ID.h", include_str!("polyglot/shared_library/include/$ID.h")),
            ("examples/c/main.c", include_str!("polyglot/shared_library/examples/c/main.c")),
            ("examples/python/use.py", include_str!("polyglot/shared_library/examples/python/use.py")),
        ]
    };
}

/// A polyglot template: its key, its files and the one opened first.
struct Polyglot {
    key: &'static str,
    files: Files,
    main: &'static str,
}

const ALL: &[Polyglot] = &[
    Polyglot {
        key: "zig_shared_library",
        files: shared_files!("zig_shared_library": "build.zig", "build.sh", "build.ps1", ".gitignore", "README.md", "src/root.zig", "tests/abi.c"),
        main: "src/root.zig",
    },
    Polyglot {
        key: "nim_shared_library",
        files: shared_files!("nim_shared_library": "$ID.nimble", "build.sh", "build.ps1", ".gitignore", "README.md", "src/$ID.nim", "src/$ID.nims", "tests/test_$ID.nim", "tests/abi_test.py"),
        main: "src/$ID.nim",
    },
    Polyglot {
        key: "nim_python_extension",
        files: files!("nim_python_extension": "$ID.nimble", ".gitignore", "README.md", "src/$ID.nim", "src/config.nims", "tests/test_module.py"),
        main: "src/$ID.nim",
    },
    Polyglot {
        key: "zig_python_extension",
        files: files!("zig_python_extension": "build.zig", ".gitignore", "README.md", "src/$ID.zig", "tests/test_module.py"),
        main: "src/$ID.zig",
    },
    Polyglot {
        key: "nim_node_addon",
        files: files!("nim_node_addon": "$ID.nimble", ".gitignore", "README.md", "config.nims", "index.js", "package.json", "src/$ID.nim", "src/napi.nim", "tests/addon.test.mjs"),
        main: "src/$ID.nim",
    },
    Polyglot {
        key: "zig_node_addon",
        files: files!("zig_node_addon": "build.zig", ".gitignore", "README.md", "index.js", "package.json", "src/addon.zig", "src/logic.zig", "src/napi.zig", "test/addon.test.mjs"),
        main: "src/addon.zig",
    },
    Polyglot {
        key: "lua_module",
        files: files!("rust_lua_module": "Cargo.toml", ".cargo/config.toml", ".gitignore", "README.md", "src/lib.rs", "tests/lua.rs", "tests/test.lua"),
        main: "src/lib.rs",
    },
    Polyglot {
        key: "zig_lua_module",
        files: files!("zig_lua_module": "build.zig", ".gitignore", "README.md", "src/root.zig", "tests/test.lua"),
        main: "src/root.zig",
    },
    Polyglot {
        key: "nim_lua_module",
        files: files!("nim_lua_module": "$ID.nimble", ".gitignore", "README.md", "src/$ID.nim", "src/$ID.nims", "tests/test.lua"),
        main: "src/$ID.nim",
    },
];

/// Whether `key` is a polyglot template.
pub fn has(key: &str) -> bool {
    ALL.iter().any(|t| t.key == key)
}

/// Makes template `key` in `dir`: the path of its main file.
pub fn create(key: &str, dir: &Path) -> std::io::Result<PathBuf> {
    let t = ALL.iter().find(|t| t.key == key).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            format!("no polyglot template {key}"),
        )
    })?;
    let name = crate::codegen::package_name(dir);
    let id = name.replace('-', "_");
    let fill = |s: &str| s.replace("$NAME", &name).replace("$ID", &id);
    for (path, text) in t.files {
        let p = dir.join(fill(path));
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // LF endings whatever the checkout has.
        std::fs::write(&p, fill(&text.replace("\r\n", "\n")))?;
    }
    Ok(dir.join(fill(t.main)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every template makes its files with the names filled in, and its
    /// sample (samples/polyglot/extensions) is that output, file for file.
    #[test]
    fn templates_make_their_samples() {
        let samples = Path::new(ccl::SOURCE_DIR)
            .join("samples")
            .join("polyglot")
            .join("extensions");
        let tmp = std::env::temp_dir().join(format!("final-forge-polyglot-{}", std::process::id()));
        // Each template's sample folder there.
        let samples_of = [
            ("zig_shared_library", "shared-zig"),
            ("nim_shared_library", "shared-nim"),
            ("nim_python_extension", "python-nim"),
            ("zig_python_extension", "python-zig"),
            ("nim_node_addon", "node-nim"),
            ("zig_node_addon", "node-zig"),
            ("lua_module", "lua-rust"),
            ("zig_lua_module", "lua-zig"),
            ("nim_lua_module", "lua-nim"),
        ];
        assert_eq!(samples_of.len(), ALL.len(), "every template has a sample");
        for t in ALL {
            let sample_dir = samples_of
                .iter()
                .find(|s| s.0 == t.key)
                .unwrap_or_else(|| panic!("no sample for {}", t.key))
                .1;
            let dir = tmp.join(sample_dir);
            let main = create(t.key, &dir).unwrap();
            assert!(main.is_file(), "{}: {}", t.key, main.display());
            let id = sample_dir.replace('-', "_");
            for (path, _) in t.files {
                let made = dir.join(path.replace("$ID", &id));
                let text = std::fs::read_to_string(&made).unwrap();
                assert!(
                    !text.contains("$NAME") && !text.contains("$ID"),
                    "{}: a placeholder is left in {path}",
                    t.key
                );
                let sample = samples.join(sample_dir).join(path.replace("$ID", &id));
                if samples.is_dir() {
                    let want = std::fs::read_to_string(&sample)
                        .unwrap_or_else(|e| panic!("{}: {e}", sample.display()))
                        .replace("\r\n", "\n");
                    assert_eq!(
                        text,
                        want,
                        "{} is not what template {} makes (regenerate the sample)",
                        sample.display(),
                        t.key
                    );
                }
            }
            // And under another name.
            let other = tmp.join("My Module");
            let main = create(t.key, &other).unwrap();
            assert!(
                main.to_string_lossy().contains("my_module") || !t.main.contains("$ID"),
                "{}",
                main.display()
            );
            let _ = std::fs::remove_dir_all(&other);
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
