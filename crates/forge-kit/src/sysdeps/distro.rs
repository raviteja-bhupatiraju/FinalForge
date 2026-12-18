//! The Linux distribution, its package manager and the desktop, read from
//! `/etc/os-release` and the environment.  Everything here is a pure
//! function of its inputs ([`OsRelease::parse`], [`Distro::from_release`],
//! [`Desktop::from_env`]) so the tests feed it fixtures; [`Distro::detect`]
//! and [`Desktop::detect`] read the real system.

use std::collections::HashMap;

/// The package managers the IDE can drive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PackageManager {
    Apt,
    Dnf,
    Pacman,
    Zypper,
    Apk,
    /// macOS: Homebrew (listed in the table, not tested).
    Brew,
}

impl PackageManager {
    /// The program that is run.
    pub fn program(self) -> &'static str {
        match self {
            PackageManager::Apt => "apt-get",
            PackageManager::Dnf => "dnf",
            PackageManager::Pacman => "pacman",
            PackageManager::Zypper => "zypper",
            PackageManager::Apk => "apk",
            PackageManager::Brew => "brew",
        }
    }
    /// Its name in words.
    pub fn name(self) -> &'static str {
        match self {
            PackageManager::Apt => "apt",
            PackageManager::Dnf => "dnf",
            PackageManager::Pacman => "pacman",
            PackageManager::Zypper => "zypper",
            PackageManager::Apk => "apk",
            PackageManager::Brew => "Homebrew",
        }
    }
}

/// Why the system's packages cannot be installed from the IDE.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Immutable {
    /// Fedora Silverblue, Kinoite, Bazzite, CoreOS (rpm-ostree).
    RpmOstree,
    /// SteamOS: the root file system is read-only.
    SteamOs,
    /// NixOS: packages are declared in the configuration.
    NixOs,
    /// openSUSE MicroOS, Aeon, Kalpa (transactional-update).
    Transactional,
}

/// The distribution family and what follows from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Distro {
    /// `ID` of os-release (`debian`).
    pub id: String,
    /// `PRETTY_NAME` or `NAME`.
    pub name: String,
    /// `VERSION_ID`.
    pub version: String,
    /// The package manager, if the family is known.
    pub manager: Option<PackageManager>,
    /// Set when the system is image based or declarative.
    pub immutable: Option<Immutable>,
    /// Inside a toolbox, distrobox or other container: packages install
    /// there even when the host is immutable.
    pub in_container: bool,
}

/// The fields of `/etc/os-release` (`KEY=value`, values optionally quoted).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OsRelease(pub HashMap<String, String>);

impl OsRelease {
    pub fn parse(text: &str) -> OsRelease {
        let mut m = HashMap::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let v = v.trim();
            let v = if v.len() >= 2
                && ((v.starts_with('"') && v.ends_with('"'))
                    || (v.starts_with('\'') && v.ends_with('\'')))
            {
                &v[1..v.len() - 1]
            } else {
                v
            };
            m.insert(
                k.trim().to_string(),
                v.replace("\\\"", "\"").replace("\\\\", "\\"),
            );
        }
        OsRelease(m)
    }
    pub fn get(&self, key: &str) -> &str {
        self.0.get(key).map(String::as_str).unwrap_or("")
    }
    /// `ID` then each `ID_LIKE` word, lower case.
    pub fn family_words(&self) -> Vec<String> {
        std::iter::once(self.get("ID"))
            .chain(self.get("ID_LIKE").split_whitespace())
            .filter(|w| !w.is_empty())
            .map(|w| w.to_ascii_lowercase())
            .collect()
    }
}

/// Facts about the running system that are not in os-release.
#[derive(Clone, Copy, Debug, Default)]
pub struct HostFacts {
    /// `/run/ostree-booted` exists.
    pub ostree_booted: bool,
    /// `/run/.containerenv`, `/.dockerenv` or `$container`: a container.
    pub container: bool,
}

impl Distro {
    /// The distribution described by `rel` on a host with `facts`.
    pub fn from_release(rel: &OsRelease, facts: HostFacts) -> Distro {
        let words = rel.family_words();
        let has = |names: &[&str]| words.iter().any(|w| names.contains(&w.as_str()));
        let variant = rel.get("VARIANT_ID").to_ascii_lowercase();
        let manager = if has(&[
            "debian",
            "ubuntu",
            "linuxmint",
            "mint",
            "pop",
            "raspbian",
            "kali",
            "elementary",
            "zorin",
            "neon",
            "devuan",
            "mx",
        ]) {
            Some(PackageManager::Apt)
        } else if has(&[
            "fedora",
            "rhel",
            "centos",
            "rocky",
            "almalinux",
            "alma",
            "ol",
            "amzn",
            "nobara",
        ]) {
            Some(PackageManager::Dnf)
        } else if has(&[
            "arch",
            "manjaro",
            "endeavouros",
            "garuda",
            "cachyos",
            "artix",
            "steamos",
            "archarm",
        ]) {
            Some(PackageManager::Pacman)
        } else if has(&[
            "suse",
            "opensuse",
            "opensuse-leap",
            "opensuse-tumbleweed",
            "sles",
            "sled",
        ]) || words.iter().any(|w| w.starts_with("opensuse"))
        {
            Some(PackageManager::Zypper)
        } else if has(&["alpine", "postmarketos"]) {
            Some(PackageManager::Apk)
        } else {
            None
        };
        let ostree_variants = [
            "silverblue",
            "kinoite",
            "sericea",
            "onyx",
            "iot",
            "coreos",
            "sway-atomic",
            "budgie-atomic",
            "cosmic-atomic",
            "lazurite",
            "bazzite",
        ];
        let immutable = if has(&["nixos"]) {
            Some(Immutable::NixOs)
        } else if has(&["steamos"]) {
            Some(Immutable::SteamOs)
        } else if facts.ostree_booted
            || ostree_variants.contains(&variant.as_str())
            || words.iter().any(|w| w == "bazzite")
        {
            Some(Immutable::RpmOstree)
        } else if matches!(
            variant.as_str(),
            "microos" | "aeon" | "kalpa" | "transactional" | "leap-micro"
        ) || rel.get("VARIANT").to_ascii_lowercase().contains("micro")
        {
            Some(Immutable::Transactional)
        } else {
            None
        };
        let name = [rel.get("PRETTY_NAME"), rel.get("NAME"), rel.get("ID")]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or("Linux")
            .to_string();
        Distro {
            id: rel.get("ID").to_string(),
            name,
            version: rel.get("VERSION_ID").to_string(),
            manager,
            immutable,
            in_container: facts.container,
        }
    }

    /// The running system (`/etc/os-release`, else `/usr/lib/os-release`).
    #[cfg(target_os = "linux")]
    pub fn detect() -> Distro {
        let text = std::fs::read_to_string("/etc/os-release")
            .or_else(|_| std::fs::read_to_string("/usr/lib/os-release"))
            .unwrap_or_default();
        let facts = HostFacts {
            ostree_booted: std::path::Path::new("/run/ostree-booted").exists(),
            container: std::path::Path::new("/run/.containerenv").exists()
                || std::path::Path::new("/.dockerenv").exists()
                || std::env::var_os("container").is_some()
                || std::env::var_os("DISTROBOX_ENTER_PATH").is_some(),
        };
        Distro::from_release(&OsRelease::parse(&text), facts)
    }

    /// macOS: Homebrew; Windows: none (winget is the install recipes' part).
    #[cfg(not(target_os = "linux"))]
    pub fn detect() -> Distro {
        let (id, name, manager) = if cfg!(target_os = "macos") {
            ("macos", "macOS", Some(PackageManager::Brew))
        } else {
            ("windows", "Windows", None)
        };
        Distro {
            id: id.into(),
            name: name.into(),
            version: String::new(),
            manager,
            immutable: None,
            in_container: false,
        }
    }

    /// The package manager to drive, `None` on an immutable system (outside
    /// a container) or an unknown family.
    pub fn usable_manager(&self) -> Option<PackageManager> {
        match (self.manager, self.immutable) {
            (m, None) => m,
            (m, Some(_)) if self.in_container => m,
            _ => None,
        }
    }

    /// Why packages cannot be installed here, in words, with what to do.
    pub fn immutable_message(&self) -> Option<String> {
        let imm = self.immutable?;
        if self.in_container {
            return None;
        }
        let what = match imm {
            Immutable::RpmOstree => format!(
                "{} is an image-based system (rpm-ostree): layering packages needs a reboot and is not done from the IDE.",
                self.name
            ),
            Immutable::SteamOs => format!(
                "{} has a read-only system partition: packages installed there are lost on the next update.",
                self.name
            ),
            Immutable::NixOs => format!(
                "{} installs packages from its configuration, not with a command the IDE can run.",
                self.name
            ),
            Immutable::Transactional => format!(
                "{} is a transactional system: packages are layered with a reboot, not from the IDE.",
                self.name
            ),
        };
        let how = match imm {
            Immutable::NixOs => {
                "Add the packages to configuration.nix or a flake, run `nix-shell -p cmake gcc gdb`, or use \"Install in my home folder\" for the tools that have one (Rust, clangd, CMake, Ninja, Zig, Go, Node)."
            }
            _ => {
                "Use a toolbox or distrobox container (`toolbox create`, then start Final Forge inside it) or choose \"Install in my home folder\", which needs no administrator rights."
            }
        };
        Some(format!("{what}\n{how}"))
    }
}

/// The desktop environment, as far as it matters to the IDE.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesktopKind {
    Gnome,
    Kde,
    Xfce,
    Cinnamon,
    Mate,
    Lxqt,
    Budgie,
    Cosmic,
    Sway,
    Hyprland,
    Other,
    Unknown,
}

/// Wayland or X11.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionType {
    Wayland,
    X11,
    Tty,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Desktop {
    pub kind: DesktopKind,
    pub session: SessionType,
}

impl Desktop {
    /// From `XDG_CURRENT_DESKTOP` (a colon separated list, `ubuntu:GNOME`),
    /// `XDG_SESSION_TYPE`, `WAYLAND_DISPLAY` and `DISPLAY`.
    pub fn from_env(
        current: &str,
        session_type: &str,
        wayland_display: bool,
        display: bool,
    ) -> Desktop {
        let words: Vec<String> = current
            .split(':')
            .map(|w| w.trim().to_ascii_lowercase())
            .filter(|w| !w.is_empty())
            .collect();
        let has = |n: &str| words.iter().any(|w| w == n);
        let kind = if words.is_empty() {
            DesktopKind::Unknown
        } else if has("kde") || has("plasma") {
            DesktopKind::Kde
        } else if has("gnome")
            || has("gnome-classic")
            || has("unity")
            || has("ubuntu")
            || has("pop")
            || has("gnome-flashback")
        {
            DesktopKind::Gnome
        } else if has("x-cinnamon") || has("cinnamon") {
            DesktopKind::Cinnamon
        } else if has("xfce") {
            DesktopKind::Xfce
        } else if has("mate") {
            DesktopKind::Mate
        } else if has("lxqt") {
            DesktopKind::Lxqt
        } else if has("budgie") {
            DesktopKind::Budgie
        } else if has("cosmic") {
            DesktopKind::Cosmic
        } else if has("sway") {
            DesktopKind::Sway
        } else if has("hyprland") {
            DesktopKind::Hyprland
        } else {
            DesktopKind::Other
        };
        let session = match session_type.to_ascii_lowercase().as_str() {
            "wayland" => SessionType::Wayland,
            "x11" => SessionType::X11,
            "tty" => SessionType::Tty,
            _ if wayland_display => SessionType::Wayland,
            _ if display => SessionType::X11,
            _ => SessionType::Unknown,
        };
        Desktop { kind, session }
    }

    pub fn detect() -> Desktop {
        let var = |n: &str| std::env::var(n).unwrap_or_default();
        Desktop::from_env(
            &var("XDG_CURRENT_DESKTOP"),
            &var("XDG_SESSION_TYPE"),
            !var("WAYLAND_DISPLAY").is_empty(),
            !var("DISPLAY").is_empty(),
        )
    }

    /// Whether a graphical session is running (so `pkexec` can ask).
    pub fn graphical(&self) -> bool {
        matches!(self.session, SessionType::Wayland | SessionType::X11)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEBIAN: &str = "PRETTY_NAME=\"Debian GNU/Linux 13 (trixie)\"\nNAME=\"Debian GNU/Linux\"\nVERSION_ID=\"13\"\nID=debian\n";
    const UBUNTU: &str = "PRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\nNAME=\"Ubuntu\"\nVERSION_ID=\"24.04\"\nID=ubuntu\nID_LIKE=debian\n";
    const MINT: &str =
        "NAME=\"Linux Mint\"\nVERSION_ID=\"22\"\nID=linuxmint\nID_LIKE=\"ubuntu debian\"\n";
    const FEDORA: &str = "NAME=\"Fedora Linux\"\nVERSION_ID=43\nID=fedora\nVARIANT_ID=workstation\nPRETTY_NAME=\"Fedora Linux 43 (Workstation Edition)\"\n";
    const RHEL: &str =
        "NAME=\"Red Hat Enterprise Linux\"\nVERSION_ID=\"9.4\"\nID=\"rhel\"\nID_LIKE=\"fedora\"\n";
    const ROCKY: &str =
        "NAME=\"Rocky Linux\"\nVERSION_ID=\"9.3\"\nID=\"rocky\"\nID_LIKE=\"rhel centos fedora\"\n";
    const ARCH: &str =
        "NAME=\"Arch Linux\"\nPRETTY_NAME=\"Arch Linux\"\nID=arch\nBUILD_ID=rolling\n";
    const MANJARO: &str = "NAME=\"Manjaro Linux\"\nID=manjaro\nID_LIKE=arch\n";
    const ENDEAVOUR: &str = "NAME=\"EndeavourOS\"\nID=endeavouros\nID_LIKE=arch\n";
    const OPENSUSE: &str =
        "NAME=\"openSUSE Tumbleweed\"\nID=\"opensuse-tumbleweed\"\nID_LIKE=\"opensuse suse\"\n";
    const NIXOS: &str = "NAME=NixOS\nID=nixos\nVERSION_ID=\"24.11\"\n";
    const SILVERBLUE: &str = "NAME=\"Fedora Linux\"\nID=fedora\nVERSION_ID=41\nVARIANT=\"Silverblue\"\nVARIANT_ID=silverblue\n";
    const STEAMOS: &str = "NAME=\"SteamOS\"\nID=steamos\nID_LIKE=arch\nVARIANT_ID=steamdeck\n";
    const ALPINE: &str = "NAME=\"Alpine Linux\"\nID=alpine\nVERSION_ID=3.20.3\n";
    const MICROOS: &str = "NAME=\"openSUSE MicroOS\"\nID=\"opensuse-microos\"\nID_LIKE=\"suse opensuse opensuse-tumbleweed\"\nVARIANT_ID=\"microos\"\n";

    fn d(text: &str) -> Distro {
        Distro::from_release(&OsRelease::parse(text), HostFacts::default())
    }

    #[test]
    fn debian_family_uses_apt() {
        for t in [DEBIAN, UBUNTU, MINT] {
            let x = d(t);
            assert_eq!(x.manager, Some(PackageManager::Apt), "{t}");
            assert_eq!(x.immutable, None);
        }
        assert_eq!(d(DEBIAN).version, "13");
        assert_eq!(d(DEBIAN).name, "Debian GNU/Linux 13 (trixie)");
    }

    #[test]
    fn rpm_family_uses_dnf() {
        for t in [FEDORA, RHEL, ROCKY] {
            assert_eq!(d(t).manager, Some(PackageManager::Dnf), "{t}");
            assert_eq!(d(t).immutable, None, "{t}");
        }
    }

    #[test]
    fn arch_family_uses_pacman() {
        for t in [ARCH, MANJARO, ENDEAVOUR] {
            assert_eq!(d(t).manager, Some(PackageManager::Pacman), "{t}");
        }
    }

    #[test]
    fn suse_and_alpine() {
        assert_eq!(d(OPENSUSE).manager, Some(PackageManager::Zypper));
        assert_eq!(d(ALPINE).manager, Some(PackageManager::Apk));
        assert_eq!(d("ID=plan9\n").manager, None);
    }

    #[test]
    fn immutable_systems_are_detected() {
        assert_eq!(d(NIXOS).immutable, Some(Immutable::NixOs));
        assert_eq!(d(NIXOS).usable_manager(), None);
        assert_eq!(d(SILVERBLUE).immutable, Some(Immutable::RpmOstree));
        assert_eq!(d(SILVERBLUE).usable_manager(), None);
        assert_eq!(d(STEAMOS).immutable, Some(Immutable::SteamOs));
        assert_eq!(d(MICROOS).immutable, Some(Immutable::Transactional));
        let m = d(SILVERBLUE).immutable_message().unwrap();
        assert!(m.contains("toolbox") && m.contains("home folder"), "{m}");
        // Booted from an ostree image without a telling variant.
        let x = Distro::from_release(
            &OsRelease::parse(FEDORA),
            HostFacts {
                ostree_booted: true,
                container: false,
            },
        );
        assert_eq!(x.immutable, Some(Immutable::RpmOstree));
    }

    #[test]
    fn a_toolbox_on_an_immutable_host_installs_packages() {
        let x = Distro::from_release(
            &OsRelease::parse(SILVERBLUE),
            HostFacts {
                ostree_booted: false,
                container: true,
            },
        );
        assert_eq!(x.usable_manager(), Some(PackageManager::Dnf));
        assert!(x.immutable_message().is_none());
    }

    #[test]
    fn os_release_parsing_handles_quotes_comments_and_blanks() {
        let r = OsRelease::parse("# c\n\nA=\"x y\"\nB='z'\nC=plain\nBAD\n");
        assert_eq!(
            (r.get("A"), r.get("B"), r.get("C"), r.get("BAD")),
            ("x y", "z", "plain", "")
        );
    }

    #[test]
    fn desktops_and_sessions() {
        let k = Desktop::from_env("KDE", "wayland", true, true);
        assert_eq!(
            (k.kind, k.session),
            (DesktopKind::Kde, SessionType::Wayland)
        );
        let g = Desktop::from_env("ubuntu:GNOME", "x11", false, true);
        assert_eq!((g.kind, g.session), (DesktopKind::Gnome, SessionType::X11));
        assert_eq!(
            Desktop::from_env("X-Cinnamon", "", false, true).kind,
            DesktopKind::Cinnamon
        );
        assert_eq!(
            Desktop::from_env("", "", false, false),
            Desktop {
                kind: DesktopKind::Unknown,
                session: SessionType::Unknown
            }
        );
        assert_eq!(
            Desktop::from_env("XFCE", "", true, false).session,
            SessionType::Wayland
        );
        assert!(!Desktop::from_env("GNOME", "tty", false, false).graphical());
    }
}
