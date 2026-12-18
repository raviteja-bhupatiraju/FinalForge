//! The tools the installers are made with: where they are, and how to get
//! the missing ones.
//!
//! * Windows: Inno Setup's compiler (`ISCC.exe`: on the `PATH`, in
//!   Program Files, or per user in `%LOCALAPPDATA%\Programs`), WiX v4
//!   (`wix.exe`, a .NET tool in `%USERPROFILE%\.dotnet\tools`).  Final
//!   Forge offers to install them (winget's `JRSoftware.InnoSetup` for
//!   the current user; `dotnet tool install --global wix`), through the
//!   recipes of `crate::lang::install`.
//! * Linux (in WSL on Windows): `dpkg-deb`, `rpmbuild`, `appimagetool`,
//!   Alpine's `abuild`, and the language's build tool, found by one
//!   script ([`linux_detect_script`]) that also names the distribution's
//!   family, so the install commands fit it ([`linux_install_command`]).
//!
//! Detection takes its places as data ([`ToolEnv`]) so the tests give
//! their own.

use std::path::PathBuf;

/// Where Windows tools are looked for.
#[derive(Clone, Debug, Default)]
pub struct ToolEnv {
    /// The `PATH`'s folders.
    pub path: Vec<PathBuf>,
    /// `%ProgramFiles%` and `%ProgramFiles(x86)%`.
    pub program_files: Vec<PathBuf>,
    /// `%LOCALAPPDATA%`.
    pub local_app_data: Option<PathBuf>,
    /// `%USERPROFILE%`.
    pub user_profile: Option<PathBuf>,
}

impl ToolEnv {
    /// This machine's.
    pub fn system() -> ToolEnv {
        let var = |k: &str| std::env::var_os(k).map(PathBuf::from);
        ToolEnv {
            path: std::env::var_os("PATH")
                .map(|p| std::env::split_paths(&p).collect())
                .unwrap_or_default(),
            program_files: ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
                .iter()
                .filter_map(|k| var(k))
                .collect(),
            local_app_data: var("LOCALAPPDATA"),
            user_profile: var("USERPROFILE").or_else(|| var("HOME")),
        }
    }
}

/// The Inno Setup compiler: the `PATH` first, then where Inno Setup 6
/// (or 7) installs for all users and for one.
pub fn find_iscc(env: &ToolEnv) -> Option<PathBuf> {
    let mut c: Vec<PathBuf> = env.path.iter().map(|d| d.join("ISCC.exe")).collect();
    for v in ["Inno Setup 6", "Inno Setup 7"] {
        c.extend(env.program_files.iter().map(|d| d.join(v).join("ISCC.exe")));
        if let Some(l) = &env.local_app_data {
            c.push(l.join("Programs").join(v).join("ISCC.exe"));
        }
    }
    c.into_iter().find(|p| p.is_file())
}

/// WiX v4's command line tool: the `PATH`, then .NET's global tools.
pub fn find_wix(env: &ToolEnv) -> Option<PathBuf> {
    let mut c: Vec<PathBuf> = env.path.iter().map(|d| d.join("wix.exe")).collect();
    if let Some(h) = &env.user_profile {
        c.push(h.join(".dotnet").join("tools").join("wix.exe"));
    }
    c.into_iter().find(|p| p.is_file())
}

/// The Linux programs [`linux_detect_script`] looks for.
pub const LINUX_TOOLS: &[&str] = &[
    "cargo",
    "nimble",
    "zig",
    "uv",
    "dpkg-deb",
    "rpmbuild",
    "appimagetool",
    "abuild",
    "apk",
    "desktop-file-validate",
    "unshare",
    "curl",
];

/// What a Linux system has.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinuxTools {
    /// `ID` and `ID_LIKE` of `/etc/os-release` (`arch`, `ubuntu debian`).
    pub os: String,
    /// The programs found: `(name, path)`.
    pub found: Vec<(String, String)>,
}

impl LinuxTools {
    pub fn has(&self, name: &str) -> bool {
        self.found.iter().any(|(n, _)| n == name)
    }
    /// The distribution's family (`debian`, `fedora`, `suse`, `arch`,
    /// `alpine`, or empty).
    pub fn family(&self) -> &'static str {
        let os = self.os.to_ascii_lowercase();
        let words: Vec<&str> = os.split_whitespace().collect();
        for (fam, ids) in [
            ("alpine", &["alpine"][..]),
            ("debian", &["debian", "ubuntu"]),
            ("fedora", &["fedora", "rhel", "centos"]),
            ("suse", &["suse", "opensuse"]),
            ("arch", &["arch"]),
        ] {
            if words.iter().any(|w| ids.iter().any(|id| w.contains(id))) {
                return fam;
            }
        }
        ""
    }
}

/// The script that prints `os|<ID> <ID_LIKE>` and `tool|<name>|<path>`
/// for each of [`LINUX_TOOLS`] found.
pub fn linux_detect_script() -> String {
    format!(
        r#". /etc/os-release 2>/dev/null; echo "os|${{ID:-}} ${{ID_LIKE:-}}"; for t in {}; do p=$(command -v $t 2>/dev/null) && echo "tool|$t|$p"; done; true"#,
        LINUX_TOOLS.join(" ")
    )
}

/// [`linux_detect_script`]'s output read.
pub fn parse_linux_tools(output: &str) -> LinuxTools {
    let mut t = LinuxTools::default();
    for l in output.lines() {
        let l = l.trim();
        if let Some(os) = l.strip_prefix("os|") {
            t.os = os.trim().to_string();
        } else if let Some(rest) = l.strip_prefix("tool|")
            && let Some((name, path)) = rest.split_once('|')
            && LINUX_TOOLS.contains(&name)
            && path.starts_with('/')
        {
            t.found.push((name.to_string(), path.to_string()));
        }
    }
    t
}

/// Where appimagetool comes from: a fixed release of the AppImage project, and the SHA-256 of
/// that file (GitHub's release digest).  Bump both together.
pub const APPIMAGETOOL_URL: &str =
    "https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage";
pub const APPIMAGETOOL_SHA256: &str =
    "ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0";

/// The command that installs Linux tool `tool` on a system of `family`
/// (`None`: nothing to install it with); `sudo` where the package manager
/// needs it.  appimagetool needs no root: it goes in `~/.local/bin`.
pub fn linux_install_command(tool: &str, family: &str) -> Option<String> {
    if tool == "appimagetool" {
        return Some(format!(
            "mkdir -p ~/.local/bin && cd ~/.local/bin && curl -fL --retry 2 -o appimagetool.part {APPIMAGETOOL_URL} && echo '{APPIMAGETOOL_SHA256}  appimagetool.part' | sha256sum -c - && chmod +x appimagetool.part && mv -f appimagetool.part ~/.local/bin/appimagetool"
        ));
    }
    let pkg = match (tool, family) {
        ("dpkg-deb", "arch") => "dpkg",
        ("dpkg-deb", "debian") => "dpkg-dev",
        ("dpkg-deb", "fedora" | "suse") => "dpkg",
        ("rpmbuild", "arch") => "rpm-tools",
        ("rpmbuild", "debian") => "rpm",
        ("rpmbuild", "fedora" | "suse") => "rpm-build",
        ("rpmbuild", "alpine") => "rpm",
        ("dpkg-deb", "alpine") => "dpkg",
        ("abuild", "alpine") => "abuild",
        _ => return None,
    };
    Some(match family {
        "arch" => format!("sudo pacman -S --needed --noconfirm {pkg}"),
        "debian" => format!("sudo apt-get install -y {pkg}"),
        "fedora" => format!("sudo dnf install -y {pkg}"),
        "suse" => format!("sudo zypper install -y {pkg}"),
        "alpine" => format!("sudo apk add {pkg}"),
        _ => return None,
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn appimagetool_is_installed_only_with_the_pinned_content() {
        use std::os::unix::fs::PermissionsExt;
        assert!(
            !APPIMAGETOOL_URL.contains("/continuous/"),
            "a release that moves"
        );
        let home = std::env::temp_dir().join(format!("appimagetool-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("fake")).unwrap();
        // A curl that "downloads" something else: `-o <file>` gets it.
        let curl = home.join("fake/curl");
        std::fs::write(
            &curl,
            "#!/bin/sh\nwhile [ \"$1\" != -o ]; do shift; done\necho tampered > \"$2\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o755)).unwrap();
        let install = |cmd: &str| {
            std::process::Command::new("sh")
                .args(["-c", cmd])
                .env("HOME", &home)
                .env(
                    "PATH",
                    format!(
                        "{}:{}",
                        home.join("fake").display(),
                        std::env::var("PATH").unwrap()
                    ),
                )
                .output()
                .unwrap()
                .status
                .success()
        };
        let cmd = linux_install_command("appimagetool", "").unwrap();
        let tool = home.join(".local/bin/appimagetool");
        assert!(!install(&cmd), "a wrong file was accepted");
        assert!(!tool.exists());
        // The same file under its own hash goes in.
        let sum = std::process::Command::new("sh")
            .args(["-c", "echo tampered | sha256sum | cut -d' ' -f1"])
            .output()
            .unwrap();
        let sum = String::from_utf8(sum.stdout).unwrap();
        assert!(install(&cmd.replace(APPIMAGETOOL_SHA256, sum.trim())));
        assert!(tool.exists());
        let _ = std::fs::remove_dir_all(&home);
    }
}
