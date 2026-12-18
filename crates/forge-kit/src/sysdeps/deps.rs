//! The logical dependencies (a compiler, CMake, GTK 3...), how each is
//! found (by program on the `PATH`, by library file, by running a probe:
//! never by guessing) and their package names per package manager.
//!
//! The names were checked against the real package databases in
//! containers (Debian 13, Fedora, Arch, openSUSE Tumbleweed, Alpine): see
//! `scripts/linux/verify-sysdeps.sh`, which reads [`table_tsv`].

use super::distro::PackageManager;

/// A thing the IDE or the languages it drives need.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dep {
    Compiler,
    CMake,
    Ninja,
    PkgConfig,
    Gdb,
    Lldb,
    Clang,
    Clangd,
    Git,
    GitLfs,
    Python3,
    PythonVenv,
    PythonPip,
    LibPython,
    Go,
    Node,
    Zig,
    Nim,
    Ghc,
    GhcLibs,
    Ocaml,
    OcamlBuild,
    Rust,
    Gtk3,
    Qt6,
    Libnotify,
    XdgUtils,
    Portal,
    WlClipboard,
    Xclip,
    MonoFont,
    Valgrind,
    Perf,
    Ssh,
    Xz,
}

/// Every dependency, in the order the System Check lists them.
pub const ALL: &[Dep] = &[
    Dep::Gtk3,
    Dep::Qt6,
    Dep::Compiler,
    Dep::CMake,
    Dep::Ninja,
    Dep::PkgConfig,
    Dep::Gdb,
    Dep::Lldb,
    Dep::Clang,
    Dep::Clangd,
    Dep::Git,
    Dep::GitLfs,
    Dep::Rust,
    Dep::Python3,
    Dep::PythonVenv,
    Dep::PythonPip,
    Dep::LibPython,
    Dep::Go,
    Dep::Node,
    Dep::Zig,
    Dep::Nim,
    Dep::Ghc,
    Dep::GhcLibs,
    Dep::Ocaml,
    Dep::OcamlBuild,
    Dep::Xz,
    Dep::XdgUtils,
    Dep::Portal,
    Dep::Libnotify,
    Dep::WlClipboard,
    Dep::Xclip,
    Dep::MonoFont,
    Dep::Valgrind,
    Dep::Perf,
    Dep::Ssh,
];

/// How to tell that a dependency is there.
#[derive(Clone, Copy, Debug)]
pub enum Check {
    /// One of these programs is on the `PATH` (or in a tool folder).
    AnyProgram(&'static [&'static str]),
    /// Every one of these is there.
    All(&'static [Check]),
    /// A library file in the usual library folders; `*` matches any text (`libpython3.*.so.1.0`).
    Library(&'static str),
    /// A file at one of these absolute paths.
    File(&'static [&'static str]),
    /// This command exits with 0.
    Runs(&'static [&'static str]),
}

/// The package names of a dependency for one package manager.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pkgs {
    /// All of these are installed.
    All(&'static [&'static str]),
    /// The first of these that the repositories have (names that differ by release).
    First(&'static [&'static str]),
    /// Not a package here: the text says what to do (a command, or "use the home folder").
    Manual(&'static str),
}

/// What is known about a dependency.
#[derive(Clone, Copy, Debug)]
pub struct Info {
    pub dep: Dep,
    /// Stable key (settings, the table dump).
    pub key: &'static str,
    pub name: &'static str,
    pub purpose: &'static str,
    /// Missing is a note, not a problem.
    pub optional: bool,
    pub check: Check,
    /// The install recipe (`lang::install`) that installs it in the home folder.
    pub userspace: Option<&'static str>,
}

const fn info(
    dep: Dep,
    key: &'static str,
    name: &'static str,
    purpose: &'static str,
    optional: bool,
    check: Check,
    userspace: Option<&'static str>,
) -> Info {
    Info {
        dep,
        key,
        name,
        purpose,
        optional,
        check,
        userspace,
    }
}

/// The description of `dep`.
pub fn info_of(dep: Dep) -> Info {
    use Check::*;
    match dep {
        Dep::Compiler => info(
            dep,
            "compiler",
            "C and C++ compiler (gcc, g++, make)",
            "builds C, C++ and Nim programs and the Cargo build scripts",
            false,
            All(&[
                AnyProgram(&["gcc", "cc", "clang"]),
                AnyProgram(&["g++", "c++", "clang++"]),
                AnyProgram(&["make", "gmake"]),
            ]),
            None,
        ),
        Dep::CMake => info(
            dep,
            "cmake",
            "CMake",
            "configures C and C++ projects",
            false,
            AnyProgram(&["cmake"]),
            Some("cmake"),
        ),
        Dep::Ninja => info(
            dep,
            "ninja",
            "Ninja",
            "the build tool CMake and Meson run",
            false,
            AnyProgram(&["ninja", "samu"]),
            Some("ninja"),
        ),
        Dep::PkgConfig => info(
            dep,
            "pkg-config",
            "pkg-config",
            "finds C libraries for builds",
            true,
            AnyProgram(&["pkg-config", "pkgconf"]),
            None,
        ),
        Dep::Gdb => info(
            dep,
            "gdb",
            "GDB",
            "debugs C, C++, Rust, Nim and Zig programs",
            true,
            AnyProgram(&["gdb"]),
            None,
        ),
        Dep::Lldb => info(
            dep,
            "lldb",
            "LLDB",
            "an alternative debugger (lldb-dap)",
            true,
            AnyProgram(&["lldb", "lldb-dap"]),
            None,
        ),
        Dep::Clang => info(
            dep,
            "clang",
            "clang",
            "an alternative C and C++ compiler",
            true,
            AnyProgram(&["clang", "clang++"]),
            None,
        ),
        Dep::Clangd => info(
            dep,
            "clangd",
            "clangd",
            "C and C++ completion, diagnostics and navigation",
            true,
            AnyProgram(&["clangd"]),
            Some("clangd"),
        ),
        Dep::Git => info(
            dep,
            "git",
            "Git",
            "Source Control",
            false,
            AnyProgram(&["git"]),
            None,
        ),
        Dep::GitLfs => info(
            dep,
            "git-lfs",
            "Git LFS",
            "large files in Git repositories",
            true,
            AnyProgram(&["git-lfs"]),
            None,
        ),
        Dep::Python3 => info(
            dep,
            "python3",
            "Python 3",
            "runs Python programs and the Python tools",
            true,
            AnyProgram(&["python3"]),
            None,
        ),
        Dep::PythonVenv => info(
            dep,
            "python3-venv",
            "Python virtual environments (venv)",
            "project environments (python3 -m venv; Debian ships it in a separate package)",
            true,
            Runs(&["python3", "-c", "import venv, ensurepip"]),
            None,
        ),
        Dep::PythonPip => info(
            dep,
            "python3-pip",
            "pip",
            "installs Python packages",
            true,
            Runs(&["python3", "-m", "pip", "--version"]),
            None,
        ),
        Dep::LibPython => info(
            dep,
            "libpython",
            "Python shared library",
            "the runtime library Python4Rust projects load",
            true,
            Library("libpython3.*.so.1.0"),
            None,
        ),
        Dep::Go => info(
            dep,
            "go",
            "Go",
            "builds, runs and debugs Go programs",
            true,
            AnyProgram(&["go"]),
            Some("go"),
        ),
        Dep::Node => info(
            dep,
            "node",
            "Node.js and npm",
            "JavaScript, TypeScript and the web language servers",
            true,
            All(&[AnyProgram(&["node"]), AnyProgram(&["npm"])]),
            Some("node"),
        ),
        Dep::Zig => info(
            dep,
            "zig",
            "Zig",
            "builds and runs Zig programs",
            true,
            AnyProgram(&["zig"]),
            Some("zig"),
        ),
        Dep::Nim => info(
            dep,
            "nim",
            "Nim",
            "builds and runs Nim programs",
            true,
            AnyProgram(&["nim"]),
            Some("nim"),
        ),
        Dep::Ghc => info(
            dep,
            "haskell",
            "Haskell (GHC, cabal, haskell-language-server)",
            "builds and runs Haskell programs (installed with ghcup)",
            true,
            All(&[AnyProgram(&["ghc"]), AnyProgram(&["cabal"])]),
            Some("haskell"),
        ),
        Dep::GhcLibs => info(
            dep,
            "haskell-libs",
            "Libraries ghcup's GHC links with (gmp, libffi, ncurses, zlib)",
            "GHC links programs against them: the development packages",
            true,
            All(&[
                Library("libgmp.so"),
                Library("libffi.so"),
                Library("libtinfo.so"),
            ]),
            None,
        ),
        Dep::Ocaml => info(
            dep,
            "ocaml",
            "OCaml (opam, dune)",
            "builds and runs OCaml programs (installed with opam in your home folder)",
            true,
            All(&[AnyProgram(&["opam"]), AnyProgram(&["dune"])]),
            Some("ocaml"),
        ),
        Dep::OcamlBuild => info(
            dep,
            "ocaml-build",
            "Programs opam builds packages with (make, patch, unzip, bzip2, bubblewrap)",
            "opam compiles OCaml and its libraries from source; bubblewrap is its build sandbox",
            true,
            All(&[
                AnyProgram(&["make"]),
                AnyProgram(&["patch"]),
                AnyProgram(&["unzip"]),
                AnyProgram(&["bzip2"]),
                AnyProgram(&["bwrap"]),
            ]),
            None,
        ),
        Dep::Rust => info(
            dep,
            "rust",
            "Rust (rustup, cargo)",
            "builds Rust programs, forms and the component packages",
            false,
            AnyProgram(&["cargo", "rustup"]),
            Some("rust"),
        ),
        Dep::Gtk3 => info(
            dep,
            "gtk3",
            "GTK 3",
            "the IDE's window toolkit",
            false,
            Library("libgtk-3.so.0"),
            None,
        ),
        Dep::Qt6 => info(
            dep,
            "qt6",
            "Qt 6 (Widgets)",
            "the optional Qt backend (--widgetset=qt)",
            true,
            Library("libQt6Widgets.so.6"),
            Some("qt"),
        ),
        Dep::Libnotify => info(
            dep,
            "libnotify",
            "libnotify",
            "desktop notifications",
            true,
            Library("libnotify.so.4"),
            None,
        ),
        Dep::XdgUtils => info(
            dep,
            "xdg-utils",
            "xdg-utils",
            "opens links and folders in your browser and file manager",
            false,
            AnyProgram(&["xdg-open"]),
            None,
        ),
        Dep::Portal => info(
            dep,
            "portal",
            "xdg-desktop-portal",
            "file dialogs and settings on KDE and Flatpak",
            true,
            File(&[
                "/usr/libexec/xdg-desktop-portal",
                "/usr/lib/xdg-desktop-portal",
                "/usr/lib64/xdg-desktop-portal",
                "/usr/lib/x86_64-linux-gnu/xdg-desktop-portal",
                "/usr/libexec/xdg-desktop-portal-gtk",
            ]),
            None,
        ),
        Dep::WlClipboard => info(
            dep,
            "wl-clipboard",
            "wl-clipboard",
            "clipboard for tools running in the terminal on Wayland",
            true,
            AnyProgram(&["wl-copy"]),
            None,
        ),
        Dep::Xclip => info(
            dep,
            "xclip",
            "xclip",
            "clipboard for tools running in the terminal on X11",
            true,
            AnyProgram(&["xclip", "xsel"]),
            None,
        ),
        Dep::MonoFont => info(
            dep,
            "monofont",
            "A monospace font with ligatures",
            "Fira Code looks best in the editor",
            true,
            Runs(&[
                "sh",
                "-c",
                "fc-list 2>/dev/null | grep -qiE 'fira ?code|jetbrains ?mono|cascadia'",
            ]),
            None,
        ),
        Dep::Valgrind => info(
            dep,
            "valgrind",
            "Valgrind",
            "memory checking",
            true,
            AnyProgram(&["valgrind"]),
            None,
        ),
        Dep::Perf => info(
            dep,
            "perf",
            "perf",
            "the profiler",
            true,
            AnyProgram(&["perf"]),
            None,
        ),
        Dep::Ssh => info(
            dep,
            "ssh",
            "OpenSSH client",
            "remote development and SSH tunnels",
            true,
            AnyProgram(&["ssh"]),
            None,
        ),
        Dep::Xz => info(
            dep,
            "xz",
            "xz and tar",
            "unpacks the home-folder installers' archives",
            false,
            All(&[AnyProgram(&["xz"]), AnyProgram(&["tar"])]),
            None,
        ),
    }
}

/// The dependency with `key`.
pub fn by_key(key: &str) -> Option<Dep> {
    ALL.iter().copied().find(|d| info_of(*d).key == key)
}

const XCODE: &str = "Xcode command line tools: xcode-select --install";

/// The packages of `dep` for `pm`.
pub fn packages(dep: Dep, pm: PackageManager) -> Pkgs {
    use PackageManager::*;
    use Pkgs::*;
    match (dep, pm) {
        (Dep::Compiler, Apt) => All(&["build-essential"]),
        (Dep::Compiler, Dnf) => All(&["gcc", "gcc-c++", "make"]),
        (Dep::Compiler, Pacman) => All(&["base-devel"]),
        (Dep::Compiler, Zypper) => All(&["gcc", "gcc-c++", "make"]),
        (Dep::Compiler, Apk) => All(&["build-base"]),
        (Dep::Compiler, Brew) => Manual(XCODE),

        (Dep::CMake, _) => All(&["cmake"]),
        (Dep::Ninja, Apt | Dnf) => All(&["ninja-build"]),
        (Dep::Ninja, Pacman | Zypper | Brew) => All(&["ninja"]),
        (Dep::Ninja, Apk) => All(&["samurai"]),
        (Dep::PkgConfig, Apt) => First(&["pkgconf", "pkg-config"]),
        (Dep::PkgConfig, Dnf) => All(&["pkgconf-pkg-config"]),
        (Dep::PkgConfig, Pacman | Apk | Brew) => All(&["pkgconf"]),
        (Dep::PkgConfig, Zypper) => First(&["pkgconf", "pkg-config"]),
        (Dep::Gdb, _) => All(&["gdb"]),
        (Dep::Lldb, _) => All(&["lldb"]),
        (Dep::Clang, _) => All(&["clang"]),
        (Dep::Clangd, Apt) => All(&["clangd"]),
        (Dep::Clangd, Dnf) => All(&["clang-tools-extra"]),
        (Dep::Clangd, Pacman) => All(&["clang"]),
        (Dep::Clangd, Zypper) => First(&["clang-tools", "clang"]),
        (Dep::Clangd, Apk) => All(&["clang-extra-tools"]),
        (Dep::Clangd, Brew) => All(&["llvm"]),
        (Dep::Git, _) => All(&["git"]),
        (Dep::GitLfs, _) => All(&["git-lfs"]),

        (Dep::Python3, Pacman) => All(&["python"]),
        (Dep::Python3, Brew) => All(&["python"]),
        (Dep::Python3, _) => All(&["python3"]),
        (Dep::PythonVenv, Apt) => All(&["python3-venv"]),
        (Dep::PythonVenv, Dnf) => All(&["python3"]),
        (Dep::PythonVenv, Pacman) => All(&["python"]),
        (Dep::PythonVenv, Zypper) => All(&["python3-pip"]),
        (Dep::PythonVenv, Apk) => All(&["python3"]),
        (Dep::PythonVenv, Brew) => All(&["python"]),
        (Dep::PythonPip, Pacman) => All(&["python-pip"]),
        (Dep::PythonPip, Apt | Dnf | Zypper) => All(&["python3-pip"]),
        (Dep::PythonPip, Apk) => All(&["py3-pip"]),
        (Dep::PythonPip, Brew) => All(&["python"]),
        (Dep::LibPython, Apt) => First(&[
            "libpython3.14",
            "libpython3.13",
            "libpython3.12",
            "libpython3.11",
        ]),
        (Dep::LibPython, Dnf) => All(&["python3-libs"]),
        (Dep::LibPython, Pacman) => All(&["python"]),
        (Dep::LibPython, Zypper) => First(&[
            "libpython3_13-1_0",
            "libpython3_12-1_0",
            "libpython3_11-1_0",
        ]),
        (Dep::LibPython, Apk) => All(&["python3"]),
        (Dep::LibPython, Brew) => All(&["python"]),

        (Dep::Go, Apt) => All(&["golang-go"]),
        (Dep::Go, Dnf) => All(&["golang"]),
        (Dep::Go, _) => All(&["go"]),
        (Dep::Node, Zypper) => First(&["nodejs-default", "nodejs22", "nodejs20"]),
        (Dep::Node, _) => All(&["nodejs", "npm"]),
        (Dep::Zig, Apt) => Manual(
            "Zig is not in Debian's or Ubuntu's repositories: use \"Install in my home folder\"",
        ),
        (Dep::Zig, Brew) => All(&["zig"]),
        (Dep::Zig, _) => All(&["zig"]),
        (Dep::Nim, Apt) => Manual(
            "Nim is not in Debian's stable repositories: use \"Install in my home folder\" (choosenim)",
        ),
        (Dep::Nim, Dnf) => Manual(
            "Nim is not packaged by Fedora (no \"nim\" package): use \"Install in my home folder\" (choosenim) -- or a toolbox of another distribution",
        ),
        (Dep::Nim, _) => All(&["nim"]),
        (Dep::Ghc, _) => Manual(
            "Haskell is installed with ghcup in your home folder (https://www.haskell.org/ghcup/): use \"Install in my home folder\"",
        ),
        (Dep::GhcLibs, Apt) => All(&["libgmp-dev", "libffi-dev", "libncurses-dev", "zlib1g-dev"]),
        (Dep::GhcLibs, Dnf | Zypper) => {
            All(&["gmp-devel", "libffi-devel", "ncurses-devel", "zlib-devel"])
        }
        (Dep::GhcLibs, Pacman) => All(&["gmp", "libffi", "ncurses", "zlib"]),
        (Dep::GhcLibs, Apk) => All(&["gmp-dev", "libffi-dev", "ncurses-dev", "zlib-dev"]),
        (Dep::GhcLibs, Brew) => All(&["gmp", "libffi"]),
        (Dep::Ocaml, _) => Manual(
            "OCaml is installed with opam in your home folder (https://opam.ocaml.org): use \"Install in my home folder\"",
        ),
        (Dep::OcamlBuild, Brew) => {
            Manual("xcode-select --install (make, patch, unzip and bzip2 come with Apple's tools)")
        }
        (Dep::OcamlBuild, _) => All(&["make", "patch", "unzip", "bzip2", "bubblewrap"]),
        (Dep::Rust, _) => Manual(
            "Rust is installed with rustup in your home folder (https://rustup.rs): use \"Install in my home folder\"",
        ),

        (Dep::Gtk3, Apt) => First(&["libgtk-3-0t64", "libgtk-3-0"]),
        (Dep::Gtk3, Dnf | Pacman) => All(&["gtk3"]),
        (Dep::Gtk3, Zypper) => All(&["libgtk-3-0"]),
        (Dep::Gtk3, Apk) => All(&["gtk+3.0"]),
        (Dep::Gtk3, Brew) => All(&["gtk+3"]),
        (Dep::Qt6, Apt) => All(&["libqt6widgets6"]),
        (Dep::Qt6, Dnf) => All(&["qt6-qtbase-gui"]),
        (Dep::Qt6, Pacman) => All(&["qt6-base"]),
        (Dep::Qt6, Zypper) => All(&["libQt6Widgets6"]),
        (Dep::Qt6, Apk) => All(&["qt6-qtbase"]),
        (Dep::Qt6, Brew) => All(&["qt@6"]),
        (Dep::Libnotify, Apt) => First(&["libnotify4"]),
        (Dep::Libnotify, Zypper) => All(&["libnotify4"]),
        (Dep::Libnotify, _) => All(&["libnotify"]),
        (Dep::XdgUtils, _) => All(&["xdg-utils"]),
        (Dep::Portal, Apt | Dnf | Pacman | Zypper | Apk | Brew) => {
            All(&["xdg-desktop-portal", "xdg-desktop-portal-gtk"])
        }
        (Dep::WlClipboard, _) => All(&["wl-clipboard"]),
        (Dep::Xclip, _) => All(&["xclip"]),
        (Dep::MonoFont, Apt) => All(&["fonts-firacode"]),
        (Dep::MonoFont, Dnf) => All(&["fira-code-fonts"]),
        (Dep::MonoFont, Pacman) => All(&["ttf-fira-code"]),
        (Dep::MonoFont, Zypper) => All(&["fira-code-fonts"]),
        (Dep::MonoFont, Apk) => All(&["font-fira-code"]),
        (Dep::MonoFont, Brew) => Manual("brew install --cask font-fira-code"),
        (Dep::Valgrind, _) => All(&["valgrind"]),
        (Dep::Perf, Apt) => First(&["linux-perf", "linux-tools-generic"]),
        (Dep::Perf, _) => All(&["perf"]),
        (Dep::Ssh, Apt | Apk) => All(&["openssh-client"]),
        (Dep::Ssh, Dnf | Zypper) => All(&["openssh-clients"]),
        (Dep::Ssh, Pacman) => All(&["openssh"]),
        (Dep::Ssh, Brew) => All(&["openssh"]),
        (Dep::Xz, Apt) => All(&["xz-utils", "tar"]),
        (Dep::Xz, _) => All(&["xz", "tar"]),
    }
}

/// Package managers in the table.
pub const MANAGERS: &[PackageManager] = &[
    PackageManager::Apt,
    PackageManager::Dnf,
    PackageManager::Pacman,
    PackageManager::Zypper,
    PackageManager::Apk,
    PackageManager::Brew,
];

/// `pm<TAB>dep key<TAB>kind<TAB>names...` for every combination: what
/// `scripts/linux/verify-sysdeps.sh` checks against the package databases.
pub fn table_tsv() -> String {
    let mut s = String::new();
    for pm in MANAGERS {
        for d in ALL {
            let (kind, names) = match packages(*d, *pm) {
                Pkgs::All(n) => ("all", n.join(" ")),
                Pkgs::First(n) => ("first", n.join(" ")),
                Pkgs::Manual(_) => ("manual", String::new()),
            };
            s.push_str(&format!(
                "{}\t{}\t{kind}\t{names}\n",
                pm.name(),
                info_of(*d).key
            ));
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_dependency_has_an_entry_or_an_explicit_alternative_for_every_manager() {
        for pm in MANAGERS {
            for d in ALL {
                match packages(*d, *pm) {
                    Pkgs::All(n) | Pkgs::First(n) => assert!(
                        !n.is_empty() && n.iter().all(|x| !x.is_empty() && !x.contains(' ')),
                        "{d:?} {pm:?}"
                    ),
                    Pkgs::Manual(text) => {
                        // 'Not packaged' says what to do: a command, or the home folder with a recipe.
                        let i = info_of(*d);
                        assert!(
                            text.contains("--") || text.contains("brew ") || i.userspace.is_some(),
                            "{d:?} {pm:?}: {text}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn keys_are_unique_and_found() {
        let mut keys: Vec<&str> = ALL.iter().map(|d| info_of(*d).key).collect();
        for d in ALL {
            assert_eq!(by_key(info_of(*d).key), Some(*d));
            assert_eq!(info_of(*d).dep, *d);
        }
        keys.sort();
        let n = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), n);
    }

    #[test]
    fn clangd_is_packaged_differently_per_distribution() {
        assert_eq!(
            packages(Dep::Clangd, PackageManager::Apt),
            Pkgs::All(&["clangd"])
        );
        assert_eq!(
            packages(Dep::Clangd, PackageManager::Dnf),
            Pkgs::All(&["clang-tools-extra"])
        );
        assert_eq!(
            packages(Dep::Clangd, PackageManager::Pacman),
            Pkgs::All(&["clang"])
        );
    }

    #[test]
    fn userspace_recipes_exist_for_the_tools_that_claim_one() {
        for d in ALL {
            if let Some(key) = info_of(*d).userspace {
                assert!(
                    crate::lang::install::recipe(key).is_some(),
                    "{d:?}: no recipe {key}"
                );
            }
        }
    }

    /// `SYSDEPS_DUMP=/path cargo test dump_table` writes the table for scripts/linux/verify-sysdeps.sh.
    #[test]
    #[ignore = "tool: writes the sysdeps table to SYSDEPS_DUMP"]
    fn dump_table() {
        let p = std::env::var_os("SYSDEPS_DUMP").expect("SYSDEPS_DUMP");
        std::fs::write(p, table_tsv()).unwrap();
    }

    #[test]
    fn the_dump_has_a_line_per_combination() {
        assert_eq!(table_tsv().lines().count(), MANAGERS.len() * ALL.len());
    }
}
