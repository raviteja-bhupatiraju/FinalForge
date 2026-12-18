//! Building the commands: which packages, the one combined install
//! command with the right privilege escalation, the dry run that tells the
//! sizes, and reading what the package manager says (sizes, locks,
//! held packages, missing names).  Nothing here runs anything.

use super::deps::{self, Dep, Pkgs};
use super::distro::PackageManager;

/// How the install command gets administrator rights.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Privilege {
    /// Already root: no prefix.
    Root,
    /// polkit's graphical prompt (GNOME, KDE...).
    Pkexec,
    /// `sudo`, which asks in a terminal: the IDE never sees the password.
    Sudo,
    /// Neither exists: only "copy the command" and the home folder are left.
    Unavailable,
}

impl Privilege {
    /// The command prefix.
    pub fn prefix(self) -> &'static [&'static str] {
        match self {
            Privilege::Pkexec => &["pkexec"],
            Privilege::Sudo => &["sudo"],
            _ => &[],
        }
    }
    /// Whether the command can run without a terminal (pkexec shows its own prompt).
    pub fn needs_terminal(self) -> bool {
        self == Privilege::Sudo
    }
}

/// `pkexec` when there is a graphical session, `sudo` otherwise (in the
/// terminal), nothing when root.
pub fn choose_privilege(
    is_root: bool,
    has_pkexec: bool,
    has_sudo: bool,
    graphical: bool,
) -> Privilege {
    if is_root {
        Privilege::Root
    } else if has_pkexec && graphical {
        Privilege::Pkexec
    } else if has_sudo {
        Privilege::Sudo
    } else if has_pkexec {
        Privilege::Pkexec
    } else {
        Privilege::Unavailable
    }
}

/// The packages to install, by name, and what cannot be a package.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Resolved {
    pub packages: Vec<String>,
    /// Dependencies with no package here and what to do instead.
    pub manual: Vec<(Dep, String)>,
    /// Dependencies none of whose candidate names the repositories have.
    pub unavailable: Vec<Dep>,
}

/// The package names for `wanted` on `pm`; `exists` says whether the
/// repositories have a name (for the alternatives of [`Pkgs::First`]).
pub fn resolve(wanted: &[Dep], pm: PackageManager, exists: &dyn Fn(&str) -> bool) -> Resolved {
    let mut r = Resolved::default();
    for d in wanted {
        match deps::packages(*d, pm) {
            Pkgs::All(names) => {
                for n in names {
                    if !r.packages.iter().any(|p| p == n) {
                        r.packages.push(n.to_string());
                    }
                }
            }
            Pkgs::First(names) => match names.iter().find(|n| exists(n)) {
                Some(n) => {
                    if !r.packages.iter().any(|p| p == n) {
                        r.packages.push(n.to_string());
                    }
                }
                None => r.unavailable.push(*d),
            },
            Pkgs::Manual(text) => r.manual.push((*d, text.to_string())),
        }
    }
    r
}

/// Whether the repositories have package `name` (asks the package manager).
pub fn package_exists(pm: PackageManager, name: &str) -> bool {
    let argv: Vec<&str> = match pm {
        PackageManager::Apt => vec!["apt-cache", "show", "--no-all-versions", name],
        PackageManager::Dnf => vec!["dnf", "-q", "info", name],
        PackageManager::Pacman => vec!["pacman", "-Si", name],
        PackageManager::Zypper => vec!["zypper", "-n", "search", "-x", "--provides", name],
        PackageManager::Apk => vec!["apk", "info", "-e", name],
        PackageManager::Brew => vec!["brew", "info", name],
    };
    let mut c = std::process::Command::new(argv[0]);
    c.args(&argv[1..])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if pm == PackageManager::Apt {
        // apt-cache show succeeds for virtual packages too; policy says if there is a candidate.
        c = std::process::Command::new("apt-cache");
        c.args(["policy", name])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null());
        return c.output().is_ok_and(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .any(|l| l.trim_start().starts_with("Candidate:") && !l.contains("(none)"))
        });
    }
    if pm == PackageManager::Dnf {
        // `dnf install` resolves provides (nodejs, npm); a dry run says "No match" for a name nobody provides.
        return std::process::Command::new("dnf")
            .args(["install", "--assumeno", name])
            .stdin(std::process::Stdio::null())
            .output()
            .is_ok_and(|o| {
                !String::from_utf8_lossy(&o.stdout).contains("No match for argument")
                    && !String::from_utf8_lossy(&o.stderr).contains("No match for argument")
            });
    }
    c.status().is_ok_and(|s| s.success())
}

/// Whether apt's package lists are missing or older than a day (then the
/// install command updates them first).
pub fn apt_lists_stale(lists_dir: &std::path::Path, now: std::time::SystemTime) -> bool {
    let newest = std::fs::read_dir(lists_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            e.file_name().to_string_lossy().ends_with("_Packages")
                || e.file_name().to_string_lossy().ends_with("_Packages.lz4")
                || e.file_name().to_string_lossy().ends_with("_InRelease")
        })
        .filter_map(|e| e.metadata().ok()?.modified().ok())
        .max();
    match newest {
        None => true,
        Some(t) => now.duration_since(t).is_ok_and(|d| d.as_secs() > 24 * 3600),
    }
}

/// The install command: `argv` for the process, `display` for the dialog
/// and for "Copy the command".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallCommand {
    pub argv: Vec<String>,
    pub display: String,
    pub privilege: Privilege,
}

fn quote(a: &str) -> String {
    if !a.is_empty()
        && a.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./=:+@%,".contains(c))
    {
        a.to_string()
    } else {
        format!("'{}'", a.replace('\'', "'\\''"))
    }
}

/// `argv` as a shell line.
pub fn shell_line(argv: &[String]) -> String {
    argv.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" ")
}

/// The one command that installs `packages` with `pm` and `privilege`.
/// `refresh`: apt updates its lists first (in the same command).  Pacman is
/// never given `-Sy` (a partial upgrade breaks Arch): `--needed` installs
/// against the databases as they are, and the dialog warns when they are old.
pub fn install_command(
    pm: PackageManager,
    packages: &[String],
    privilege: Privilege,
    refresh: bool,
) -> InstallCommand {
    let privilege = if pm == PackageManager::Brew {
        Privilege::Root
    } else {
        privilege
    };
    let mut argv: Vec<String> = privilege.prefix().iter().map(|s| s.to_string()).collect();
    let pk = packages.to_vec();
    match pm {
        PackageManager::Apt => {
            argv.extend(["env".into(), "DEBIAN_FRONTEND=noninteractive".into()]);
            if refresh {
                argv.extend([
                    "sh".into(),
                    "-c".into(),
                    format!(
                        "apt-get update && apt-get install -y {}",
                        pk.iter().map(|p| quote(p)).collect::<Vec<_>>().join(" ")
                    ),
                ]);
            } else {
                argv.extend(["apt-get".into(), "install".into(), "-y".into()]);
                argv.extend(pk);
            }
        }
        PackageManager::Dnf => {
            argv.extend(["dnf".into(), "install".into(), "-y".into()]);
            argv.extend(pk);
        }
        PackageManager::Pacman => {
            argv.extend([
                "pacman".into(),
                "-S".into(),
                "--needed".into(),
                "--noconfirm".into(),
            ]);
            argv.extend(pk);
        }
        PackageManager::Zypper => {
            argv.extend(["zypper".into(), "-n".into(), "install".into()]);
            argv.extend(pk);
        }
        PackageManager::Apk => {
            argv.extend(["apk".into(), "add".into()]);
            argv.extend(pk);
        }
        PackageManager::Brew => {
            argv.extend(["brew".into(), "install".into()]);
            argv.extend(pk);
        }
    }
    InstallCommand {
        display: shell_line(&argv),
        argv,
        privilege,
    }
}

/// The dry run that tells what would be installed and how big it is (no
/// administrator rights needed).
pub fn dry_run_command(pm: PackageManager, packages: &[String]) -> Vec<String> {
    let mut a: Vec<String> = match pm {
        PackageManager::Apt => vec![
            "apt-get".into(),
            "install".into(),
            "--print-uris".into(),
            "-qq".into(),
            "-y".into(),
        ],
        PackageManager::Dnf => vec!["dnf".into(), "install".into(), "--assumeno".into()],
        PackageManager::Pacman => vec![
            "pacman".into(),
            "-Sp".into(),
            "--needed".into(),
            "--print-format".into(),
            "%n %v %s".into(),
        ],
        PackageManager::Zypper => vec![
            "zypper".into(),
            "-n".into(),
            "install".into(),
            "--dry-run".into(),
        ],
        PackageManager::Apk => vec!["apk".into(), "add".into(), "--simulate".into()],
        PackageManager::Brew => vec!["brew".into(), "install".into(), "--dry-run".into()],
    };
    a.extend(packages.iter().cloned());
    a
}

/// What a dry run said.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DryRun {
    /// The packages that would be installed (dependencies included), when listed.
    pub packages: Vec<String>,
    pub download: Option<u64>,
    pub installed: Option<u64>,
}

impl DryRun {
    /// `3 packages, 18 MB to download, 53 MB on disk`.
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if !self.packages.is_empty() {
            parts.push(format!(
                "{} package{}",
                self.packages.len(),
                if self.packages.len() == 1 { "" } else { "s" }
            ));
        }
        if let Some(d) = self.download {
            parts.push(format!("{} to download", human_size(d)));
        }
        if let Some(i) = self.installed {
            parts.push(format!("{} on disk", human_size(i)));
        }
        if parts.is_empty() {
            "size unknown".into()
        } else {
            parts.join(", ")
        }
    }
}

/// `12.3 MB` (powers of 1024, as the package managers count).
pub fn human_size(bytes: u64) -> String {
    const U: [&str; 5] = ["B", "kB", "MB", "GB", "TB"];
    let (mut v, mut i) = (bytes as f64, 0);
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{bytes} B")
    } else if v >= 100.0 {
        format!("{v:.0} {}", U[i])
    } else {
        format!("{v:.1} {}", U[i])
    }
}

/// `53 MiB`, `18 M`, `40.5 kB`, `1,6 GB`, `0.0 B` to bytes.
pub fn parse_size(text: &str) -> Option<u64> {
    let t = text.trim().trim_end_matches('.');
    let split = t.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(t.len());
    let num: f64 = t[..split].trim().replace(',', ".").parse().ok()?;
    let unit = t[split..].trim().to_ascii_lowercase();
    let mul: f64 = match unit.trim_end_matches('b').trim_end_matches('i') {
        "" => 1.0,
        "k" => 1024.0,
        "m" => 1024.0 * 1024.0,
        "g" => 1024.0 * 1024.0 * 1024.0,
        "t" => 1024.0f64.powi(4),
        _ => return None,
    };
    Some((num * mul) as u64)
}

/// Reads the output of [`dry_run_command`].
pub fn parse_dry_run(pm: PackageManager, out: &str) -> DryRun {
    let mut r = DryRun::default();
    match pm {
        PackageManager::Apt => {
            // 'url' file size md5
            let mut total = 0u64;
            for l in out.lines().filter(|l| l.starts_with('\'')) {
                let mut it = l.rsplit(' ');
                let _hash = it.next();
                let size = it.next().and_then(|s| s.parse::<u64>().ok());
                let file = l
                    .split("' ")
                    .nth(1)
                    .and_then(|r| r.split(' ').next())
                    .unwrap_or("");
                if let Some(s) = size {
                    total += s;
                    r.packages
                        .push(file.split('_').next().unwrap_or(file).to_string());
                }
            }
            if !r.packages.is_empty() {
                r.download = Some(total);
            }
        }
        PackageManager::Pacman => {
            let mut total = 0u64;
            for l in out.lines() {
                let f: Vec<&str> = l.split_whitespace().collect();
                if f.len() >= 3 && f[2].chars().all(|c| c.is_ascii_digit()) {
                    total += f[2].parse::<u64>().unwrap_or(0);
                    r.packages.push(f[0].to_string());
                }
            }
            if !r.packages.is_empty() {
                r.download = Some(total);
            }
        }
        PackageManager::Dnf => {
            for l in out.lines() {
                let l = l.trim();
                // dnf5: "Total size of inbound packages is 18 MiB. Need to download 18 MiB."
                if let Some(i) = l.find("Need to download ") {
                    r.download = parse_size(&l[i + "Need to download ".len()..]);
                // dnf5: "After this operation, 53 MiB extra will be used (install 53 MiB, remove 0 B)."
                } else if let Some(rest) = l.strip_prefix("After this operation, ") {
                    r.installed = rest.split(" extra").next().and_then(parse_size);
                // dnf4: "Total download size: 18 M" / "Installed size: 53 M"
                } else if let Some(rest) = l.strip_prefix("Total download size:") {
                    r.download = parse_size(rest);
                } else if let Some(rest) = l.strip_prefix("Installed size:") {
                    r.installed = parse_size(rest);
                }
            }
            // dnf5 table rows: " name arch version repo size", dnf4: the same under "Installing:".
            let mut in_list = false;
            for l in out.lines() {
                if l.starts_with("Installing") || l.starts_with("Upgrading") {
                    in_list = !l.contains("package");
                    continue;
                }
                if l.trim().is_empty() || l.starts_with("Transaction Summary") {
                    in_list = false;
                }
                if in_list
                    && l.starts_with(' ')
                    && let Some(n) = l.split_whitespace().next()
                {
                    r.packages.push(n.to_string());
                }
            }
        }
        PackageManager::Zypper => {
            for l in out.lines() {
                if let Some(rest) = l.strip_prefix("Overall download size: ") {
                    r.download = rest
                        .split('.')
                        .next()
                        .and_then(|_| rest.split(". ").next())
                        .and_then(parse_size);
                }
                if let Some(i) = l.find("additional ") {
                    r.installed = l[i + "additional ".len()..]
                        .split(" will")
                        .next()
                        .and_then(parse_size);
                }
                if l.contains("new packages to install") || l.contains("new package to install") {
                    // "The following 5 NEW packages are going to be installed:" follows with the names.
                }
            }
        }
        PackageManager::Apk => {
            r.packages = out
                .lines()
                .filter_map(|l| l.split("Installing ").nth(1))
                .map(|s| s.split_whitespace().next().unwrap_or("").to_string())
                .collect();
        }
        PackageManager::Brew => {}
    }
    r
}

/// What went wrong with an installation, from its output and exit status.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Another package manager runs (PackageKit, unattended-upgrades, a second apt).
    Locked,
    /// Packages on hold or conflicting.
    Held,
    /// The repositories do not have the package.
    NotFound(String),
    /// The user dismissed or failed the authentication prompt.
    NotAuthorized,
    /// The package databases are older than the mirrors (Arch: 404 for files that were replaced).
    StaleDatabases,
    /// Package signatures are not trusted (Arch: an old archlinux-keyring).
    Keyring,
    /// No network or mirror trouble.
    Network,
    /// Anything else: the last lines.
    Other(String),
}

impl Failure {
    /// What to tell the user.
    pub fn message(&self) -> String {
        match self {
            Failure::Locked => "Another program is using the package manager (software updates, PackageKit or unattended-upgrades). Wait for it to finish, then press Install again.".into(),
            Failure::Held => "Some packages are held back or conflict with installed ones, so the package manager refused. Run the command in a terminal to see which, or use \"Install in my home folder\".".into(),
            Failure::NotFound(n) => format!("The repositories of this system do not have a package named {n}. Update the package lists (apt update / dnf makecache / pacman -Sy is NOT recommended: do a full system update) or use \"Install in my home folder\"."),
            Failure::NotAuthorized => "The administrator password was not given, so nothing was installed.".into(),
            Failure::StaleDatabases => "The package databases are out of date: the mirrors no longer have the versions they list. Update the system first (sudo pacman -Syu, or your update tool), then press Install again. Final Forge never runs `pacman -Sy` alone, because a partial upgrade can break Arch.".into(),
            Failure::Keyring => "The package signatures are not trusted: the keyring is out of date. Run sudo pacman -Sy archlinux-keyring and then sudo pacman -Su (or sudo pacman -Syu) in a terminal, then press Install again.".into(),
            Failure::Network => "The package servers could not be reached. Check the network connection and try again.".into(),
            Failure::Other(t) => format!("The installation failed:\n{t}"),
        }
    }
}

/// How an installation ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Installed,
    Failed(Failure),
}

/// Classifies the output (all lines) and exit code of an install command.
/// polkit's exit codes: 126 the prompt was dismissed, 127 not authorized.
pub fn classify(code: Option<i32>, output: &str) -> Outcome {
    let l = output.to_ascii_lowercase();
    let has = |s: &str| l.contains(s);
    if code == Some(0) {
        return Outcome::Installed;
    }
    if matches!(code, Some(126) | Some(127))
        && (has("authentication")
            || has("dismissed")
            || has("not authorized")
            || has("authorization"))
    {
        return Outcome::Failed(Failure::NotAuthorized);
    }
    if has("could not get lock")
        || has("unable to acquire the dpkg frontend lock")
        || has("could not acquire the lock")
        || has("/var/lib/dpkg/lock")
        || has("yum lock")
        || has("another app is currently holding")
        || has("waiting for process with pid")
        || has("unable to lock database")
        || has("db.lck")
        || has("system management is locked")
        || has("zypp is locked")
        || has("unable to get lock")
        || has("resource temporarily unavailable") && has("lock")
    {
        return Outcome::Failed(Failure::Locked);
    }
    if has("held broken packages")
        || has("held packages")
        || has("conflicting requests")
        || has("unmet dependencies")
        || has("conflicting files")
        || has("breaks existing package")
    {
        return Outcome::Failed(Failure::Held);
    }
    if let Some(i) = output.find("Unable to locate package ") {
        return Outcome::Failed(Failure::NotFound(
            output[i + 25..]
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_string(),
        ));
    }
    for marker in [
        "No match for argument: ",
        "target not found: ",
        "error: target not found: ",
    ] {
        if let Some(i) = output.find(marker) {
            return Outcome::Failed(Failure::NotFound(
                output[i + marker.len()..]
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_string(),
            ));
        }
    }
    if has("unknown trust")
        || has("invalid or corrupted package (pgp")
        || has("key is disabled")
        || has("signature from") && has("is unknown")
    {
        return Outcome::Failed(Failure::Keyring);
    }
    if has("failed retrieving file") && has("404") {
        return Outcome::Failed(Failure::StaleDatabases);
    }
    if has("could not resolve host")
        || has("temporary failure resolving")
        || has("failed to retrieve") && has("download")
        || has("failed to fetch")
        || has("cannot download")
        || has("connection timed out")
        || has("failed to synchronize")
        || has("curl error")
    {
        return Outcome::Failed(Failure::Network);
    }
    let tail: Vec<&str> = output.lines().filter(|l| !l.trim().is_empty()).collect();
    let tail = tail[tail.len().saturating_sub(6)..].join("\n");
    Outcome::Failed(Failure::Other(tail))
}

/// Whether `output` of a successful run only says everything was there.
pub fn already_installed(output: &str) -> bool {
    let l = output.to_ascii_lowercase();
    l.contains("is already the newest version")
        || l.contains("nothing to do")
        || l.contains("is up to date")
        || l.contains("there is nothing to do")
        || l.contains("already installed")
}

/// A warning for Arch: the databases are old, so a full upgrade first is wiser.
pub fn pacman_warning() -> &'static str {
    "Arch note: the IDE never runs `pacman -Sy` alone (a partial upgrade can break the system). If a package is not found, update the system first with `sudo pacman -Syu`."
}

#[cfg(test)]
mod tests {
    use super::*;
    use PackageManager::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn the_privilege_tool_is_chosen_by_what_is_available() {
        assert_eq!(choose_privilege(true, true, true, true), Privilege::Root);
        assert_eq!(choose_privilege(false, true, true, true), Privilege::Pkexec);
        assert_eq!(choose_privilege(false, true, true, false), Privilege::Sudo);
        assert_eq!(choose_privilege(false, false, true, true), Privilege::Sudo);
        assert_eq!(
            choose_privilege(false, true, false, false),
            Privilege::Pkexec
        );
        assert_eq!(
            choose_privilege(false, false, false, true),
            Privilege::Unavailable
        );
        assert!(Privilege::Sudo.needs_terminal() && !Privilege::Pkexec.needs_terminal());
    }

    #[test]
    fn exact_install_argv_per_manager() {
        let p = s(&["cmake", "ninja-build"]);
        assert_eq!(
            install_command(Apt, &p, Privilege::Pkexec, false).argv,
            s(&[
                "pkexec",
                "env",
                "DEBIAN_FRONTEND=noninteractive",
                "apt-get",
                "install",
                "-y",
                "cmake",
                "ninja-build"
            ])
        );
        assert_eq!(
            install_command(Apt, &p, Privilege::Root, true).argv,
            s(&[
                "env",
                "DEBIAN_FRONTEND=noninteractive",
                "sh",
                "-c",
                "apt-get update && apt-get install -y cmake ninja-build"
            ])
        );
        assert_eq!(
            install_command(Dnf, &p, Privilege::Sudo, false).argv,
            s(&["sudo", "dnf", "install", "-y", "cmake", "ninja-build"])
        );
        assert_eq!(
            install_command(Pacman, &s(&["cmake"]), Privilege::Pkexec, false).argv,
            s(&["pkexec", "pacman", "-S", "--needed", "--noconfirm", "cmake"])
        );
        assert_eq!(
            install_command(Zypper, &p, Privilege::Root, false).argv,
            s(&["zypper", "-n", "install", "cmake", "ninja-build"])
        );
        assert_eq!(
            install_command(Apk, &p, Privilege::Root, false).argv,
            s(&["apk", "add", "cmake", "ninja-build"])
        );
        // Homebrew never runs as root.
        assert_eq!(
            install_command(Brew, &p, Privilege::Sudo, false).argv,
            s(&["brew", "install", "cmake", "ninja-build"])
        );
    }

    #[test]
    fn pacman_never_gets_a_lone_sy() {
        for pr in [Privilege::Root, Privilege::Pkexec, Privilege::Sudo] {
            for refresh in [false, true] {
                let c = install_command(Pacman, &s(&["gcc"]), pr, refresh);
                assert!(
                    !c.argv
                        .iter()
                        .any(|a| a.starts_with("-Sy") || a == "-y" || a == "-u"),
                    "{:?}",
                    c.argv
                );
            }
        }
    }

    #[test]
    fn display_is_a_shell_line() {
        let c = install_command(Apt, &s(&["cmake"]), Privilege::Sudo, true);
        assert_eq!(
            c.display,
            "sudo env DEBIAN_FRONTEND=noninteractive sh -c 'apt-get update && apt-get install -y cmake'"
        );
    }

    #[test]
    fn dry_run_argv() {
        assert_eq!(
            dry_run_command(Dnf, &s(&["cmake"])),
            s(&["dnf", "install", "--assumeno", "cmake"])
        );
        assert_eq!(
            dry_run_command(Pacman, &s(&["cmake"]))[..3],
            s(&["pacman", "-Sp", "--needed"])[..]
        );
        assert!(dry_run_command(Apt, &s(&["cmake"])).contains(&"--print-uris".to_string()));
    }

    #[test]
    fn resolve_picks_first_existing_and_reports_manual() {
        let exists = |n: &str| n == "libgtk-3-0t64" || n == "cmake";
        let r = resolve(
            &[
                Dep::Gtk3,
                Dep::CMake,
                Dep::Zig,
                Dep::Compiler,
                Dep::Compiler,
            ],
            Apt,
            &exists,
        );
        assert_eq!(
            r.packages,
            s(&["libgtk-3-0t64", "cmake", "build-essential"])
        );
        assert_eq!(r.manual.len(), 1);
        assert_eq!(r.manual[0].0, Dep::Zig);
        let none = resolve(&[Dep::Gtk3], Apt, &|_| false);
        assert_eq!(none.unavailable, vec![Dep::Gtk3]);
        let older = resolve(&[Dep::Gtk3], Apt, &|n| n == "libgtk-3-0");
        assert_eq!(older.packages, s(&["libgtk-3-0"]));
    }

    #[test]
    fn sizes_parse() {
        assert_eq!(parse_size("18 MiB"), Some(18 * 1024 * 1024));
        assert_eq!(parse_size("12 M"), Some(12 * 1024 * 1024));
        assert_eq!(parse_size("40.5 KiB."), Some(41472));
        assert_eq!(parse_size("1,5 GB"), Some(1610612736));
        assert_eq!(parse_size("0.0   B"), Some(0));
        assert_eq!(parse_size("many"), None);
        assert_eq!(human_size(18 * 1024 * 1024), "18.0 MB");
    }

    #[test]
    fn dnf5_dry_run_is_read() {
        let out = "Package           Arch   Version           Repository      Size\nInstalling:\n cmake            x86_64 0:4.3.0-1.fc44    fedora      40.5 MiB\nInstalling dependencies:\n make             x86_64 1:4.4.1-12.fc44   fedora       1.8 MiB\n\nTransaction Summary:\n Installing:        2 packages\n\nTotal size of inbound packages is 18 MiB. Need to download 18 MiB.\nAfter this operation, 53 MiB extra will be used (install 53 MiB, remove 0 B).\n";
        let r = parse_dry_run(Dnf, out);
        assert_eq!(r.packages, s(&["cmake", "make"]));
        assert_eq!((r.download, r.installed), (Some(18 << 20), Some(53 << 20)));
        assert_eq!(
            r.summary(),
            "2 packages, 18.0 MB to download, 53.0 MB on disk"
        );
    }

    #[test]
    fn dnf4_dry_run_is_read() {
        let r = parse_dry_run(Dnf, "Total download size: 18 M\nInstalled size: 53 M\n");
        assert_eq!((r.download, r.installed), (Some(18 << 20), Some(53 << 20)));
    }

    #[test]
    fn apt_print_uris_is_read() {
        let out = "'http://deb.debian.org/debian/pool/main/c/cmake/cmake_3.31.6-2_amd64.deb' cmake_3.31.6-2_amd64.deb 12000000 SHA256:abc\n'http://deb.debian.org/debian/pool/main/m/make-dfsg/make_4.4.1-2_amd64.deb' make_4.4.1-2_amd64.deb 400000 SHA256:def\n";
        let r = parse_dry_run(Apt, out);
        assert_eq!(r.packages, s(&["cmake", "make"]));
        assert_eq!(r.download, Some(12_400_000));
    }

    #[test]
    fn pacman_print_format_is_read() {
        let r = parse_dry_run(
            Pacman,
            "libuv 1.53.0-1 284908 \nrhash 1.4.6-1 186560 \ncmake 4.4.4-1 15649106 \n",
        );
        assert_eq!(r.packages, s(&["libuv", "rhash", "cmake"]));
        assert_eq!(r.download, Some(284908 + 186560 + 15649106));
    }

    #[test]
    fn zypper_dry_run_is_read() {
        let r = parse_dry_run(
            Zypper,
            "Overall download size: 23.1 MiB. Already cached: 0 B. After the operation, additional 115.0 MiB will be used.\n",
        );
        assert_eq!(r.download, Some((23.1 * 1048576.0) as u64));
        assert_eq!(r.installed, Some(115 << 20));
    }

    #[test]
    fn failures_are_told_apart() {
        assert_eq!(classify(Some(0), "done"), Outcome::Installed);
        assert_eq!(
            classify(
                Some(100),
                "E: Could not get lock /var/lib/dpkg/lock-frontend. It is held by process 123 (unattended-upgr)"
            ),
            Outcome::Failed(Failure::Locked)
        );
        assert_eq!(
            classify(
                Some(1),
                "error: failed to init transaction (unable to lock database)"
            ),
            Outcome::Failed(Failure::Locked)
        );
        assert_eq!(
            classify(Some(1), "Waiting for process with pid 1234 to finish"),
            Outcome::Failed(Failure::Locked)
        );
        assert_eq!(
            classify(Some(100), "E: Unable to locate package nosuch"),
            Outcome::Failed(Failure::NotFound("nosuch".into()))
        );
        assert_eq!(
            classify(
                Some(1),
                "Failed to resolve the transaction:\nNo match for argument: zig\n"
            ),
            Outcome::Failed(Failure::NotFound("zig".into()))
        );
        assert_eq!(
            classify(Some(1), "error: target not found: zig"),
            Outcome::Failed(Failure::NotFound("zig".into()))
        );
        assert_eq!(
            classify(
                Some(100),
                "E: Unable to correct problems, you have held broken packages."
            ),
            Outcome::Failed(Failure::Held)
        );
        assert_eq!(
            classify(
                Some(126),
                "Error executing command as another user: Request dismissed (authentication)"
            ),
            Outcome::Failed(Failure::NotAuthorized)
        );
        assert_eq!(
            classify(
                Some(100),
                "Err:1 http://x Temporary failure resolving 'deb.debian.org'"
            ),
            Outcome::Failed(Failure::Network)
        );
        assert_eq!(
            classify(
                Some(1),
                "error: failed retrieving file 'gtk3-1:3.24.50-1-x86_64.pkg.tar.zst' from geo.mirror.pkgbuild.com : The requested URL returned error: 404"
            ),
            Outcome::Failed(Failure::StaleDatabases)
        );
        assert_eq!(
            classify(
                Some(1),
                "error: spirv-tools: signature from \"X\" is unknown trust"
            ),
            Outcome::Failed(Failure::Keyring)
        );
        assert!(matches!(
            classify(Some(2), "boom"),
            Outcome::Failed(Failure::Other(_))
        ));
        assert!(already_installed(
            "cmake is already the newest version (3.31)"
        ));
        assert!(already_installed("Nothing to do."));
    }

    #[test]
    fn apt_lists_are_stale_when_missing_or_old() {
        let dir = std::env::temp_dir().join(format!("sysdeps-apt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let now = std::time::SystemTime::now();
        assert!(apt_lists_stale(&dir, now));
        std::fs::write(
            dir.join("deb.debian.org_debian_dists_stable_main_binary-amd64_Packages"),
            "x",
        )
        .unwrap();
        assert!(!apt_lists_stale(&dir, now));
        assert!(apt_lists_stale(
            &dir,
            now + std::time::Duration::from_secs(3 * 24 * 3600)
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
