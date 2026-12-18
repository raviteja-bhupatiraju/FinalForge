//! The "C++: Shared Library (C ABI)" template: a CMake project that builds a SHARED library with `extern "C"`
//! exports and a dllexport/visibility macro header, with a C header, C and Python examples, a native test and build
//! scripts.  The files are `cpp_shared_library/...`, compiled in; `$NAME` (the folder), `$ID` (as a C identifier) and
//! `$UPPER` (the identifier in capitals, for macros) are replaced in their text and paths.

use std::path::Path;

macro_rules! files {
    ($($path:literal),* $(,)?) => {
        [$(($path, include_str!(concat!("cpp_shared_library/", $path)))),*]
    };
}

/// The template's files: (path, text), with the placeholders.
const FILES: &[(&str, &str)] = &files![
    "README.md",
    "build.sh",
    "build.ps1",
    "include/$ID.h",
    "include/$ID_export.h",
    "src/$ID.cpp",
    "tests/test_$ID.cpp",
    "examples/c/main.c",
    "examples/python/use.py",
];

/// What the project's `.gitignore` gets besides the CMake build folders: the library and program copied next to the examples.
const IGNORE: &str = "# Copied next to the examples by build.sh / build.ps1.\nexamples/*.so\nexamples/*.dll\nexamples/*.lib\nexamples/*.exp\nexamples/main\nexamples/main.exe\n__pycache__/\n";

/// Makes the template's files in `dir` (existing ones are kept); `cmake_head` is the start of `CMakeLists.txt`.
pub fn create(dir: &Path, name: &str, id: &str, cmake_head: &str) -> std::io::Result<()> {
    let upper = id.to_ascii_uppercase();
    let fill = |s: &str| {
        s.replace("$NAME", name)
            .replace("$UPPER", &upper)
            .replace("$ID", id)
    };
    let cmake_tail = include_str!("cpp_shared_library/cmake_tail.txt");
    let cmake = (
        "CMakeLists.txt",
        format!("{cmake_head}{}", cmake_tail.replace("\r\n", "\n")),
    );
    let all = FILES.iter().map(|&(p, t)| (p, t.replace("\r\n", "\n")));
    for (path, text) in all.chain([cmake]) {
        let target = dir.join(fill(path));
        if target.exists() {
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&target, fill(&text))?;
        #[cfg(unix)]
        if path.ends_with(".sh") {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755))?;
        }
    }
    let ignore = dir.join(".gitignore");
    let old = std::fs::read_to_string(&ignore).unwrap_or_default();
    if !old.contains("examples/*.so") {
        std::fs::write(ignore, format!("{old}{IGNORE}"))?;
    }
    Ok(())
}
