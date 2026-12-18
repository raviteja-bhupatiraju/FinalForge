//! Installing tools in the user's home folder from the projects' own
//! release archives (CMake, Ninja, Zig, Node.js, Qt through aqt): no
//! administrator rights.  They go to `~/.local/share/<app>/tools/<tool>-<version>`
//! and the IDE adds their `bin` folders to its own tool paths (it does not
//! touch the shell profile).  Go and clangd (Linux) are here too (PKG-11).  Rust and Nim have their own
//! recipes in `lang::install`.

use std::path::{Path, PathBuf};

/// Archive formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Tar,
    Zip,
}

/// One downloadable tool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spec {
    pub key: &'static str,
    pub name: &'static str,
    pub version: &'static str,
    pub url: String,
    pub kind: Kind,
    /// Leading folders removed when unpacking.
    pub strip: usize,
    /// The folder with the programs, relative to the tool's folder.
    pub bin: &'static str,
    /// The program that proves it works.
    pub program: &'static str,
    /// The archive's SHA-256 (lower-case hex) from the vendor's published
    /// checksums; `None` makes [`install`] refuse (nothing unchecked is unpacked).
    pub sha256: Option<&'static str>,
}

/// Pinned releases (bump here).
pub const CMAKE_VERSION: &str = "3.31.8";
pub const NINJA_VERSION: &str = "1.13.1";
pub const ZIG_VERSION: &str = "0.15.1";
pub const NODE_VERSION: &str = "24.11.0";
pub const GO_VERSION: &str = "1.27.4";
pub const CLANGD_VERSION: &str = "23.1.0";

// SHA-256 of each archive, from the vendors' checksum files for exactly these
// versions: cmake-<v>-SHA-256.txt, GitHub's release digest (ninja),
// ziglang.org/download/index.json, nodejs.org SHASUMS256.txt.  Bump with the version.
pub const CMAKE_SHA256_X86_64: &str =
    "630615d8e98ac33eba7fbe472626dff5c899c85af3c024585ae109166a6909d0";
pub const CMAKE_SHA256_AARCH64: &str =
    "609735983e3bdf24b6ab379d918458d64196fe72b98226f62dd5e9fe7b2997cc";
pub const NINJA_SHA256_X86_64: &str =
    "0830252db77884957a1a4b87b05a1e2d9b5f658b8367f82999a941884cbe0238";
pub const NINJA_SHA256_AARCH64: &str =
    "740f1b9f9d8ae68438240a6a2f3f7a27fc8b1946d2024a6a6b25857ee877987b";
pub const ZIG_SHA256_X86_64: &str =
    "c61c5da6edeea14ca51ecd5e4520c6f4189ef5250383db33d01848293bfafe05";
pub const ZIG_SHA256_AARCH64: &str =
    "bb4a8d2ad735e7fba764c497ddf4243cb129fece4148da3222a7046d3f1f19fe";
pub const NODE_SHA256_X64: &str =
    "46da9a098973ab7ba4fca76945581ecb2eaf468de347173897044382f10e0a0a";
pub const NODE_SHA256_ARM64: &str =
    "33a6673b2c7bffeae9deec7f9f8b31aad9119b08f13d49b2ca3ee3bebfe8260f";
// Go: go.dev/dl/?mode=json; clangd: the GitHub release digest (the project publishes
// a Linux build for x86-64 only).
pub const GO_SHA256_AMD64: &str =
    "7226736c2339719cda28fbf3a54d71aa63bcefe376e98cef00034268dab24840";
pub const GO_SHA256_ARM64: &str =
    "3392582988a273a87ab5043ee1b2c9c17a2c3c00580bf9326c47a2e0aaaeac92";
pub const CLANGD_SHA256_X86_64: &str =
    "e53b1a96196095faedb7642cf64964f7fb9ad4a0c1f00dd2c172a3d9dcbafdfd";
pub const QT_VERSION: &str = "6.8.3";

/// The keys [`spec`] knows (plus `qt`, which is a script).
pub const KEYS: &[&str] = &["cmake", "ninja", "zig", "node", "go"];

/// Tools with a download for x86-64 only.
pub const X86_ONLY_KEYS: &[&str] = &["clangd"];

/// The release of `key` for CPU `arch` (`std::env::consts::ARCH`).
pub fn spec(key: &str, arch: &str) -> Option<Spec> {
    let aarch64 = matches!(arch, "aarch64" | "arm64");
    if !aarch64 && arch != "x86_64" {
        return None;
    }
    Some(match key {
        "cmake" => Spec {
            key: "cmake",
            name: "CMake",
            version: CMAKE_VERSION,
            url: format!(
                "https://github.com/Kitware/CMake/releases/download/v{CMAKE_VERSION}/cmake-{CMAKE_VERSION}-linux-{}.tar.gz",
                if aarch64 { "aarch64" } else { "x86_64" }
            ),
            kind: Kind::Tar,
            strip: 1,
            bin: "bin",
            program: "cmake",
            sha256: Some(if aarch64 {
                CMAKE_SHA256_AARCH64
            } else {
                CMAKE_SHA256_X86_64
            }),
        },
        "ninja" => Spec {
            key: "ninja",
            name: "Ninja",
            version: NINJA_VERSION,
            url: format!(
                "https://github.com/ninja-build/ninja/releases/download/v{NINJA_VERSION}/ninja-linux{}.zip",
                if aarch64 { "-aarch64" } else { "" }
            ),
            kind: Kind::Zip,
            strip: 0,
            bin: ".",
            program: "ninja",
            sha256: Some(if aarch64 {
                NINJA_SHA256_AARCH64
            } else {
                NINJA_SHA256_X86_64
            }),
        },
        "zig" => Spec {
            key: "zig",
            name: "Zig",
            version: ZIG_VERSION,
            url: format!(
                "https://ziglang.org/download/{ZIG_VERSION}/zig-{}-linux-{ZIG_VERSION}.tar.xz",
                if aarch64 { "aarch64" } else { "x86_64" }
            ),
            kind: Kind::Tar,
            strip: 1,
            bin: ".",
            program: "zig",
            sha256: Some(if aarch64 {
                ZIG_SHA256_AARCH64
            } else {
                ZIG_SHA256_X86_64
            }),
        },
        "node" => Spec {
            key: "node",
            name: "Node.js",
            version: NODE_VERSION,
            url: format!(
                "https://nodejs.org/dist/v{NODE_VERSION}/node-v{NODE_VERSION}-linux-{}.tar.xz",
                if aarch64 { "arm64" } else { "x64" }
            ),
            kind: Kind::Tar,
            strip: 1,
            bin: "bin",
            program: "node",
            sha256: Some(if aarch64 {
                NODE_SHA256_ARM64
            } else {
                NODE_SHA256_X64
            }),
        },
        "go" => Spec {
            key: "go",
            name: "Go",
            version: GO_VERSION,
            url: format!(
                "https://go.dev/dl/go{GO_VERSION}.linux-{}.tar.gz",
                if aarch64 { "arm64" } else { "amd64" }
            ),
            kind: Kind::Tar,
            strip: 1,
            bin: "bin",
            program: "go",
            sha256: Some(if aarch64 {
                GO_SHA256_ARM64
            } else {
                GO_SHA256_AMD64
            }),
        },
        "clangd" if !aarch64 => Spec {
            key: "clangd",
            name: "clangd",
            version: CLANGD_VERSION,
            url: format!(
                "https://github.com/clangd/clangd/releases/download/{CLANGD_VERSION}/clangd-linux-{CLANGD_VERSION}.zip"
            ),
            kind: Kind::Zip,
            strip: 1,
            bin: "bin",
            program: "clangd",
            sha256: Some(CLANGD_SHA256_X86_64),
        },
        _ => return None,
    })
}

/// `~/.local/share/<app>/tools` (`$XDG_DATA_HOME` honored).
pub fn tools_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| crate::lang::home_dir().map(|h| h.join(".local").join("share")))?;
    Some(base.join(super::APP_DIR).join("tools"))
}

/// The folder a spec installs to.
pub fn dest_of(root: &Path, s: &Spec) -> PathBuf {
    root.join(format!("{}-{}", s.key, s.version))
}

/// The `bin` folders of what is installed under `root` (for the IDE's tool paths).
pub fn bin_dirs(root: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for e in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let p = e.path();
        let b = p.join("bin");
        if b.is_dir() {
            out.push(b);
        } else if p.is_dir() {
            out.push(p);
        }
    }
    out.sort();
    out.reverse();
    out
}

/// What the confirmation shows for `key`.
pub fn describe(key: &str) -> String {
    match spec(key, std::env::consts::ARCH) {
        Some(s) => format!(
            "download {} {} from {} and unpack it into {}",
            s.name,
            s.version,
            s.url,
            tools_dir()
                .map(|d| dest_of(&d, &s).display().to_string())
                .unwrap_or_else(|| "~/.local/share".into())
        ),
        None if key == "qt" => format!(
            "install aqtinstall in a virtual environment and download Qt {QT_VERSION} (gcc_64) into {}",
            tools_dir()
                .map(|d| d.join("qt").display().to_string())
                .unwrap_or_default()
        ),
        None => format!("install {key}"),
    }
}

/// A lock file per tool: two installs of one tool at once would truncate each other's download
/// and delete each other's staging folder (PKG-20).  A lock older than two hours is stale.
struct InstallLock(PathBuf);

impl InstallLock {
    fn take(root: &Path, key: &str, name: &str) -> Result<InstallLock, String> {
        use std::io::ErrorKind;
        let path = root.join(format!(".{key}.lock"));
        let _ = std::fs::create_dir_all(root);
        for _ in 0..2 {
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(_) => return Ok(InstallLock(path)),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                    let young = std::fs::metadata(&path)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|m| m.elapsed().ok())
                        .is_none_or(|age| age < std::time::Duration::from_secs(2 * 3600));
                    if young {
                        return Err(format!(
                            "{name} is being installed by another Final Forge (remove {} if that is not so)",
                            path.display()
                        ));
                    }
                    let _ = std::fs::remove_file(&path);
                }
                Err(e) => return Err(format!("{}: {e}", path.display())),
            }
        }
        Err(format!("{}: could not be locked", path.display()))
    }
}

impl Drop for InstallLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Downloads and unpacks `key`, telling `report` what happens.
pub fn install(key: &str, report: &dyn Fn(String)) -> Result<PathBuf, String> {
    install_while(key, report, &|| true)
}

/// [`install`] whose `tar` and Qt steps run on the cancelable runner (PKG-12): their output
/// goes to `report` and the user's Cancel (`keep_running` turns false) ends them.
pub fn install_while(
    key: &str,
    report: &dyn Fn(String),
    keep_running: &dyn Fn() -> bool,
) -> Result<PathBuf, String> {
    if key == "qt" {
        return install_qt(report, keep_running);
    }
    let s = spec(key, std::env::consts::ARCH).ok_or_else(|| {
        format!(
            "there is no download of {key} for this CPU ({})",
            std::env::consts::ARCH
        )
    })?;
    let root = tools_dir().ok_or("the home folder is not known")?;
    let dest = dest_of(&root, &s);
    let bin = dest.join(s.bin);
    if bin.join(s.program).is_file() {
        report(format!(
            "{} {} is installed in {} already",
            s.name,
            s.version,
            dest.display()
        ));
        return Ok(bin);
    }
    let want = s.sha256.ok_or_else(|| format!("no SHA-256 is pinned for {} {} on this CPU: it cannot be checked, so it was not downloaded", s.name, s.version))?;
    std::fs::create_dir_all(&root).map_err(|e| format!("{}: {e}", root.display()))?;
    let _lock = InstallLock::take(&root, s.key, s.name)?;
    let part = root.join(format!(".{}-{}.download", s.key, s.version));
    report(format!("Downloading {}", s.url));
    // Three tries, as the network drops now and then.
    let mut fetched = Err(String::new());
    for _ in 0..3 {
        fetched = crate::httpcompat::download(&s.url, &part, 1 << 30, 1800);
        if fetched.is_ok() {
            break;
        }
    }
    if let Err(e) = fetched {
        let _ = std::fs::remove_file(&part);
        return Err(format!("the download of {} failed: {e}", s.url));
    }
    report("Checking its SHA-256...".into());
    let got = {
        use sha2::{Digest, Sha256};
        std::fs::File::open(&part).and_then(|mut f| {
            let mut h = Sha256::new();
            std::io::copy(&mut f, &mut h)?;
            Ok(h.finalize()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>())
        })
    };
    match got {
        Ok(g) if g == want => {}
        Ok(g) => {
            let _ = std::fs::remove_file(&part);
            return Err(format!(
                "the download's SHA-256 is {g}, not the pinned {want}: it was not unpacked"
            ));
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            return Err(format!("{}: {e}", part.display()));
        }
    }
    let staging = root.join(format!(".{}-{}.unpack", s.key, s.version));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    report(format!("Unpacking into {}", dest.display()));
    let unpacked = match s.kind {
        Kind::Tar => {
            let mut tar = std::process::Command::new("tar");
            tar.arg("-xf")
                .arg(&part)
                .arg("-C")
                .arg(&staging)
                .arg(format!("--strip-components={}", s.strip));
            match crate::toolchain::run_while(tar, "tar", report, keep_running) {
                Ok(()) => Ok(()),
                Err(e) if e == "canceled" => Err(e),
                Err(_) => Err("tar could not unpack the archive (is xz installed?)".to_string()),
            }
        }
        Kind::Zip => unzip(&part, &staging),
    };
    let _ = std::fs::remove_file(&part);
    if let Err(e) = unpacked {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(e);
    }
    if !staging.join(s.bin).join(s.program).is_file() {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(format!(
            "the archive has no {} (the release layout changed?)",
            s.program
        ));
    }
    let _ = std::fs::remove_dir_all(&dest);
    std::fs::rename(&staging, &dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    report(format!("{} {} is in {}", s.name, s.version, bin.display()));
    Ok(bin)
}

fn unzip(archive: &Path, to: &Path) -> Result<(), String> {
    let f = std::fs::File::open(archive).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
    for i in 0..z.len() {
        let mut e = z.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = e.enclosed_name() else {
            continue;
        };
        let out = to.join(rel);
        if e.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(p) = out.parent() {
            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let mut w = std::fs::File::create(&out).map_err(|e| e.to_string())?;
        std::io::copy(&mut e, &mut w).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = e.unix_mode().unwrap_or(0o755) | 0o100;
            let _ = std::fs::set_permissions(&out, std::fs::Permissions::from_mode(mode));
        }
    }
    Ok(())
}

/// Qt for the optional Qt backend: aqtinstall in a virtual environment
/// (the Qt project's installer needs Python; the download is large).
fn install_qt(report: &dyn Fn(String), keep_running: &dyn Fn() -> bool) -> Result<PathBuf, String> {
    let root = tools_dir().ok_or("the home folder is not known")?;
    let qt = root.join("qt");
    let _lock = InstallLock::take(&root, "qt", "Qt")?;
    let script = r#"set -e; mkdir -p "$1"; python3 -m venv "$1/aqt-venv"; "$1/aqt-venv/bin/pip" install -q aqtinstall; "$1/aqt-venv/bin/aqt" install-qt linux desktop "$3" linux_gcc_64 -O "$2""#;
    report(format!(
        "Installing Qt {QT_VERSION} with aqtinstall (a large download)"
    ));
    let mut sh = std::process::Command::new("sh");
    sh.arg("-c")
        .arg(script)
        .arg("sh")
        .arg(&root)
        .arg(&qt)
        .arg(QT_VERSION);
    match crate::toolchain::run_while(sh, "aqtinstall", report, keep_running) {
        Ok(()) => Ok(qt),
        Err(e) if e == "canceled" => Err(e),
        Err(_) => {
            Err("aqtinstall failed (needs python3 with venv: install python3-venv first)".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_has_a_release_for_both_cpus() {
        for k in KEYS {
            for arch in ["x86_64", "aarch64"] {
                let s = spec(k, arch).unwrap_or_else(|| panic!("{k} {arch}"));
                assert!(s.url.starts_with("https://"), "{}", s.url);
                assert!(s.url.contains(s.version), "{}", s.url);
            }
            assert!(spec(k, "riscv64").is_none());
        }
        for k in X86_ONLY_KEYS {
            let s = spec(k, "x86_64").unwrap_or_else(|| panic!("{k}"));
            assert!(
                s.url.starts_with("https://") && s.url.contains(s.version),
                "{}",
                s.url
            );
            assert!(s.sha256.is_some_and(|h| h.len() == 64));
            assert!(spec(k, "aarch64").is_none());
        }
    }

    #[test]
    fn urls_follow_each_projects_naming() {
        assert_eq!(
            spec("cmake", "x86_64").unwrap().url,
            format!(
                "https://github.com/Kitware/CMake/releases/download/v{CMAKE_VERSION}/cmake-{CMAKE_VERSION}-linux-x86_64.tar.gz"
            )
        );
        assert!(
            spec("node", "aarch64")
                .unwrap()
                .url
                .ends_with("linux-arm64.tar.xz")
        );
        assert!(
            spec("zig", "x86_64")
                .unwrap()
                .url
                .contains("zig-x86_64-linux-")
        );
        assert!(
            spec("ninja", "aarch64")
                .unwrap()
                .url
                .ends_with("ninja-linux-aarch64.zip")
        );
    }

    #[test]
    fn bin_dirs_prefers_bin_and_falls_back_to_the_folder() {
        let root = std::env::temp_dir().join(format!("sysdeps-tools-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("cmake-1").join("bin")).unwrap();
        std::fs::create_dir_all(root.join("zig-1")).unwrap();
        std::fs::write(root.join("note.txt"), "x").unwrap();
        let d = bin_dirs(&root);
        assert!(
            d.contains(&root.join("cmake-1").join("bin"))
                && d.contains(&root.join("zig-1"))
                && d.len() == 2,
            "{d:?}"
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Downloads every release for real (needs the network, some hundred MB):
    /// `cargo test -p final-forge --lib -- --ignored userspace_downloads`.
    #[test]
    #[ignore = "needs the internet"]
    fn userspace_downloads_install_and_run() {
        let dir = std::env::temp_dir().join(format!("sysdeps-real-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // SAFETY: this test runs alone (--ignored, one test).
        unsafe { std::env::set_var("XDG_DATA_HOME", &dir) };
        for key in KEYS {
            let bin = install(key, &|l| eprintln!("{l}")).unwrap_or_else(|e| panic!("{key}: {e}"));
            let program = spec(key, std::env::consts::ARCH).unwrap().program;
            let out = std::process::Command::new(bin.join(program))
                .arg(if *key == "zig" {
                    "version"
                } else {
                    "--version"
                })
                .output()
                .unwrap();
            assert!(out.status.success(), "{key}: {out:?}");
            eprintln!(
                "{key}: {}",
                String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .next()
                    .unwrap_or("")
            );
        }
        assert_eq!(bin_dirs(&tools_dir().unwrap()).len(), KEYS.len());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_second_install_of_a_tool_is_refused_while_the_first_holds_its_lock() {
        // PKG-20
        let root = std::env::temp_dir().join(format!("sysdeps-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let first = InstallLock::take(&root, "cmake", "CMake").unwrap();
        let e = InstallLock::take(&root, "cmake", "CMake").err().unwrap();
        assert!(
            e.contains("is being installed by another Final Forge"),
            "{e}"
        );
        assert!(
            InstallLock::take(&root, "zig", "Zig").is_ok(),
            "another tool is free"
        );
        drop(first);
        assert!(InstallLock::take(&root, "cmake", "CMake").is_ok());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_description_names_url_and_folder() {
        let t = describe("cmake");
        assert!(
            t.contains("github.com/Kitware") && t.contains(super::super::APP_DIR),
            "{t}"
        );
    }
}
