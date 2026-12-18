//! The files the installer tools take, written from the settings: the
//! Inno Setup script, the WiX source, the Debian control files, the RPM
//! spec, the APKBUILD and Alpine's `.PKGINFO`, the desktop entry, the
//! AppStream metadata, the MIME types, the AppImage's `AppRun`, and the
//! script that builds the Linux packages (in WSL on Windows).
//!
//! Every generator is a pure function of its input, so the tests compare
//! their text.

use std::path::{Path, PathBuf};

use super::payload::{self, PayloadFile};
use super::settings::{Resolved, Scope, Target};

// ---------------------------------------------------------------------------
// Versions and names
// ---------------------------------------------------------------------------

/// The numeric part of a version, at most `parts` numbers (`1.2.0-beta`
/// → `1.2.0`; Inno Setup, Windows Installer).
pub fn numeric_version(v: &str, parts: usize) -> String {
    let nums: Vec<String> = v
        .split(['-', '+'])
        .next()
        .unwrap_or("")
        .split('.')
        .take(parts)
        .map(|p| {
            p.chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
        })
        .map(|p| if p.is_empty() { "0".into() } else { p })
        .collect();
    if nums.is_empty() {
        "0.0.0".into()
    } else {
        nums.join(".")
    }
}

/// A Debian version (`1.2.0-beta` → `1.2.0~beta`: sorts before 1.2.0).
pub fn deb_version(v: &str) -> String {
    v.replacen('-', "~", 1)
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || ".+~".contains(c) {
                c
            } else {
                '.'
            }
        })
        .collect()
}

/// An RPM version (no `-`: `1.2.0-beta` → `1.2.0~beta`).
pub fn rpm_version(v: &str) -> String {
    v.replace('-', "~")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._+~".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// An Alpine version (`1.2.0-beta` → `1.2.0_beta`; Alpine's suffixes
/// are `_alpha`, `_beta`, `_rc`, `_p`...).
pub fn apk_version(v: &str) -> String {
    v.replace('-', "_")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || "._".contains(*c))
        .collect()
}

/// The first line of the description, short enough for a summary.
pub fn summary(r: &Resolved) -> String {
    let first = r
        .description
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .trim_end_matches('.');
    if first.is_empty() {
        r.app_name.clone()
    } else {
        first.chars().take(80).collect()
    }
}

/// The output file of `target`.
pub fn output_name(r: &Resolved, target: Target) -> String {
    let arch = r.s.architecture;
    match target {
        Target::Inno => format!("{}-{}-setup.exe", r.name, r.version),
        Target::Msi => format!("{}-{}-{}.msi", r.name, r.version, arch.label()),
        Target::Zip => format!("{}-{}-windows-{}.zip", r.name, r.version, arch.label()),
        Target::Deb => format!(
            "{}_{}_{}.deb",
            r.package,
            deb_version(&r.version),
            arch.deb()
        ),
        Target::Rpm => format!(
            "{}-{}-1.{}.rpm",
            r.package,
            rpm_version(&r.version),
            arch.rpm()
        ),
        Target::AppImage => format!(
            "{}-{}-{}.AppImage",
            r.app_name.replace(' ', "_"),
            r.version,
            arch.rpm()
        ),
        Target::Apk => format!("{}-{}-r0.apk", r.package, apk_version(&r.version)),
    }
}

// ---------------------------------------------------------------------------
// Inno Setup
// ---------------------------------------------------------------------------

/// What the Inno Setup script installs.
#[derive(Clone, Debug, Default)]
pub struct WindowsInput {
    /// The program (`target\release\app.exe`).
    pub exe: PathBuf,
    /// The extra files, with their places.
    pub files: Vec<PayloadFile>,
    /// The GTK runtime folder that goes beside the program as `gtk`.
    pub gtk: Option<PathBuf>,
    pub icon: Option<PathBuf>,
    pub license: Option<PathBuf>,
    pub out_dir: PathBuf,
}

/// A quoted Inno Setup parameter: `"` doubled, `{` doubled (constants).
fn iq(s: &str) -> String {
    s.replace('"', "\"\"").replace('{', "{{")
}

/// A [Setup] value (no constants, no line breaks).
fn iv(s: &str) -> String {
    s.replace(['\r', '\n'], " ").replace(['{', '}'], "")
}

/// A path for Inno Setup and WiX (Windows separators).
fn win_path(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\")
}

/// `app.todo`-style ProgID of an extension (`CclTodo.todo`).
pub fn prog_id(r: &Resolved, ext: &str) -> String {
    let base: String = super::settings::title_of(&r.name)
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    format!(
        "{base}.{}",
        ext.trim_start_matches('.').to_ascii_lowercase()
    )
}

/// The Inno Setup script (see the module docs).
pub fn inno_script(r: &Resolved, w: &WindowsInput) -> String {
    let s = &r.s;
    let exe_name = super::file_name_any(&w.exe).unwrap_or_else(|| format!("{}.exe", r.exe));
    let mut o = String::new();
    o.push_str("; Made by Final Forge (Project > Deployment) from the project's installer settings.\n; Changes here are overwritten by the next build: change the settings instead.\n\n[Setup]\n");
    o.push_str(&format!("AppId={{{{{}}}\n", r.guid));
    o.push_str(&format!(
        "AppName={}\nAppVersion={}\nAppVerName={} {}\nAppPublisher={}\n",
        iv(&r.app_name),
        iv(&r.version),
        iv(&r.app_name),
        iv(&r.version),
        iv(&r.publisher)
    ));
    if !r.website.is_empty() {
        o.push_str(&format!(
            "AppPublisherURL={0}\nAppSupportURL={0}\n",
            iv(&r.website)
        ));
    }
    o.push_str(&format!(
        "VersionInfoVersion={}\nVersionInfoDescription={}\n",
        numeric_version(&r.version, 4),
        iv(&summary(r))
    ));
    o.push_str(&format!(
        "DefaultDirName={}\nDefaultGroupName={}\nDisableProgramGroupPage=yes\n",
        r.install_dir.replace(['\r', '\n'], ""),
        iv(&r.app_name)
    ));
    o.push_str(&format!(
        "OutputDir={}\nOutputBaseFilename={}\n",
        win_path(&w.out_dir),
        output_name(r, Target::Inno).trim_end_matches(".exe")
    ));
    o.push_str("Compression=lzma2\nSolidCompression=yes\nWizardStyle=modern\n");
    match s.scope {
        Scope::PerUser => o.push_str("PrivilegesRequired=lowest\n"),
        Scope::PerMachine => o.push_str("PrivilegesRequired=admin\n"),
        Scope::Ask => o.push_str(
            "PrivilegesRequired=lowest\nPrivilegesRequiredOverridesAllowed=dialog commandline\n",
        ),
    }
    let arch = s.architecture.inno();
    if !arch.is_empty() {
        o.push_str(&format!(
            "ArchitecturesAllowed={arch}\nArchitecturesInstallIn64BitMode={arch}\n"
        ));
    }
    o.push_str(&format!(
        "UninstallDisplayIcon={{app}}\\{exe_name}\nUninstallDisplayName={}\n",
        iv(&r.app_name)
    ));
    if let Some(i) = &w.icon {
        o.push_str(&format!("SetupIconFile={}\n", win_path(i)));
    }
    if let Some(l) = &w.license {
        o.push_str(&format!("LicenseFile={}\n", win_path(l)));
    }
    if !s.associations.is_empty() {
        o.push_str("ChangesAssociations=yes\n");
    }
    o.push_str("\n[Languages]\nName: \"english\"; MessagesFile: \"compiler:Default.isl\"\n");
    // The desktop icon is offered, ticked when the settings want one.
    o.push_str("\n[Tasks]\n");
    o.push_str(&format!("Name: \"desktopicon\"; Description: \"{{cm:CreateDesktopIcon}}\"; GroupDescription: \"{{cm:AdditionalIcons}}\"{}\n", if s.desktop_shortcut { "" } else { "; Flags: unchecked" }));
    o.push_str("\n[Files]\n");
    o.push_str(&format!(
        "Source: \"{}\"; DestDir: \"{{app}}\"; Flags: ignoreversion\n",
        iq(&win_path(&w.exe))
    ));
    for f in &w.files {
        let (dir, name) = match f.dest.rsplit_once('/') {
            Some((d, n)) => (
                format!("{{app}}\\{}", iq(&d.replace('/', "\\"))),
                n.to_string(),
            ),
            None => ("{app}".to_string(), f.dest.clone()),
        };
        let src_name = super::file_name_any(&f.source).unwrap_or_default();
        let rename = if src_name == name {
            String::new()
        } else {
            format!("; DestName: \"{}\"", iq(&name))
        };
        o.push_str(&format!(
            "Source: \"{}\"; DestDir: \"{dir}\"{rename}; Flags: ignoreversion\n",
            iq(&win_path(&f.source))
        ));
    }
    if let Some(g) = &w.gtk {
        o.push_str(&format!("Source: \"{}\\*\"; DestDir: \"{{app}}\\gtk\"; Flags: ignoreversion recursesubdirs createallsubdirs\n", iq(&win_path(g))));
    }
    o.push_str("\n[Icons]\n");
    if s.start_menu {
        o.push_str(&format!(
            "Name: \"{{autoprograms}}\\{}\"; Filename: \"{{app}}\\{exe_name}\"\n",
            iq(&r.app_name)
        ));
    }
    o.push_str(&format!(
        "Name: \"{{autodesktop}}\\{}\"; Filename: \"{{app}}\\{exe_name}\"; Tasks: desktopicon\n",
        iq(&r.app_name)
    ));
    if !s.associations.is_empty() {
        o.push_str("\n[Registry]\n");
        for a in &s.associations {
            let ext = a.extension.trim().to_ascii_lowercase();
            let id = prog_id(r, &ext);
            let desc = if a.description.is_empty() {
                format!("{} file", r.app_name)
            } else {
                a.description.clone()
            };
            // The parent first: the uninstaller goes backwards, so the
            // child is gone when it looks at the parent.
            o.push_str(&format!(
                "Root: HKA; Subkey: \"Software\\Classes\\{ext}\"; Flags: uninsdeletekeyifempty\n"
            ));
            o.push_str(&format!("Root: HKA; Subkey: \"Software\\Classes\\{ext}\\OpenWithProgids\"; ValueType: string; ValueName: \"{id}\"; ValueData: \"\"; Flags: uninsdeletevalue uninsdeletekeyifempty\n"));
            o.push_str(&format!("Root: HKA; Subkey: \"Software\\Classes\\{id}\"; ValueType: string; ValueName: \"\"; ValueData: \"{}\"; Flags: uninsdeletekey\n", iq(&desc)));
            o.push_str(&format!("Root: HKA; Subkey: \"Software\\Classes\\{id}\\DefaultIcon\"; ValueType: string; ValueName: \"\"; ValueData: \"{{app}}\\{exe_name},0\"\n"));
            o.push_str(&format!("Root: HKA; Subkey: \"Software\\Classes\\{id}\\shell\\open\\command\"; ValueType: string; ValueName: \"\"; ValueData: \"\"\"{{app}}\\{exe_name}\"\" \"\"%1\"\"\"\n"));
        }
    }
    if s.run_after_install {
        o.push_str("\n[Run]\n");
        o.push_str(&format!("Filename: \"{{app}}\\{exe_name}\"; Description: \"{{cm:LaunchProgram,{}}}\"; Flags: nowait postinstall skipifsilent\n", iq(&r.app_name).replace(',', "%2c")));
    }
    o
}

// ---------------------------------------------------------------------------
// WiX v4 (MSI)
// ---------------------------------------------------------------------------

fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// A WiX identifier from `s` (letters, digits, `_` and `.`, not starting
/// with a digit), unique by an index.
fn wix_id(prefix: &str, i: usize) -> String {
    format!("{prefix}{i}")
}

/// The WiX v4 source of the `.msi` (`wix build`).
pub fn wix_source(r: &Resolved, w: &WindowsInput) -> String {
    let s = &r.s;
    let exe_name = super::file_name_any(&w.exe).unwrap_or_else(|| format!("{}.exe", r.exe));
    let per_user = s.scope != Scope::PerMachine;
    let mut o = String::new();
    o.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!-- Made by Final Forge (Project > Deployment) from the project's installer settings. -->\n");
    o.push_str("<Wix xmlns=\"http://wixtoolset.org/schemas/v4/wxs\">\n");
    o.push_str(&format!(
        "  <Package Name=\"{}\" Manufacturer=\"{}\" Version=\"{}\" UpgradeCode=\"{}\" Scope=\"{}\" Compressed=\"yes\">\n",
        xml(&r.app_name),
        xml(&r.publisher),
        numeric_version(&r.version, 3),
        r.guid,
        if per_user { "perUser" } else { "perMachine" }
    ));
    o.push_str("    <MajorUpgrade DowngradeErrorMessage=\"A newer version of [ProductName] is already installed.\" />\n    <MediaTemplate EmbedCab=\"yes\" />\n");
    if let Some(i) = &w.icon {
        o.push_str(&format!("    <Icon Id=\"AppIcon\" SourceFile=\"{}\" />\n    <Property Id=\"ARPPRODUCTICON\" Value=\"AppIcon\" />\n", xml(&win_path(i))));
    }
    if !r.website.is_empty() {
        o.push_str(&format!(
            "    <Property Id=\"ARPURLINFOABOUT\" Value=\"{}\" />\n",
            xml(&r.website)
        ));
    }
    // The folders: a tree of the files' places.
    let mut files: Vec<(String, PathBuf)> = vec![(exe_name.clone(), w.exe.clone())];
    files.extend(w.files.iter().map(|f| (f.dest.clone(), f.source.clone())));
    let root_dir = if per_user {
        "LocalAppDataFolder"
    } else {
        "ProgramFiles6432Folder"
    };
    o.push_str(&format!("    <StandardDirectory Id=\"{root_dir}\">\n"));
    if per_user {
        o.push_str("      <Directory Id=\"UserPrograms\" Name=\"Programs\">\n");
    }
    o.push_str(&format!(
        "      <Directory Id=\"INSTALLFOLDER\" Name=\"{}\">\n",
        xml(&r.app_name)
    ));
    let mut dirs: Vec<String> = Vec::new();
    for (dest, _) in &files {
        let parts: Vec<&str> = dest.split('/').collect();
        for n in 1..parts.len() {
            let d = parts[..n].join("/");
            if !dirs.contains(&d) {
                dirs.push(d);
            }
        }
    }
    dirs.sort();
    // Nested <Directory> elements, opened and closed in path order.
    let mut open: Vec<String> = Vec::new();
    for d in &dirs {
        while let Some(top) = open.last() {
            if d.starts_with(&format!("{top}/")) {
                break;
            }
            open.pop();
            o.push_str(&format!("{}</Directory>\n", "  ".repeat(4 + open.len())));
        }
        let name = d.rsplit('/').next().unwrap_or(d);
        let idx = dirs.iter().position(|x| x == d).unwrap_or(0);
        o.push_str(&format!(
            "{}<Directory Id=\"{}\" Name=\"{}\">\n",
            "  ".repeat(4 + open.len()),
            wix_id("Dir", idx),
            xml(name)
        ));
        open.push(d.clone());
    }
    while open.pop().is_some() {
        o.push_str(&format!("{}</Directory>\n", "  ".repeat(4 + open.len())));
    }
    o.push_str("      </Directory>\n");
    if per_user {
        o.push_str("      </Directory>\n");
    }
    o.push_str("    </StandardDirectory>\n");
    let reg_key = format!(
        "Software\\{}\\{}",
        xml(&r.publisher.replace(['<', '>'], "")),
        xml(&r.app_name)
    );
    let reg_root = if per_user { "HKCU" } else { "HKLM" };
    // A folder chosen at install (INSTALLFOLDER=...) is remembered, so the
    // uninstall and upgrades find it.
    o.push_str(&format!("    <Property Id=\"INSTALLFOLDER\">\n      <RegistrySearch Id=\"FindInstallFolder\" Root=\"{reg_root}\" Key=\"{reg_key}\" Name=\"InstallFolder\" Type=\"raw\" />\n    </Property>\n"));
    o.push_str("    <ComponentGroup Id=\"AppFiles\">\n");
    o.push_str(&format!("      <Component Id=\"InstallFolderKey\" Directory=\"INSTALLFOLDER\" Guid=\"*\">\n        <RegistryValue Root=\"{reg_root}\" Key=\"{reg_key}\" Name=\"InstallFolder\" Type=\"string\" Value=\"[INSTALLFOLDER]\" KeyPath=\"yes\" />\n      </Component>\n"));
    for (i, (dest, src)) in files.iter().enumerate() {
        let dir = match dest.rsplit_once('/') {
            Some((d, _)) => wix_id("Dir", dirs.iter().position(|x| x == d).unwrap_or(0)),
            None => "INSTALLFOLDER".to_string(),
        };
        let name = dest.rsplit('/').next().unwrap_or(dest);
        if per_user {
            // Per-user components are kept by a registry value.
            o.push_str(&format!("      <Component Id=\"{}\" Directory=\"{dir}\" Guid=\"{}\">\n        <File Id=\"{}\" Source=\"{}\" Name=\"{}\" />\n        <RegistryValue Root=\"HKCU\" Key=\"{reg_key}\" Name=\"{}\" Type=\"integer\" Value=\"1\" KeyPath=\"yes\" />\n        <RemoveFolder Id=\"Rm{}\" On=\"uninstall\" />\n      </Component>\n", wix_id("C", i), super::settings::guid_from(&format!("{}:{dest}", r.guid)), wix_id("F", i), xml(&win_path(src)), xml(name), wix_id("F", i), wix_id("C", i)));
        } else {
            o.push_str(&format!("      <Component Id=\"{}\" Directory=\"{dir}\">\n        <File Id=\"{}\" Source=\"{}\" Name=\"{}\" KeyPath=\"yes\" />\n      </Component>\n", wix_id("C", i), wix_id("F", i), xml(&win_path(src)), xml(name)));
        }
    }
    o.push_str("    </ComponentGroup>\n");
    if s.start_menu || s.desktop_shortcut {
        for (on, place, id) in [
            (s.start_menu, "ProgramMenuFolder", "StartMenu"),
            (s.desktop_shortcut, "DesktopFolder", "Desktop"),
        ] {
            if !on {
                continue;
            }
            o.push_str(&format!(
                "    <StandardDirectory Id=\"{place}\">\n      <Component Id=\"{id}Shortcut\" Guid=\"*\">\n        <Shortcut Id=\"{id}Link\" Name=\"{}\" Target=\"[INSTALLFOLDER]{}\" WorkingDirectory=\"INSTALLFOLDER\" />\n        <RegistryValue Root=\"HKCU\" Key=\"{reg_key}\" Name=\"{id}\" Type=\"integer\" Value=\"1\" KeyPath=\"yes\" />\n      </Component>\n    </StandardDirectory>\n",
                xml(&r.app_name),
                xml(&exe_name)
            ));
        }
    }
    o.push_str("    <Feature Id=\"Main\">\n      <ComponentGroupRef Id=\"AppFiles\" />\n");
    if s.start_menu {
        o.push_str("      <ComponentRef Id=\"StartMenuShortcut\" />\n");
    }
    if s.desktop_shortcut {
        o.push_str("      <ComponentRef Id=\"DesktopShortcut\" />\n");
    }
    o.push_str("    </Feature>\n  </Package>\n</Wix>\n");
    o
}

// ---------------------------------------------------------------------------
// Linux: the files every package installs
// ---------------------------------------------------------------------------

/// A file of a Linux package's tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    /// A file of the project.
    File(PathBuf),
    /// Generated text or bytes.
    Bytes(Vec<u8>),
    /// The Linux build of the program (added by the build).
    Program,
}

/// One entry of the tree: its path below `/` (`usr/bin/app`), what it
/// holds, its mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeEntry {
    pub path: String,
    pub content: Content,
    pub mode: u32,
}

/// Whether a shipped file is a program: an ELF binary, a `#!` script, or (on Unix) a
/// file whose own mode has an execute bit (REMOTE-24).
pub fn is_executable_payload(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 4];
    let n = std::fs::File::open(path)
        .and_then(|mut f| f.read(&mut head))
        .unwrap_or(0);
    if head[..n].starts_with(b"\x7fELF") || head[..n].starts_with(b"#!") {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o111 != 0) {
            return true;
        }
    }
    false
}

/// The menu entry (`<app-id>.desktop`).
pub fn desktop_entry(r: &Resolved, icon: bool) -> String {
    let s = &r.s;
    let mut o = String::from("[Desktop Entry]\nType=Application\n");
    o.push_str(&format!(
        "Name={}\nComment={}\nExec={}{}\n",
        one_line(&r.app_name),
        one_line(&summary(r)),
        r.exe,
        if s.associations.is_empty() { "" } else { " %f" }
    ));
    o.push_str(&format!(
        "Icon={}\nTerminal={}\n",
        if icon {
            r.package.as_str()
        } else {
            "application-x-executable"
        },
        s.linux.terminal
    ));
    let cats: Vec<&str> = s
        .linux
        .categories
        .iter()
        .map(String::as_str)
        .filter(|c| !c.is_empty())
        .collect();
    o.push_str(&format!(
        "Categories={};\n",
        if cats.is_empty() {
            "Utility".to_string()
        } else {
            cats.join(";")
        }
    ));
    if !s.associations.is_empty() {
        let mimes: Vec<String> = s.associations.iter().map(|a| mime_of(r, a)).collect();
        o.push_str(&format!("MimeType={};\n", mimes.join(";")));
    }
    o
}

/// An association's MIME type.
pub fn mime_of(r: &Resolved, a: &super::settings::Association) -> String {
    if a.mime_type.is_empty() {
        format!(
            "application/x-{}-{}",
            r.package,
            a.extension
                .trim()
                .trim_start_matches('.')
                .to_ascii_lowercase()
        )
    } else {
        a.mime_type.clone()
    }
}

/// The shared-mime-info file of the associations.
pub fn mime_xml(r: &Resolved) -> String {
    let mut o = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<mime-info xmlns=\"http://www.freedesktop.org/standards/shared-mime-info\">\n",
    );
    for a in &r.s.associations {
        let desc = if a.description.is_empty() {
            format!("{} file", r.app_name)
        } else {
            a.description.clone()
        };
        o.push_str(&format!("  <mime-type type=\"{}\">\n    <comment>{}</comment>\n    <glob pattern=\"*{}\"/>\n  </mime-type>\n", xml(&mime_of(r, a)), xml(&desc), xml(&a.extension.trim().to_ascii_lowercase())));
    }
    o.push_str("</mime-info>\n");
    o
}

/// AppStream metadata (`<app-id>.metainfo.xml`).
pub fn appstream(r: &Resolved) -> String {
    let license = if r.license == "Proprietary" {
        "LicenseRef-proprietary".to_string()
    } else {
        r.license.clone()
    };
    let mut o = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- Made by Final Forge (Project > Deployment). -->\n<component type=\"desktop-application\">\n",
    );
    o.push_str(&format!("  <id>{}</id>\n  <metadata_license>CC0-1.0</metadata_license>\n  <project_license>{}</project_license>\n", xml(&r.app_id), xml(&license)));
    o.push_str(&format!(
        "  <name>{}</name>\n  <summary>{}</summary>\n",
        xml(&r.app_name),
        xml(&summary(r))
    ));
    o.push_str("  <description>\n");
    for para in r.description.split("\n\n").filter(|p| !p.trim().is_empty()) {
        o.push_str(&format!(
            "    <p>{}</p>\n",
            xml(&para.split_whitespace().collect::<Vec<_>>().join(" "))
        ));
    }
    o.push_str("  </description>\n");
    o.push_str(&format!(
        "  <developer id=\"{}\">\n    <name>{}</name>\n  </developer>\n",
        xml(r
            .app_id
            .rsplit_once('.')
            .map_or(r.app_id.as_str(), |(a, _)| a)),
        xml(&r.publisher)
    ));
    o.push_str(&format!(
        "  <launchable type=\"desktop-id\">{}.desktop</launchable>\n",
        xml(&r.app_id)
    ));
    if !r.website.is_empty() {
        o.push_str(&format!(
            "  <url type=\"homepage\">{}</url>\n",
            xml(&r.website)
        ));
    }
    o.push_str(&format!(
        "  <provides>\n    <binary>{}</binary>\n  </provides>\n",
        xml(&r.exe)
    ));
    o.push_str(&format!(
        "  <releases>\n    <release version=\"{}\"/>\n  </releases>\n",
        xml(&r.version)
    ));
    o.push_str("  <content_rating type=\"oars-1.1\"/>\n</component>\n");
    o
}

/// Which family's conventions a tree follows (where the license goes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Debian,
    Other,
}

/// The files of a Linux package (the program as [`Content::Program`]).
pub fn linux_tree(
    r: &Resolved,
    project: &Path,
    extra: &[PayloadFile],
    family: Family,
) -> Vec<TreeEntry> {
    let s = &r.s;
    let mut t = vec![TreeEntry {
        path: format!("usr/bin/{}", r.exe),
        content: Content::Program,
        mode: 0o755,
    }];
    let icon = (!s.icon_png.is_empty())
        .then(|| project.join(&s.icon_png))
        .filter(|p| p.is_file());
    if s.linux.desktop_entry {
        t.push(TreeEntry {
            path: format!("usr/share/applications/{}.desktop", r.app_id),
            content: Content::Bytes(desktop_entry(r, true).into_bytes()),
            mode: 0o644,
        });
    }
    t.push(TreeEntry {
        path: format!("usr/share/icons/hicolor/256x256/apps/{}.png", r.package),
        content: icon.map_or_else(|| Content::Bytes(default_icon(r)), Content::File),
        mode: 0o644,
    });
    if s.linux.appstream {
        t.push(TreeEntry {
            path: format!("usr/share/metainfo/{}.metainfo.xml", r.app_id),
            content: Content::Bytes(appstream(r).into_bytes()),
            mode: 0o644,
        });
    }
    if !s.associations.is_empty() {
        t.push(TreeEntry {
            path: format!("usr/share/mime/packages/{}.xml", r.package),
            content: Content::Bytes(mime_xml(r).into_bytes()),
            mode: 0o644,
        });
    }
    if !s.license_file.is_empty() {
        let lic = project.join(&s.license_file);
        if lic.is_file() {
            let path = match family {
                Family::Debian => format!("usr/share/doc/{}/copyright", r.package),
                Family::Other => format!(
                    "usr/share/licenses/{}/{}",
                    r.package,
                    lic.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "LICENSE".into())
                ),
            };
            t.push(TreeEntry {
                path,
                content: Content::File(lic),
                mode: 0o644,
            });
        }
    }
    for f in extra {
        t.push(TreeEntry {
            path: payload::join(&format!("usr/share/{}", r.package), &f.dest),
            content: Content::File(f.source.clone()),
            mode: if is_executable_payload(&f.source) {
                0o755
            } else {
                0o644
            },
        });
    }
    t
}

/// A plain 256x256 icon (a rounded tile in the IDE's blue with a lighter
/// band) for programs without one: AppImage needs an icon.
pub fn default_icon(_r: &Resolved) -> Vec<u8> {
    const N: u32 = 256;
    let mut px = vec![0u8; (N * N * 4) as usize];
    for y in 0..N {
        for x in 0..N {
            let (dx, dy) = ((x as i32 - 128).abs() - 96, (y as i32 - 128).abs() - 96);
            let outside = dx > 0 && dy > 0 && (dx * dx + dy * dy) > 32 * 32
                || (x as i32 - 128).abs() > 127
                || (y as i32 - 128).abs() > 127;
            if outside {
                continue;
            }
            let i = ((y * N + x) * 4) as usize;
            let band = (96..160).contains(&y);
            let (r, g, b) = if band {
                (0x6c, 0xb4, 0xf0)
            } else {
                (0x1e, 0x64, 0xb4)
            };
            px[i..i + 4].copy_from_slice(&[r, g, b, 0xff]);
        }
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, N, N);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        if let Ok(mut w) = enc.write_header() {
            let _ = w.write_image_data(&px);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Debian
// ---------------------------------------------------------------------------

/// The `DEBIAN/control` file (`installed_kb`: the files' size).
pub fn deb_control(r: &Resolved, installed_kb: u64) -> String {
    let mut o = format!(
        "Package: {}\nVersion: {}\nSection: {}\nPriority: optional\nArchitecture: {}\nMaintainer: {}\nInstalled-Size: {installed_kb}\n",
        r.package,
        deb_version(&r.version),
        one_line(&r.s.linux.section),
        r.s.architecture.deb(),
        one_line(&r.maintainer)
    );
    if !r.deb_depends.is_empty() {
        o.push_str(&format!(
            "Depends: {}\n",
            one_line(&r.deb_depends.join(", "))
        ));
    }
    if !r.website.is_empty() {
        o.push_str(&format!("Homepage: {}\n", one_line(&r.website)));
    }
    o.push_str(&format!("Description: {}\n", one_line(&summary(r))));
    for l in r.description.lines() {
        o.push_str(&format!(
            " {}\n",
            if l.trim().is_empty() {
                "."
            } else {
                l.trim_end()
            }
        ));
    }
    o
}

/// The maintainer script run after install and removal: the menu and
/// MIME databases refreshed where the tools exist.
pub fn deb_postinst() -> String {
    "#!/bin/sh\nset -e\nif command -v update-desktop-database >/dev/null 2>&1; then update-desktop-database -q /usr/share/applications || true; fi\nif command -v update-mime-database >/dev/null 2>&1; then update-mime-database /usr/share/mime || true; fi\nif command -v gtk-update-icon-cache >/dev/null 2>&1; then gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true; fi\nexit 0\n".into()
}

// ---------------------------------------------------------------------------
// RPM
// ---------------------------------------------------------------------------

/// The spec `rpmbuild -bb` takes: the files are already built (the
/// tree is copied from `%{rootsrc}`, defined on the command line).
/// A single-line value: line breaks would start another field.
fn one_line(s: &str) -> String {
    s.replace(['\r', '\n'], " ")
}

/// A value for an rpm spec header: one line, and `%` literal (rpm expands `%name`).
fn spec(s: &str) -> String {
    one_line(s).replace('%', "%%")
}

pub fn rpm_spec(r: &Resolved, tree: &[TreeEntry]) -> String {
    let mut o = String::from(
        "# Made by Final Forge (Project > Deployment). Build: rpmbuild -bb --define \"rootsrc <tree>\" this.spec\n",
    );
    o.push_str(
        "%global debug_package %{nil}\n%global __strip /bin/true\n%define _build_id_links none\n\n",
    );
    o.push_str(&format!("Name:           {}\nVersion:        {}\nRelease:        1\nSummary:        {}\nLicense:        {}\n", r.package, rpm_version(&r.version), spec(&summary(r)), spec(&r.license)));
    if !r.website.is_empty() {
        o.push_str(&format!("URL:            {}\n", spec(&r.website)));
    }
    o.push_str(&format!(
        "BuildArch:      {}\nVendor:         {}\nPackager:       {}\n",
        r.s.architecture.rpm(),
        spec(&r.publisher),
        spec(&r.maintainer)
    ));
    for d in &r.rpm_depends {
        o.push_str(&format!("Requires:       {}\n", spec(d)));
    }
    o.push_str("\n%description\n");
    // Every line literal: one that starts with `%` would open a section.
    o.push_str(&r.description.trim().replace('%', "%%"));
    o.push_str("\n\n%install\nmkdir -p %{buildroot}\ncp -a %{rootsrc}/. %{buildroot}/\n\n%post\nif command -v update-desktop-database >/dev/null 2>&1; then update-desktop-database -q /usr/share/applications || :; fi\nif command -v update-mime-database >/dev/null 2>&1; then update-mime-database /usr/share/mime || :; fi\n\n%postun\nif command -v update-desktop-database >/dev/null 2>&1; then update-desktop-database -q /usr/share/applications || :; fi\n\n%files\n");
    for e in tree {
        if e.path.starts_with("usr/share/licenses/") {
            o.push_str(&format!("%license \"/{}\"\n", e.path));
        } else {
            o.push_str(&format!("\"/{}\"\n", e.path));
        }
    }
    // Folders the package owns (its own, not the system's).
    let own = format!("usr/share/{}", r.package);
    let mut dirs: Vec<String> = Vec::new();
    for e in tree
        .iter()
        .filter(|e| e.path.starts_with(&format!("{own}/")))
    {
        let mut d = e
            .path
            .rsplit_once('/')
            .map_or(String::new(), |(d, _)| d.to_string());
        while d.len() >= own.len() {
            if !dirs.contains(&d) {
                dirs.push(d.clone());
            }
            d = d
                .rsplit_once('/')
                .map_or(String::new(), |(p, _)| p.to_string());
        }
    }
    dirs.sort();
    for d in dirs {
        o.push_str(&format!("%dir \"/{d}\"\n"));
    }
    o
}

// ---------------------------------------------------------------------------
// Alpine
// ---------------------------------------------------------------------------

/// The APKBUILD for `abuild` on Alpine (the files are already built: the
/// tree beside it, `root/`, is copied into the package).
pub fn apkbuild(r: &Resolved) -> String {
    let q = |s: &str| {
        s.replace('"', "\\\"")
            .replace('$', "\\$")
            .replace('`', "\\`")
    };
    let mut o = String::from(
        "# Made by Final Forge (Project > Deployment).\n# Build on Alpine with: abuild -r   (the program is already built, in root/)\n",
    );
    o.push_str(&format!(
        "pkgname={}\npkgver={}\npkgrel=0\npkgdesc=\"{}\"\n",
        r.package,
        apk_version(&r.version),
        q(&summary(r))
    ));
    o.push_str(&format!(
        "url=\"{}\"\narch=\"{}\"\nlicense=\"{}\"\n",
        q(&r.website),
        r.s.architecture.rpm(),
        q(&r.license)
    ));
    o.push_str(&format!("depends=\"{}\"\n", q(&r.apk_depends.join(" "))));
    o.push_str("makedepends=\"\"\nsource=\"\"\noptions=\"!check !strip\"\n\npackage() {\n\tmkdir -p \"$pkgdir\"\n\tcp -a \"$startdir/root/.\" \"$pkgdir/\"\n}\n");
    o
}

/// Alpine's `.PKGINFO` (an apk v2 package's control file).
pub fn pkginfo(r: &Resolved, size: u64, datahash: &str, builddate: u64) -> String {
    let mut o = String::from("# Generated by Final Forge\n");
    o.push_str(&format!(
        "pkgname = {}\npkgver = {}-r0\npkgdesc = {}\n",
        r.package,
        apk_version(&r.version),
        one_line(&summary(r))
    ));
    if !r.website.is_empty() {
        o.push_str(&format!("url = {}\n", one_line(&r.website)));
    }
    o.push_str(&format!("builddate = {builddate}\npackager = {}\nsize = {size}\narch = {}\norigin = {}\nmaintainer = {}\nlicense = {}\n", one_line(&r.maintainer), r.s.architecture.rpm(), r.package, one_line(&r.maintainer), one_line(&r.license)));
    for d in &r.apk_depends {
        o.push_str(&format!("depend = {}\n", one_line(d)));
    }
    o.push_str(&format!("datahash = {datahash}\n"));
    o
}

// ---------------------------------------------------------------------------
// AppImage
// ---------------------------------------------------------------------------

/// The AppImage's entry point: the program in `usr/bin`, with the
/// AppDir's libraries and data first on the paths.
pub fn app_run(r: &Resolved) -> String {
    format!(
        "#!/bin/sh\n# Made by Final Forge: starts {} from the AppImage.\nHERE=\"$(dirname \"$(readlink -f \"$0\")\")\"\nexport PATH=\"$HERE/usr/bin:$PATH\"\nexport LD_LIBRARY_PATH=\"$HERE/usr/lib${{LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}}\"\nexport XDG_DATA_DIRS=\"$HERE/usr/share:${{XDG_DATA_DIRS:-/usr/local/share:/usr/share}}\"\nexec \"$HERE/usr/bin/{}\" \"$@\"\n",
        one_line(&r.app_name),
        r.exe
    )
}

// ---------------------------------------------------------------------------
// The Linux build script
// ---------------------------------------------------------------------------

/// How the Linux build makes the program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinuxBuild {
    /// The project folder as Linux sees it (`/mnt/c/code/app`).
    pub project: String,
    /// The shell command that builds it, run in the project folder.
    pub command: String,
    /// Where the program is then, a shell word (may use `$CARGO_TARGET_DIR`).
    pub output: String,
    /// The Alpine build when it differs (musl): command and output.
    pub apk: Option<(String, String)>,
    /// The `.apk`'s program is built in the Alpine build environment
    /// (see [`ALPINE_SCRIPT`]): the name of its cargo target folder there.
    pub alpine: Option<String>,
    /// The cargo target folder's default (Rust).
    pub target_dir: Option<String>,
}

/// Where the Alpine build environment lives on the Linux side (Final
/// Forge's cache: delete the folder to start afresh).
pub const ALPINE_CACHE: &str = "~/.cache/final-forge/alpine";

/// The packages of the Alpine build environment (rustup brings the
/// current stable Rust, newer than Alpine's own).
pub const ALPINE_PACKAGES: &str = "build-base pkgconf gtk+3.0-dev rustup";

/// The Alpine build environment of `build-linux.sh`: Alpine's
/// minirootfs (latest stable, checked against its SHA-256) unpacked in
/// [`ALPINE_CACHE`]`/root`, with [`ALPINE_PACKAGES`] and Rust; entered
/// with `unshare` (a user namespace: no root, no sudo, and the mounts end
/// with it), the project's top folder bound at its own path.  `{cache}`,
/// `{arch}` and `{packages}` are filled in.
pub const ALPINE_SCRIPT: &str = r#"ALPINE="${FINAL_FORGE_ALPINE:-{cache}}"
ALPINE="${ALPINE/#\~/$HOME}"
alpine_run() {
  need unshare "install util-linux"
  local rest="${PROJECT#/}"
  local top="/${rest%%/*}"
  case "$top" in /|/bin|/dev|/etc|/lib|/lib64|/proc|/root|/run|/sbin|/sys|/usr|/var) top="$PROJECT";; esac
  mkdir -p "$ALPINE/root$top"
  local env=(HOME=/root TERM=dumb PATH=/root/.cargo/bin:/usr/sbin:/usr/bin:/sbin:/bin PROJECT="$PROJECT")
  [ -z "${CARGO_BUILD_JOBS:-}" ] || env+=(CARGO_BUILD_JOBS="$CARGO_BUILD_JOBS")
  unshare -rmpf --propagation private sh -c 'R="$1"; T="$2"; shift 2; mount --rbind /dev "$R/dev" && mount -t proc proc "$R/proc" && mount --rbind "$T" "$R$T" && exec chroot "$R" /usr/bin/env -i "$@"' sh "$ALPINE/root" "$top" "${env[@]}" /bin/sh -c "$1"
}
alpine_env() {
  need unshare "install util-linux"
  need curl "install curl"
  if [ ! -f "$ALPINE/root/etc/alpine-release" ]; then
    local url=https://dl-cdn.alpinelinux.org/alpine/latest-stable/releases/{arch} file sum
    read -r file sum < <(curl -fsSL --retry 2 "$url/latest-releases.yaml" | awk '/flavor: alpine-minirootfs/ {m=1} m && $1 == "file:" {f=$2} m && $1 == "sha256:" {print f, $2; exit}') || true
    [ -n "${sum:-}" ] || { echo "No Alpine minirootfs listed at $url" >&2; exit 1; }
    echo "Downloading $url/$file"
    curl -fsSL --retry 2 -o "$WORK/$file" "$url/$file"
    echo "$sum  $WORK/$file" | sha256sum -c --quiet -
    rm -rf "$ALPINE/root"
    mkdir -p "$ALPINE/root"
    tar --no-same-owner -xzf "$WORK/$file" -C "$ALPINE/root"
    echo "Alpine $(cat "$ALPINE/root/etc/alpine-release") in $ALPINE"
  fi
  cp -L /etc/resolv.conf "$ALPINE/root/etc/resolv.conf"
  # apk cannot give files other owners in a user namespace (a warning, not a failure).
  alpine_run 'apk add -q --no-progress {packages} || true; apk info -e {packages} >/dev/null || { echo "Alpine could not install: {packages}" >&2; exit 1; }
    if [ -x /root/.cargo/bin/cargo ]; then rustup update stable --no-self-update >/dev/null 2>&1 || echo "Rust was not updated (offline?)"; else echo "Installing Rust (rustup)"; rustup-init -y -q --profile minimal --default-toolchain stable --no-modify-path >/tmp/rustup.log 2>&1 || { cat /tmp/rustup.log; exit 1; }; fi
    echo "Alpine $(cat /etc/alpine-release), $(rustc -V)"'
  echo "The Alpine build environment: $(du -sh "$ALPINE" | cut -f1) in $ALPINE"
}
"#;

/// `s` quoted for a POSIX shell.
pub fn sh(s: &str) -> String {
    if !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./=:+,@%".contains(c))
    {
        return s.to_string();
    }
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// The script beside the generated files (`linux/build-linux.sh`) that
/// builds the program and the packages in Linux: `bash build-linux.sh
/// build deb rpm appimage` (each word a step; see the functions in it).
/// It copies the tree to a Linux temporary folder first, so the files
/// get proper owners and modes even when they sit on a Windows drive.
pub fn linux_script(r: &Resolved, b: &LinuxBuild, tree: &[TreeEntry]) -> String {
    let deb = output_name(r, Target::Deb);
    let rpm = output_name(r, Target::Rpm);
    let appimage = output_name(r, Target::AppImage);
    let arch = r.s.architecture.rpm();
    let sign = if r.s.signing.linux.is_empty() {
        String::new()
    } else {
        r.s.signing.linux.replace("{file}", "\"$1\"")
    };
    let mut o = String::new();
    o.push_str("#!/usr/bin/env bash\n");
    o.push_str(&format!(
        "# Made by Final Forge (Project > Deployment): builds the Linux packages of {}.\n",
        r.app_name.replace(['\r', '\n'], " ")
    ));
    o.push_str("# Usage: bash build-linux.sh build [alpine_env build_apk] deb rpm appimage\nset -euo pipefail\n");
    o.push_str("HERE=\"$(cd \"$(dirname \"${BASH_SOURCE[0]}\")\" && pwd)\"\nOUT=\"$(dirname \"$HERE\")\"\n");
    o.push_str(&format!("PROJECT={}\n", sh(&b.project)));
    // The names are quoted once, here (REMOTE-22): the functions below only expand them.
    o.push_str(&format!(
        "EXE={}\nPKG={}\nAPPID={}\nDEB={}\nRPM={}\nAPPIMAGE={}\n",
        sh(&r.exe),
        sh(&r.package),
        sh(&r.app_id),
        sh(&deb),
        sh(&rpm),
        sh(&appimage)
    ));
    if let Some(t) = &b.target_dir {
        o.push_str(&format!("export CARGO_TARGET_DIR=\"${{CARGO_TARGET_DIR:-{t}}}\"\nCARGO_TARGET_DIR=\"${{CARGO_TARGET_DIR/#\\~/$HOME}}\"\n"));
    }
    o.push_str("WORK=\"$(mktemp -d)\"\ntrap 'rm -rf \"$WORK\"' EXIT\n");
    o.push_str("need() { command -v \"$1\" >/dev/null 2>&1 || { echo \"MISSING $1: $2\" >&2; exit 3; }; }\n");
    o.push_str(&format!(
        "sign() {{ {}; }}\n",
        if sign.is_empty() {
            ":".to_string()
        } else {
            sign
        }
    ));
    o.push_str(&format!("build() {{\n  cd \"$PROJECT\"\n  echo {}\n  {}\n  install -Dm755 {} \"$HERE/bin/$EXE\"\n}}\n", sh(&format!("Building: {}", b.command)), b.command, b.output));
    if b.alpine.is_some() {
        o.push_str(
            &ALPINE_SCRIPT
                .replace("{cache}", ALPINE_CACHE)
                .replace("{arch}", r.s.architecture.rpm())
                .replace("{packages}", ALPINE_PACKAGES),
        );
    }
    if let Some((cmd, out)) = &b.apk {
        o.push_str(&format!("build_apk() {{\n  cd \"$PROJECT\"\n  echo {}\n  {cmd}\n  install -Dm755 {out} \"$HERE/bin/${{EXE}}-apk\"\n}}\n", sh(&if b.alpine.is_some() { "Building in Alpine: cargo build --release --color=never".to_string() } else { format!("Building for Alpine: {cmd}") })));
    }
    o.push_str(&format!(
        "stage() {{\n  rm -rf \"$WORK/root\"\n  cp -r \"$HERE/root\" \"$WORK/root\"\n  find \"$WORK/root\" -type d -exec chmod 755 {{}} +\n  find \"$WORK/root\" -type f -exec chmod 644 {{}} +\n  install -Dm755 \"$HERE/bin/$EXE\" \"$WORK/root/usr/bin/$EXE\"\n{}}}\n",
        // Shipped programs and scripts keep their executable bit (REMOTE-24).
        tree.iter()
            .filter(|e| e.mode == 0o755 && !matches!(e.content, Content::Program))
            .map(|e| format!("  chmod 755 \"$WORK/root\"/{}\n", sh(&e.path)))
            .collect::<String>()
    ));
    o.push_str(
        "pkg_deb() {\n  need dpkg-deb \"install dpkg (pacman -S dpkg, apt install dpkg-dev, dnf install dpkg)\"\n  stage\n  rm -rf \"$WORK/root/usr/share/licenses\"\n  mkdir -p \"$WORK/root/DEBIAN\"\n  cp \"$HERE/debian/control\" \"$HERE/debian/postinst\" \"$WORK/root/DEBIAN/\"\n  cp \"$HERE/debian/postinst\" \"$WORK/root/DEBIAN/postrm\"\n  if [ -f \"$HERE/debian/copyright\" ]; then install -Dm644 \"$HERE/debian/copyright\" \"$WORK/root/usr/share/doc/$PKG/copyright\"; fi\n  chmod 755 \"$WORK/root/DEBIAN\" \"$WORK/root/DEBIAN/postinst\" \"$WORK/root/DEBIAN/postrm\"\n  chmod 644 \"$WORK/root/DEBIAN/control\"\n  size=$(du -sk --exclude=DEBIAN \"$WORK/root\" | cut -f1)\n  sed -i \"s/^Installed-Size: .*/Installed-Size: $size/\" \"$WORK/root/DEBIAN/control\"\n  dpkg-deb --root-owner-group -Zxz --build \"$WORK/root\" \"$OUT/$DEB\"\n  sign \"$OUT/$DEB\"\n  echo \"Made $OUT/$DEB\"\n}\n"
    );
    o.push_str(&format!(
        "pkg_rpm() {{\n  need rpmbuild \"install rpm (pacman -S rpm-tools, apt install rpm, dnf install rpm-build)\"\n  stage\n  rm -rf \"$WORK/root/usr/share/doc\"\n  rpmbuild -bb --quiet --define \"_topdir $WORK/rpmbuild\" --define \"_rpmdir $WORK/rpms\" --define \"_build_name_fmt %%{{NAME}}-%%{{VERSION}}-%%{{RELEASE}}.%%{{ARCH}}.rpm\" --define \"rootsrc $WORK/root\" --target {arch} \"$HERE/$PKG.spec\"\n  cp \"$WORK/rpms/$RPM\" \"$OUT/$RPM\"\n  sign \"$OUT/$RPM\"\n  echo \"Made $OUT/$RPM\"\n}}\n"
    ));
    o.push_str(&format!(
        "pkg_appimage() {{\n  need appimagetool \"Project > Deployment offers it (it goes in ~/.local/bin), or get it from github.com/AppImage/appimagetool/releases\"\n  stage\n  rm -rf \"$WORK/root/usr/share/doc\" \"$WORK/root/usr/share/licenses\"\n  mv \"$WORK/root\" \"$WORK/AppDir\"\n  install -m755 \"$HERE/appimage/AppRun\" \"$WORK/AppDir/AppRun\"\n  install -m644 \"$HERE/appimage/$APPID.desktop\" \"$WORK/AppDir/$APPID.desktop\"\n  install -m644 \"$WORK/AppDir/usr/share/icons/hicolor/256x256/apps/$PKG.png\" \"$WORK/AppDir/$PKG.png\"\n  ln -sf \"$PKG.png\" \"$WORK/AppDir/.DirIcon\"\n  rm -f \"$OUT/$APPIMAGE\"\n  # No FUSE in WSL and containers: appimagetool (an AppImage itself) unpacks and runs.\n  APPIMAGE_EXTRACT_AND_RUN=1 ARCH={arch} appimagetool --no-appstream \"$WORK/AppDir\" \"$OUT/$APPIMAGE\"\n  mv \"$WORK/AppDir\" \"$WORK/root\"\n  sign \"$OUT/$APPIMAGE\"\n  echo \"Made $OUT/$APPIMAGE\"\n}}\n"
    ));
    o.push_str("if [ \"${1:-}\" = sign ]; then sign \"$2\"; exit; fi\n[ $# -gt 0 ] || set -- build deb rpm appimage\nfor step in \"$@\"; do case \"$step\" in deb|rpm|appimage) \"pkg_$step\";; *) \"$step\";; esac; done\n");
    o
}

#[cfg(test)]
mod executable_tests {
    use super::is_executable_payload;

    #[test]
    fn a_shipped_script_keeps_its_executable_bit() {
        let dir = std::env::temp_dir().join(format!("ff-remote24-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (sh, txt) = (dir.join("run.sh"), dir.join("notes.txt"));
        std::fs::write(&sh, "#!/bin/sh\necho hi\n").unwrap();
        std::fs::write(&txt, "hello").unwrap();
        assert!(is_executable_payload(&sh));
        assert!(!is_executable_payload(&txt));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
