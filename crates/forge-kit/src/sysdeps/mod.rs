//! System dependencies: which distribution and desktop the IDE runs on,
//! which logical tools are missing, what installs them (the distribution's
//! package manager with administrator rights, or the user's home folder),
//! and the exact command for either.
//!
//! * [`distro`]: `/etc/os-release`, the package manager, immutable
//!   systems, the desktop and the session type.
//! * [`deps`]: the logical dependencies, how each is detected, and the
//!   package name per package manager.
//! * [`detect`]: what is missing, by looking ([`detect::Probe`]).
//! * [`plan`]: the combined install command, the privilege escalation,
//!   the dry run and the reading of failures.
//! * [`run`]: running with live output; noticing another package manager.
//! * [`userspace`]: release archives unpacked under the home folder.
//!
//! The dialog that uses all this is `designer::ide::features::sysdeps`.

pub mod cli;
pub mod deps;
pub mod detect;
pub mod distro;
pub mod plan;
pub mod run;
pub mod session;
pub mod userspace;

pub use deps::{Dep, Pkgs};
pub use distro::{Desktop, DesktopKind, Distro, PackageManager, SessionType};
pub use plan::{InstallCommand, Privilege};

/// The folder name under `~/.local/share` (and the state folder) that holds
/// the IDE's own data.  The packaging scripts read the same name from
/// `scripts/linux/app.env`; a rename is a change of both lines.
pub const APP_DIR: &str = "final-forge";

/// Which dependencies matter for what (the dialogs ask for these).
pub mod sets {
    use super::Dep;
    /// The window toolkit and the basics.
    pub const IDE: &[Dep] = &[Dep::Gtk3, Dep::XdgUtils, Dep::Git];
    /// C and C++ projects.
    pub const CPP: &[Dep] = &[Dep::Compiler, Dep::CMake, Dep::Ninja];
    /// Nim needs a C compiler.
    pub const NIM: &[Dep] = &[Dep::Compiler];
    /// Python projects.
    pub const PYTHON: &[Dep] = &[Dep::Python3, Dep::PythonVenv];
    /// Rust, forms and packages.
    pub const RUST: &[Dep] = &[Dep::Rust, Dep::Compiler];
}

/// The folders an installed IDE keeps its own files in, for an executable in `exe_dir`: beside the
/// executable (the portable tar.gz, Windows), then `../lib/<app>` and `../share/<app>` (the .deb,
/// .rpm and Arch packages put `bin/final-forge` in `/usr/bin`).
pub fn bundle_dirs(exe_dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut v = vec![exe_dir.to_path_buf()];
    if cfg!(unix) {
        v.push(exe_dir.join("..").join("lib").join(APP_DIR));
        v.push(exe_dir.join("..").join("share").join(APP_DIR));
    }
    v
}

/// The effective user id (from `/proc/self/status`; 1000 when unknown).
pub fn effective_uid() -> u32 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("Uid:"))
                .and_then(|l| l.split_whitespace().nth(2).and_then(|v| v.parse().ok()))
        })
        .unwrap_or(1000)
}

/// The machine the IDE runs on, as far as installing goes.
#[derive(Clone, Debug)]
pub struct Context {
    pub distro: Distro,
    pub desktop: Desktop,
    pub privilege: Privilege,
}

impl Context {
    pub fn new(
        distro: Distro,
        desktop: Desktop,
        is_root: bool,
        has_pkexec: bool,
        has_sudo: bool,
    ) -> Context {
        let privilege = plan::choose_privilege(is_root, has_pkexec, has_sudo, desktop.graphical());
        Context {
            distro,
            desktop,
            privilege,
        }
    }

    /// The running system.
    pub fn detect() -> Context {
        let on_path = |n: &str| crate::lang::find_on_path(n).is_some();
        Context::new(
            Distro::detect(),
            Desktop::detect(),
            effective_uid() == 0,
            on_path("pkexec"),
            on_path("sudo"),
        )
    }

    /// What it takes to install `wanted` (the missing ones). `exists` says
    /// whether the repositories have a package name; `refresh_apt` whether
    /// apt's lists are old.
    pub fn plan(
        &self,
        wanted: &[Dep],
        exists: &dyn Fn(PackageManager, &str) -> bool,
        refresh_apt: bool,
    ) -> InstallPlan {
        let userspace: Vec<(Dep, &'static str)> = wanted
            .iter()
            .filter_map(|d| deps::info_of(*d).userspace.map(|k| (*d, k)))
            .collect();
        let mut p = InstallPlan {
            wanted: wanted.to_vec(),
            manager: self.distro.usable_manager(),
            resolved: plan::Resolved::default(),
            system: None,
            userspace,
            blocked: None,
            notes: Vec::new(),
        };
        match p.manager {
            None => {
                p.blocked = Some(match self.distro.immutable_message() {
                    Some(m) => m,
                    None if cfg!(windows) => {
                        "Use Tools > Set Up Languages: Windows tools are installed with winget."
                            .into()
                    }
                    None => format!(
                        "{} has no package manager the IDE knows (apt, dnf, pacman, zypper, apk). Install the tools with your system's tools, or use \"Install in my home folder\".",
                        self.distro.name
                    ),
                });
            }
            Some(pm) => {
                // Stale apt lists cannot say which names exist: take the first (the newest naming); `apt-get update`
                // runs in the same command, and a name that is not there is reported as not found.
                p.resolved = plan::resolve(wanted, pm, &|n| {
                    (refresh_apt && pm == PackageManager::Apt) || exists(pm, n)
                });
                if !p.resolved.packages.is_empty() {
                    p.system = Some(plan::install_command(
                        pm,
                        &p.resolved.packages,
                        self.privilege,
                        pm == PackageManager::Apt && refresh_apt,
                    ));
                }
                if pm == PackageManager::Pacman && !p.resolved.packages.is_empty() {
                    p.notes.push(plan::pacman_warning().to_string());
                }
                if self.privilege == Privilege::Unavailable && pm != PackageManager::Brew {
                    p.notes.push("Neither pkexec nor sudo is installed: copy the command and run it as root, or use \"Install in my home folder\".".into());
                }
            }
        }
        p
    }

    /// One line for the status bar / the report header: `Debian GNU/Linux 13 (trixie), apt, GNOME on Wayland`.
    pub fn summary(&self) -> String {
        let pm = self
            .distro
            .manager
            .map_or("no known package manager", |m| m.name());
        let de = match self.desktop.kind {
            DesktopKind::Unknown => "no desktop".to_string(),
            k => format!("{k:?}"),
        };
        let st = match self.desktop.session {
            SessionType::Wayland => " on Wayland",
            SessionType::X11 => " on X11",
            _ => "",
        };
        format!("{}, {pm}, {de}{st}", self.distro.name)
    }
}

/// What installing the missing dependencies takes.
#[derive(Clone, Debug)]
pub struct InstallPlan {
    pub wanted: Vec<Dep>,
    pub manager: Option<PackageManager>,
    pub resolved: plan::Resolved,
    /// The administrator command (`None`: nothing for the package manager to do, or blocked).
    pub system: Option<InstallCommand>,
    /// Those that can also go into the home folder, with their recipe keys.
    pub userspace: Vec<(Dep, &'static str)>,
    /// Why the package manager cannot be used.
    pub blocked: Option<String>,
    pub notes: Vec<String>,
}

impl InstallPlan {
    /// The text of the dialog: what is missing, what each way does.
    pub fn describe(&self) -> String {
        let mut s = String::from("Missing:\n");
        for d in &self.wanted {
            let i = deps::info_of(*d);
            s.push_str(&format!("  \u{2022} {}: {}\n", i.name, i.purpose));
        }
        if let Some(b) = &self.blocked {
            s.push_str(&format!("\n{b}\n"));
        }
        if let Some(c) = &self.system {
            s.push_str(&format!(
                "\nWith administrator rights ({}):\n  {}\n",
                match c.privilege {
                    Privilege::Pkexec => "a password prompt of your desktop asks",
                    Privilege::Sudo => "sudo asks for your password in the Terminal pane",
                    Privilege::Root => "you are root",
                    Privilege::Unavailable => "no pkexec or sudo found: copy the command",
                },
                c.display
            ));
        }
        for (d, t) in &self.resolved.manual {
            s.push_str(&format!("\n{}: {t}\n", deps::info_of(*d).name));
        }
        for d in &self.resolved.unavailable {
            s.push_str(&format!("\n{}: no package of this system's repositories has it (try \"Install in my home folder\").\n", deps::info_of(*d).name));
        }
        if !self.userspace.is_empty() {
            s.push_str("\nIn your home folder (no administrator rights):\n");
            for (d, key) in &self.userspace {
                let how = if userspace::spec(key, std::env::consts::ARCH).is_some() || *key == "qt"
                {
                    userspace::describe(key)
                } else {
                    match crate::lang::install::recipe(key) {
                        Some(r) => format!(
                            "install {} into {}",
                            r.name,
                            r.place(crate::lang::install::Platform::current())
                        ),
                        None => format!("install {key}"),
                    }
                };
                s.push_str(&format!("  \u{2022} {}: {how}\n", deps::info_of(*d).name));
            }
        }
        for n in &self.notes {
            s.push_str(&format!("\n{n}\n"));
        }
        s.trim_end().to_string()
    }
}

/// The command a person types to install `wanted` with `pm`, in the way
/// people write it (`sudo apt install build-essential`).  The IDE itself
/// runs the longer non-interactive form ([`plan::install_command`]).
pub fn human_command(pm: PackageManager, packages: &[String]) -> String {
    let list = packages.join(" ");
    match pm {
        PackageManager::Apt => format!("sudo apt install {list}"),
        PackageManager::Dnf => format!("sudo dnf install {list}"),
        PackageManager::Pacman => format!("sudo pacman -S --needed {list}"),
        PackageManager::Zypper => format!("sudo zypper install {list}"),
        PackageManager::Apk => format!("doas apk add {list}"),
        PackageManager::Brew => format!("brew install {list}"),
    }
}

/// What to tell a person who has to install `wanted` themselves on
/// `distro`: the command for its package manager, the advice for an
/// immutable system, or one line per family when the family is unknown.
pub fn install_hint(wanted: &[Dep], distro: &Distro) -> Vec<String> {
    if let Some(m) = distro.immutable_message() {
        return m.lines().map(str::to_string).collect();
    }
    let one = |pm: PackageManager| {
        let r = plan::resolve(wanted, pm, &|_| true);
        let mut lines = Vec::new();
        if !r.packages.is_empty() {
            lines.push(human_command(pm, &r.packages));
        }
        lines.extend(r.manual.iter().map(|(_, t)| t.clone()));
        lines
    };
    match distro.usable_manager() {
        Some(pm) => one(pm),
        None => [
            (PackageManager::Apt, "Debian, Ubuntu"),
            (PackageManager::Dnf, "Fedora"),
            (PackageManager::Pacman, "Arch"),
        ]
        .iter()
        .flat_map(|(pm, name)| {
            one(*pm)
                .into_iter()
                .map(move |l| format!("{l}    ({name})"))
        })
        .collect(),
    }
}

/// [`install_hint`] for the system the IDE runs on, as one text.
pub fn install_hint_here(wanted: &[Dep]) -> String {
    install_hint(wanted, &Distro::detect()).join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use distro::{HostFacts, OsRelease};

    /// REL-30: `scripts/linux/app.env` names the install folder; it must be `APP_DIR`.
    #[test]
    fn app_dir_equals_app_id_of_app_env() {
        let env = include_str!("../../../../scripts/linux/app.env");
        let id = env
            .lines()
            .find_map(|l| l.strip_prefix("APP_ID="))
            .and_then(|v| v.split('"').nth(1));
        assert_eq!(id, Some(APP_DIR));
    }

    fn ctx(os: &str, desktop: &str, root: bool, pkexec: bool, sudo: bool) -> Context {
        Context::new(
            Distro::from_release(&OsRelease::parse(os), HostFacts::default()),
            Desktop::from_env(desktop, "wayland", true, false),
            root,
            pkexec,
            sudo,
        )
    }

    #[test]
    fn debian_gnome_plans_one_pkexec_command() {
        let c = ctx("ID=debian\nVERSION_ID=13\n", "GNOME", false, true, true);
        let p = c.plan(
            &[Dep::Compiler, Dep::CMake, Dep::Ninja, Dep::Zig],
            &|_, _| true,
            true,
        );
        let cmd = p.system.unwrap();
        assert_eq!(cmd.privilege, Privilege::Pkexec);
        assert_eq!(
            cmd.argv[..3],
            ["pkexec", "env", "DEBIAN_FRONTEND=noninteractive"]
        );
        assert!(
            cmd.display
                .contains("apt-get update && apt-get install -y build-essential cmake ninja-build"),
            "{}",
            cmd.display
        );
        assert_eq!(p.resolved.manual.len(), 1, "zig is not packaged on Debian");
        assert!(
            p.userspace
                .iter()
                .any(|(d, k)| *d == Dep::Zig && *k == "zig")
        );
    }

    #[test]
    fn stale_apt_lists_take_the_newest_names_and_update_first() {
        let c = ctx("ID=debian\nVERSION_ID=13\n", "GNOME", false, true, true);
        // No candidate is known (empty lists): the first name is used, and the command updates the lists.
        let p = c.plan(&[Dep::Gtk3], &|_, _| false, true);
        assert!(p.resolved.unavailable.is_empty());
        assert!(
            p.system
                .unwrap()
                .display
                .contains("apt-get update && apt-get install -y libgtk-3-0t64")
        );
        // Fresh lists that lack the name say so.
        let p = c.plan(&[Dep::Gtk3], &|_, _| false, false);
        assert_eq!(p.resolved.unavailable, vec![Dep::Gtk3]);
    }

    #[test]
    fn silverblue_is_blocked_with_the_toolbox_advice() {
        let c = ctx(
            "ID=fedora\nVARIANT_ID=silverblue\n",
            "GNOME",
            false,
            true,
            true,
        );
        let p = c.plan(&[Dep::CMake], &|_, _| true, false);
        assert!(p.system.is_none());
        assert!(p.blocked.as_deref().unwrap().contains("toolbox"));
        assert!(p.describe().contains("home folder"));
    }

    #[test]
    fn kde_on_arch_uses_pkexec_and_warns_about_partial_upgrades() {
        let c = ctx("ID=arch\n", "KDE", false, true, true);
        let p = c.plan(&[Dep::Gdb], &|_, _| true, false);
        assert_eq!(
            p.system.unwrap().display,
            "pkexec pacman -S --needed --noconfirm gdb"
        );
        assert!(p.notes[0].contains("-Syu"));
    }

    #[test]
    fn without_a_graphical_session_sudo_is_used() {
        let os = Distro::from_release(&OsRelease::parse("ID=fedora\n"), HostFacts::default());
        let c = Context::new(
            os,
            Desktop::from_env("", "tty", false, false),
            false,
            true,
            true,
        );
        assert_eq!(c.privilege, Privilege::Sudo);
        let p = c.plan(&[Dep::Git], &|_, _| true, false);
        assert_eq!(p.system.unwrap().display, "sudo dnf install -y git");
    }

    #[test]
    fn root_needs_no_prefix_and_nothing_available_says_so() {
        let c = ctx("ID=fedora\n", "KDE", true, false, false);
        assert_eq!(
            c.plan(&[Dep::Git], &|_, _| true, false)
                .system
                .unwrap()
                .argv[0],
            "dnf"
        );
        let c = ctx("ID=fedora\n", "KDE", false, false, false);
        let p = c.plan(&[Dep::Git], &|_, _| true, false);
        assert!(
            p.notes
                .iter()
                .any(|n| n.contains("Neither pkexec nor sudo"))
        );
    }

    #[test]
    fn summary_is_readable() {
        let c = ctx(
            "PRETTY_NAME=\"Fedora Linux 43\"\nID=fedora\n",
            "KDE",
            false,
            true,
            true,
        );
        assert_eq!(c.summary(), "Fedora Linux 43, dnf, Kde on Wayland");
    }

    fn d(os: &str) -> Distro {
        Distro::from_release(&OsRelease::parse(os), HostFacts::default())
    }

    #[test]
    fn hints_use_the_distributions_commands() {
        assert_eq!(
            install_hint(
                &[Dep::Compiler, Dep::CMake],
                &d("ID=ubuntu\nID_LIKE=debian\n")
            ),
            vec!["sudo apt install build-essential cmake"]
        );
        assert_eq!(
            install_hint(&[Dep::Compiler], &d("ID=fedora\n")),
            vec!["sudo dnf install gcc gcc-c++ make"]
        );
        assert_eq!(
            install_hint(&[Dep::Compiler, Dep::Clangd], &d("ID=arch\n")),
            vec!["sudo pacman -S --needed base-devel clang"]
        );
    }

    #[test]
    fn an_unknown_family_gets_all_three() {
        let h = install_hint(&[Dep::Gdb], &d("ID=plan9\n"));
        assert_eq!(
            h,
            vec![
                "sudo apt install gdb    (Debian, Ubuntu)",
                "sudo dnf install gdb    (Fedora)",
                "sudo pacman -S --needed gdb    (Arch)"
            ]
        );
    }

    #[test]
    fn an_immutable_system_gets_the_toolbox_advice() {
        let h = install_hint(&[Dep::CMake], &d("ID=fedora\nVARIANT_ID=kinoite\n")).join(" ");
        assert!(h.contains("toolbox") && h.contains("home folder"), "{h}");
    }
}
