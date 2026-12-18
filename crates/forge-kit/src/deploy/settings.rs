//! A project's installer settings, and the project facts they default to.
//!
//! The settings live in the project, beside what they describe:
//!
//! * Rust: `[package.metadata.rust-studio.installer]` in `Cargo.toml`
//!   (cargo ignores `package.metadata`);
//! * Python: `[tool.rust-studio.installer]` in `pyproject.toml`;
//! * Nim, Zig and the rest: `rust-studio-installer.toml` in the project
//!   folder (the same keys at its top level).
//!
//! Every key is optional: an empty value takes the project's own (the
//! name, version, description, authors, license and homepage of its
//! manifest), so a project without settings still gets installers.
//! Saving rewrites only the installer table; the rest of the manifest,
//! comments included, stays as it was.  No secret is ever stored: the
//! signing hook is a command line, which reads its password or token from
//! the environment.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The file holding the settings of a project that has no TOML manifest.
pub const SETTINGS_FILE: &str = "rust-studio-installer.toml";

/// Who the installer installs for (Windows).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Scope {
    /// The user's own Programs folder, no administrator rights.
    #[default]
    PerUser,
    /// Program Files, for everyone (administrator rights).
    PerMachine,
    /// Per user, with a choice in the installer to install for everyone.
    Ask,
}

impl Scope {
    pub const ALL: [Scope; 3] = [Scope::PerUser, Scope::PerMachine, Scope::Ask];
    pub fn label(self) -> &'static str {
        match self {
            Scope::PerUser => "For the current user (no administrator rights)",
            Scope::PerMachine => "For all users (administrator rights)",
            Scope::Ask => "Ask during setup (current user by default)",
        }
    }
}

/// The processor the program is built for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Arch {
    #[default]
    X64,
    Arm64,
    X86,
}

impl Arch {
    pub const ALL: [Arch; 3] = [Arch::X64, Arch::Arm64, Arch::X86];
    pub fn label(self) -> &'static str {
        match self {
            Arch::X64 => "x64",
            Arch::Arm64 => "arm64",
            Arch::X86 => "x86",
        }
    }
    /// Debian's name (`amd64`).
    pub fn deb(self) -> &'static str {
        match self {
            Arch::X64 => "amd64",
            Arch::Arm64 => "arm64",
            Arch::X86 => "i386",
        }
    }
    /// RPM's, Alpine's and AppImage's name (`x86_64`).
    pub fn rpm(self) -> &'static str {
        match self {
            Arch::X64 => "x86_64",
            Arch::Arm64 => "aarch64",
            Arch::X86 => "i686",
        }
    }
    /// Inno Setup's `ArchitecturesAllowed` (empty: any).
    pub fn inno(self) -> &'static str {
        match self {
            Arch::X64 => "x64compatible",
            Arch::Arm64 => "arm64",
            Arch::X86 => "",
        }
    }
}

/// What the builder makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Target {
    /// `name-version-setup.exe`, from an Inno Setup script.
    Inno,
    /// A Windows Installer package, from a WiX v4 source (optional).
    Msi,
    /// The program and its files in a `.zip`: always possible.
    Zip,
    Deb,
    Rpm,
    AppImage,
    /// Alpine Linux's package.
    Apk,
}

impl Target {
    pub const ALL: [Target; 7] = [
        Target::Inno,
        Target::Msi,
        Target::Zip,
        Target::Deb,
        Target::Rpm,
        Target::AppImage,
        Target::Apk,
    ];
    /// Its key in the settings and the tools (`app-image`).
    pub fn key(self) -> &'static str {
        match self {
            Target::Inno => "inno",
            Target::Msi => "msi",
            Target::Zip => "zip",
            Target::Deb => "deb",
            Target::Rpm => "rpm",
            Target::AppImage => "app-image",
            Target::Apk => "apk",
        }
    }
    pub fn from_key(key: &str) -> Option<Target> {
        let k = key.trim().to_ascii_lowercase().replace(['_', ' '], "-");
        Target::ALL.into_iter().find(|t| {
            t.key() == k
                || (k == "appimage" && *t == Target::AppImage)
                || (k == "innosetup" || k == "setup" || k == "exe") && *t == Target::Inno
        })
    }
    /// What it is, for people.
    pub fn label(self) -> &'static str {
        match self {
            Target::Inno => "Windows setup (.exe, Inno Setup)",
            Target::Msi => "Windows Installer (.msi, WiX)",
            Target::Zip => "Portable Windows .zip",
            Target::Deb => "Debian/Ubuntu package (.deb)",
            Target::Rpm => "Fedora/openSUSE package (.rpm)",
            Target::AppImage => "AppImage (any Linux)",
            Target::Apk => "Alpine package (.apk)",
        }
    }
    /// Made from a Linux build of the program.
    pub fn is_linux(self) -> bool {
        matches!(
            self,
            Target::Deb | Target::Rpm | Target::AppImage | Target::Apk
        )
    }
}

/// Files and folders that go with the program.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct ExtraFiles {
    /// A path or glob relative to the project (`assets/**/*.png`,
    /// `README.md`, `data` for a whole folder).
    pub source: String,
    /// Where they go, relative to the installation folder (Windows) or
    /// `/usr/share/<package>` (Linux); empty: the top.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub dest: String,
}

/// A file type the program opens.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Association {
    /// `.todo`.
    pub extension: String,
    /// `Todo list`.
    pub description: String,
    /// The Linux MIME type (empty: `application/x-<package>-<ext>`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub mime_type: String,
}

/// Commands that sign what is built.  `{file}` is replaced by the file's
/// path; passwords and tokens come from environment variables the command
/// reads, never from these settings.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Signing {
    /// Run for the program and then for each Windows output
    /// (`signtool sign /a /fd sha256 /tr http://timestamp.digicert.com /td sha256 {file}`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub windows: String,
    /// Run (in Linux) for each Linux package (`rpm --addsign {file}`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub linux: String,
}

/// Build commands instead of the language's own.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct BuildCommands {
    /// Run in the project folder on Windows (empty: the language's
    /// release build).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub windows: String,
    /// Run in the project folder in Linux.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub linux: String,
    /// The program a custom Windows build makes, relative to the project.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub windows_output: String,
    /// The program a custom Linux build makes, relative to the project.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub linux_output: String,
}

/// Windows only.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct WindowsSettings {
    /// The installer's identity (a GUID): kept, so a new version upgrades
    /// the old one.  Empty: derived from the package name.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub app_guid: String,
    /// Carry the GTK runtime beside the program (GTK programs).
    pub gtk_runtime: bool,
}

/// Packages per Linux family.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Depends {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub deb: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rpm: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub apk: Vec<String>,
}

/// Linux only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct LinuxSettings {
    /// The package's name (empty: the program's, lower case).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub package_name: String,
    /// `Name <mail>` (empty: the publisher).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub maintainer: String,
    /// Freedesktop menu categories (`Utility`, `Office`, `Development`).
    pub categories: Vec<String>,
    /// Debian's section.
    pub section: String,
    /// Extra dependencies per family; GTK 3 is added for CCL programs
    /// unless `no-default-depends`.
    pub depends: Depends,
    pub no_default_depends: bool,
    /// A menu entry (`.desktop` file).
    pub desktop_entry: bool,
    /// A console program (the menu entry opens a terminal).
    pub terminal: bool,
    /// AppStream metadata (`/usr/share/metainfo`), for software centers.
    pub appstream: bool,
    /// The WSL distribution that builds the Linux packages on Windows
    /// (empty: the default one).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub wsl_distro: String,
    /// The Rust target of the Alpine build, cross-compiled by the Linux
    /// side's own cargo (empty: a Rust program is built inside the Alpine
    /// build environment, against Alpine's musl; see [`builds_in_alpine`]).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub apk_rust_target: String,
}

impl Default for LinuxSettings {
    fn default() -> Self {
        LinuxSettings {
            package_name: String::new(),
            maintainer: String::new(),
            categories: vec!["Utility".into()],
            section: "utils".into(),
            depends: Depends::default(),
            no_default_depends: false,
            desktop_entry: true,
            terminal: false,
            appstream: false,
            wsl_distro: String::new(),
            apk_rust_target: String::new(),
        }
    }
}

/// Everything the installer builder needs to know (see the module docs).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct InstallerSettings {
    /// The name people see (empty: from the package name, `my-app` → `My App`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub app_name: String,
    /// Empty: the project's version.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub version: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub publisher: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub website: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Reverse-DNS id (`com.example.todo`) for AppStream and the desktop
    /// file; empty: from the website, else `io.github.<package>`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub app_id: String,
    /// The program's file name without `.exe` (empty: the project's).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub executable: String,
    /// The Windows icon (`.ico`), relative to the project.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub icon: String,
    /// The Linux icon (`.png`, 256x256 is best).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub icon_png: String,
    /// Shown for agreement in the Windows setup, installed as the
    /// copyright file on Linux.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub license_file: String,
    /// The default installation folder on Windows, in Inno Setup's terms
    /// (empty: `{autopf}\<app name>`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub install_dir: String,
    pub start_menu: bool,
    pub desktop_shortcut: bool,
    pub run_after_install: bool,
    pub scope: Scope,
    pub architecture: Arch,
    /// What Build All makes.
    pub targets: Vec<Target>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<ExtraFiles>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub associations: Vec<Association>,
    pub signing: Signing,
    pub build: BuildCommands,
    pub windows: WindowsSettings,
    pub linux: LinuxSettings,
}

impl Default for InstallerSettings {
    fn default() -> Self {
        InstallerSettings {
            app_name: String::new(),
            version: String::new(),
            publisher: String::new(),
            website: String::new(),
            description: String::new(),
            app_id: String::new(),
            executable: String::new(),
            icon: String::new(),
            icon_png: String::new(),
            license_file: String::new(),
            install_dir: String::new(),
            start_menu: true,
            desktop_shortcut: false,
            run_after_install: true,
            scope: Scope::PerUser,
            architecture: Arch::X64,
            targets: vec![
                Target::Inno,
                Target::Zip,
                Target::Deb,
                Target::Rpm,
                Target::AppImage,
            ],
            files: Vec::new(),
            associations: Vec::new(),
            signing: Signing::default(),
            build: BuildCommands::default(),
            windows: WindowsSettings::default(),
            linux: LinuxSettings::default(),
        }
    }
}

// ---------------------------------------------------------------------------
// The project
// ---------------------------------------------------------------------------

/// What the project's manifest says (the defaults of the settings).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectInfo {
    pub dir: PathBuf,
    /// `rust`, `nim`, `zig`, `python`.
    pub language: String,
    /// The package (and program) name.
    pub name: String,
    pub version: String,
    pub description: String,
    pub authors: Vec<String>,
    pub license: String,
    pub homepage: String,
    /// The program depends on CCL (GTK 3 on Linux).
    pub uses_ccl: bool,
    /// The program uses the GTK widgetset on Windows too.
    pub gtk_on_windows: bool,
}

/// The project in `dir`: its language and manifest facts.
pub fn project_info(dir: &Path) -> Result<ProjectInfo, String> {
    let language = crate::lang::of_project(dir).map(|l| l.id()).unwrap_or(
        if dir.join("Cargo.toml").is_file() {
            "rust"
        } else {
            ""
        },
    );
    let mut p = ProjectInfo {
        dir: dir.to_path_buf(),
        language: language.to_string(),
        ..ProjectInfo::default()
    };
    let folder_name = || crate::codegen::package_name(dir);
    match language {
        "rust" => {
            let text = std::fs::read_to_string(dir.join("Cargo.toml"))
                .map_err(|e| format!("{}: {e}", dir.join("Cargo.toml").display()))?;
            let doc = text
                .parse::<toml_edit::DocumentMut>()
                .map_err(|e| format!("Cargo.toml: {e}"))?;
            let pkg = doc
                .get("package")
                .ok_or("the Cargo.toml has no [package]")?;
            let s = |k: &str| {
                pkg.get(k)
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string()
            };
            p.name = s("name");
            p.version = s("version");
            p.description = s("description");
            p.license = s("license");
            p.homepage = if s("homepage").is_empty() {
                s("repository")
            } else {
                s("homepage")
            };
            p.authors = pkg
                .get("authors")
                .and_then(|a| a.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            p.uses_ccl = text.contains("ccl");
            p.gtk_on_windows = crate::codegen::project_widgetset(&text) == "gtk";
        }
        "python" => {
            let text = std::fs::read_to_string(dir.join("pyproject.toml")).unwrap_or_default();
            let doc = text.parse::<toml_edit::DocumentMut>().unwrap_or_default();
            if let Some(prj) = doc.get("project") {
                let s = |k: &str| {
                    prj.get(k)
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string()
                };
                p.name = s("name");
                p.version = s("version");
                p.description = s("description");
                p.license = prj
                    .get("license")
                    .and_then(|l| {
                        l.as_str()
                            .map(str::to_string)
                            .or_else(|| l.get("text")?.as_str().map(str::to_string))
                    })
                    .unwrap_or_default();
                p.authors = prj
                    .get("authors")
                    .and_then(|a| a.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| {
                                v.as_inline_table()?
                                    .get("name")?
                                    .as_str()
                                    .map(str::to_string)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                p.homepage = prj
                    .get("urls")
                    .and_then(|u| u.get("Homepage").or_else(|| u.get("homepage")))
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();
            }
            p.uses_ccl = text.contains("ccl");
        }
        _ => {
            p.name = folder_name();
            if let Some(l) = crate::lang::by_id(language) {
                l.deploy_facts(dir, &mut p);
            }
        }
    }
    if p.name.is_empty() {
        p.name = folder_name();
    }
    Ok(p)
}

// ---------------------------------------------------------------------------
// Where the settings live, loading and saving
// ---------------------------------------------------------------------------

/// The file and the table that hold a project's settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub file: PathBuf,
    /// The table's path in the file (empty: the top level).
    pub table: &'static [&'static str],
}

/// Where the settings of the project in `dir` (language `language`) live.
pub fn location(dir: &Path, language: &str) -> Location {
    match language {
        "rust" => Location {
            file: dir.join("Cargo.toml"),
            table: &["package", "metadata", "rust-studio", "installer"],
        },
        "python" if dir.join("pyproject.toml").is_file() => Location {
            file: dir.join("pyproject.toml"),
            table: &["tool", "rust-studio", "installer"],
        },
        _ => Location {
            file: dir.join(SETTINGS_FILE),
            table: &[],
        },
    }
}

/// The settings in the manifest text `text` at `table` (defaults when
/// there are none).
pub fn parse(text: &str, table: &[&str]) -> Result<InstallerSettings, String> {
    let doc = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|e| e.to_string())?;
    let mut item = doc.as_item();
    for key in table {
        match item.get(key) {
            Some(i) => item = i,
            None => return Ok(InstallerSettings::default()),
        }
    }
    let Some(t) = item.as_table_like() else {
        return Err(format!("{} is not a table", table.join(".")));
    };
    // The table on its own, as a document of its own.
    let mut own = toml_edit::DocumentMut::new();
    for (k, v) in t.iter() {
        own.insert(k, v.clone());
    }
    toml_edit::de::from_str(&own.to_string()).map_err(|e| format!("the installer settings: {e}"))
}

/// `t` with its inline tables as `[sections]` and its arrays of inline
/// tables as `[[arrays]]` (easier to read and edit by hand); empty
/// sections left out.
fn sections(t: toml_edit::Table) -> toml_edit::Table {
    let mut out = toml_edit::Table::new();
    for (k, item) in t {
        let item = match item {
            toml_edit::Item::Value(toml_edit::Value::InlineTable(it)) => {
                let sub = sections(it.into_table());
                if sub.is_empty() {
                    continue;
                }
                toml_edit::Item::Table(sub)
            }
            toml_edit::Item::Value(toml_edit::Value::Array(a))
                if !a.is_empty() && a.iter().all(|v| v.is_inline_table()) =>
            {
                let mut aot = toml_edit::ArrayOfTables::new();
                for v in a {
                    if let toml_edit::Value::InlineTable(it) = v {
                        aot.push(sections(it.into_table()));
                    }
                }
                toml_edit::Item::ArrayOfTables(aot)
            }
            toml_edit::Item::Table(sub) => toml_edit::Item::Table(sections(sub)),
            other => other,
        };
        out.insert(&k, item);
    }
    out
}

/// `text` with `settings` at `table` (the rest of the file untouched).
pub fn with_settings(
    text: &str,
    table: &[&str],
    settings: &InstallerSettings,
) -> Result<String, String> {
    let mut doc = text
        .strip_prefix('\u{FEFF}')
        .unwrap_or(text)
        .parse::<toml_edit::DocumentMut>()
        .map_err(|e| e.to_string())?;
    let new = toml_edit::ser::to_document(settings).map_err(|e| e.to_string())?;
    let mut fresh = sections(new.as_table().clone());
    // Sub-tables as [a.b.c] sections, below the plain keys.
    fresh.set_implicit(false);
    if table.is_empty() {
        let root = doc.as_table_mut();
        root.clear();
        for (k, v) in fresh.iter() {
            root.insert(k, v.clone());
        }
        return Ok(crate::codegen::toml_roundtrip(text, &doc));
    }
    let mut cur = doc.as_table_mut();
    for key in &table[..table.len() - 1] {
        if !cur.contains_key(key) {
            let mut t = toml_edit::Table::new();
            t.set_implicit(true);
            cur.insert(key, toml_edit::Item::Table(t));
        }
        cur = cur
            .get_mut(key)
            .and_then(|i| i.as_table_mut())
            .ok_or_else(|| format!("{key} is not a table"))?;
    }
    cur.insert(table[table.len() - 1], toml_edit::Item::Table(fresh));
    Ok(crate::codegen::toml_roundtrip(text, &doc))
}

/// The settings of the project in `dir`.
pub fn load(dir: &Path, language: &str) -> Result<InstallerSettings, String> {
    let loc = location(dir, language);
    match std::fs::read_to_string(&loc.file) {
        Ok(text) => parse(&text, loc.table),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(InstallerSettings::default()),
        Err(e) => Err(format!("{}: {e}", loc.file.display())),
    }
}

/// Saves `settings` in the project in `dir`; the file written.
pub fn save(dir: &Path, language: &str, settings: &InstallerSettings) -> Result<PathBuf, String> {
    let loc = location(dir, language);
    let text = match std::fs::read_to_string(&loc.file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("{}: {e}", loc.file.display())),
    };
    let mut new = with_settings(&text, loc.table, settings)?;
    if loc.table.is_empty() && !new.starts_with('#') {
        new = format!("# Final Forge's installer settings (Project > Deployment).\n{new}");
    }
    ccl::fsutil::write_atomic(&loc.file, new)
        .map_err(|e| format!("{}: {e}", loc.file.display()))?;
    Ok(loc.file)
}

// ---------------------------------------------------------------------------
// Resolved: the settings with the project's defaults in
// ---------------------------------------------------------------------------

/// The settings with every default filled in: what the generators use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub s: InstallerSettings,
    /// The package name (`ccl-todo`).
    pub name: String,
    /// The program's file name, no extension.
    pub exe: String,
    pub app_name: String,
    pub version: String,
    pub publisher: String,
    pub website: String,
    pub description: String,
    pub license: String,
    pub app_id: String,
    /// The Linux package name (`ccl-todo`).
    pub package: String,
    pub maintainer: String,
    pub install_dir: String,
    /// The installer's GUID (no braces).
    pub guid: String,
    pub deb_depends: Vec<String>,
    pub rpm_depends: Vec<String>,
    pub apk_depends: Vec<String>,
}

/// `my-app` → `My App`.
pub fn title_of(name: &str) -> String {
    name.split(['-', '_', ' '])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next().map_or_else(String::new, |f| {
                f.to_uppercase().collect::<String>() + c.as_str()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `^[0-9][0-9A-Za-z.+~_-]*$`: what every package format and file name takes.
pub fn valid_version(v: &str) -> bool {
    v.chars().next().is_some_and(|c| c.is_ascii_digit())
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || ".+~_-".contains(c))
}

/// `^[A-Za-z0-9_]+(\.[A-Za-z0-9_-]+)+$`: a reverse-DNS application id (it is a file name).
pub fn valid_app_id(id: &str) -> bool {
    let mut parts = id.split('.');
    let first_ok = parts
        .next()
        .is_some_and(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
    let rest: Vec<&str> = parts.collect();
    first_ok
        && !rest.is_empty()
        && rest.iter().all(|p| {
            !p.is_empty()
                && p.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        })
}

/// A name packages accept: lower case, `a-z0-9+-.`.
pub fn package_name(name: &str) -> String {
    let n: String = name
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "+-.".contains(c) {
                c
            } else {
                '-'
            }
        })
        .collect();
    n.trim_matches('-').to_string()
}

/// A stable GUID from `seed` (FNV-1a, twice): the same project always
/// gets the same installer identity.
pub fn guid_from(seed: &str) -> String {
    let h = |basis: u64| {
        seed.bytes().fold(basis, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        })
    };
    let (a, b) = (h(0xcbf2_9ce4_8422_2325), h(0x8422_2325_cbf2_9ce4));
    let x = format!("{a:016X}{b:016X}");
    format!(
        "{}-{}-4{}-A{}-{}",
        &x[0..8],
        &x[8..12],
        &x[13..16],
        &x[17..20],
        &x[20..32]
    )
}

/// The reverse-DNS id from a website (`https://example.com/todo` →
/// `com.example`), else `io.github.<package>`.
fn app_id_from(website: &str, package: &str) -> String {
    let ident: String = package
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let host = website
        .split("://")
        .nth(1)
        .unwrap_or("")
        .split(['/', ':'])
        .next()
        .unwrap_or("")
        .trim_start_matches("www.");
    if host.contains('.')
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    {
        let rev: Vec<&str> = host.split('.').rev().collect();
        format!("{}.{ident}", rev.join(".").replace('-', "_"))
    } else {
        format!("io.github.{ident}")
    }
}

/// Whether the `.apk`'s program is built inside the Alpine build
/// environment (a Rust project without a custom Linux build or an Alpine
/// Rust target): Alpine uses musl, so the glibc build of the other Linux
/// packages does not start there.
pub fn builds_in_alpine(language: &str, s: &InstallerSettings) -> bool {
    language == "rust"
        && s.build.linux.trim().is_empty()
        && s.linux.apk_rust_target.trim().is_empty()
}

/// The settings with the project's facts in for every empty value.
pub fn resolve(p: &ProjectInfo, s: &InstallerSettings) -> Resolved {
    let or = |a: &str, b: &str| {
        if a.trim().is_empty() {
            b.to_string()
        } else {
            a.trim().to_string()
        }
    };
    let name = p.name.clone();
    let exe = or(&s.executable, &name);
    let app_name = or(&s.app_name, &title_of(&name));
    let version = or(
        &s.version,
        if p.version.is_empty() {
            "0.1.0"
        } else {
            &p.version
        },
    );
    let publisher = or(
        &s.publisher,
        &if p.authors.is_empty() {
            app_name.clone()
        } else {
            p.authors.join(", ")
        },
    );
    let website = or(&s.website, &p.homepage);
    let description = or(
        &s.description,
        &if p.description.is_empty() {
            format!("{app_name}, made with Final Forge")
        } else {
            p.description.clone()
        },
    );
    let package = or(&package_name(&s.linux.package_name), &package_name(&name));
    let maintainer = {
        let m = or(&s.linux.maintainer, &publisher);
        // Debian and RPM want `Name <mail>`.
        if m.contains('<') {
            m
        } else {
            format!("{m} <{package}@localhost>")
        }
    };
    let gtk = p.uses_ccl && !s.linux.no_default_depends;
    let with = |base: &[&str], extra: &[String]| -> Vec<String> {
        let mut v: Vec<String> = if gtk {
            base.iter().map(|d| d.to_string()).collect()
        } else {
            Vec::new()
        };
        for d in extra {
            if !d.trim().is_empty() && !v.contains(d) {
                v.push(d.trim().to_string());
            }
        }
        v
    };
    Resolved {
        exe,
        install_dir: or(&s.install_dir, &format!("{{autopf}}\\{app_name}")),
        guid: or(
            s.windows.app_guid.trim_matches(['{', '}']),
            &guid_from(&format!("rust-studio:{name}")),
        ),
        app_id: or(&s.app_id, &app_id_from(&website, &package)),
        license: if p.license.is_empty() {
            "Proprietary".into()
        } else {
            p.license.clone()
        },
        deb_depends: with(&["libgtk-3-0"], &s.linux.depends.deb),
        rpm_depends: with(&["gtk3"], &s.linux.depends.rpm),
        apk_depends: {
            // The Alpine build links Rust's unwinder dynamically.
            let mut v = with(&["gtk+3.0"], &s.linux.depends.apk);
            if builds_in_alpine(&p.language, s)
                && !s.linux.no_default_depends
                && !v.iter().any(|d| d == "libgcc")
            {
                v.push("libgcc".into());
            }
            v
        },
        name,
        app_name,
        version,
        publisher,
        website,
        description,
        package,
        maintainer,
        s: s.clone(),
    }
}

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

/// A problem with the settings: which field (the dialog's tab and box
/// name it) and what is wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// `General`, `Files`, `Shortcuts`, `Associations`, `Windows`, `Linux`.
    pub tab: &'static str,
    pub field: &'static str,
    pub message: String,
    /// Stops every build (else only the targets it concerns).
    pub error: bool,
}

/// What is wrong with `s` for the project `p` (files are looked for in
/// the project folder).
pub fn validate(p: &ProjectInfo, s: &InstallerSettings) -> Vec<Problem> {
    let mut out = Vec::new();
    let prob = |tab: &'static str, field: &'static str, message: String| Problem {
        tab,
        field,
        message,
        error: true,
    };
    let r = resolve(p, s);
    if r.app_name.chars().any(|c| "\\/:*?\"<>|".contains(c)) {
        out.push(prob(
            "General",
            "Application name",
            format!(
                "\u{201c}{}\u{201d} has a character file names cannot have (\\ / : * ? \" < > |).",
                r.app_name
            ),
        ));
    } else if r
        .app_name
        .chars()
        .any(|c| c.is_control() || "$`%".contains(c))
    {
        out.push(prob(
            "General",
            "Application name",
            format!(
                "\u{201c}{}\u{201d} has a character installers cannot carry ($ ` % or a control character).",
                r.app_name
            ),
        ));
    }
    if !valid_version(&r.version) {
        out.push(prob(
            "General",
            "Version",
            format!(
                "\u{201c}{}\u{201d} is not a version (it must start with a digit and use only letters, digits and . + ~ _ -: 1.2.0).",
                r.version
            ),
        ));
    }
    if !r.website.is_empty()
        && !(r.website.starts_with("https://") || r.website.starts_with("http://"))
    {
        out.push(prob(
            "General",
            "Website",
            "The website must start with https:// or http://.".into(),
        ));
    }
    if r.exe.is_empty()
        || r.exe.starts_with(['-', '.'])
        || !r
            .exe
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._+-".contains(c))
    {
        out.push(prob(
            "General",
            "Executable",
            format!("\u{201c}{}\u{201d} is not a program file name.", r.exe),
        ));
    }
    if r.website
        .chars()
        .any(|c| c.is_whitespace() || c.is_control())
    {
        out.push(prob(
            "General",
            "Website",
            "The website has a space or a line break.".into(),
        ));
    }
    let one_line_fields: [(&'static str, &'static str, &str); 4] = [
        ("General", "Publisher", &r.publisher),
        ("General", "License", &r.license),
        ("Linux", "Maintainer", &r.maintainer),
        ("Linux", "Section", &s.linux.section),
    ];
    for (tab, field, value) in one_line_fields {
        if value.chars().any(char::is_control) {
            out.push(prob(
                tab,
                field,
                "This must be one line (no line break).".into(),
            ));
        }
    }
    if r.deb_depends
        .iter()
        .chain(&r.rpm_depends)
        .chain(&r.apk_depends)
        .any(|d| d.chars().any(char::is_control))
    {
        out.push(prob(
            "Linux",
            "Dependencies",
            "A dependency has a line break.".into(),
        ));
    }
    if !valid_app_id(&r.app_id) {
        out.push(prob(
            "Linux",
            "App ID",
            format!(
                "\u{201c}{}\u{201d} is not a reverse-DNS id (com.example.app: letters, digits, _ and - between dots).",
                r.app_id
            ),
        ));
    }
    if !r
        .package
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric())
    {
        out.push(prob(
            "Linux",
            "Package name",
            "Give a package name: the project name has no letters a package name can use.".into(),
        ));
    }
    for (field, path, ext) in [
        ("Icon (.ico)", &s.icon, "ico"),
        ("Icon (.png)", &s.icon_png, "png"),
        ("License file", &s.license_file, ""),
    ] {
        if path.is_empty() {
            continue;
        }
        let full = p.dir.join(path);
        if !full.is_file() {
            out.push(prob(
                "General",
                field,
                format!("{path} was not found in the project."),
            ));
        } else if !ext.is_empty()
            && !full
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(ext))
        {
            out.push(prob(
                "General",
                field,
                format!("{path} is not a .{ext} file."),
            ));
        }
    }
    for f in &s.files {
        if f.source.trim().is_empty() {
            out.push(prob(
                "Files",
                "Source",
                "An extra file has no source.".into(),
            ));
        } else if f.source.contains("..")
            || Path::new(&f.source).is_absolute()
            || f.dest.contains("..")
            || Path::new(&f.dest).is_absolute()
        {
            out.push(prob("Files", "Source", format!("{} \u{2192} {}: paths stay inside the project and the installation folder (no .. or drive).", f.source, f.dest)));
        } else if super::payload::expand_glob(&p.dir, &f.source)
            .map(|v| v.is_empty())
            .unwrap_or(true)
        {
            out.push(Problem {
                tab: "Files",
                field: "Source",
                message: format!("{} matches no file.", f.source),
                error: false,
            });
        }
    }
    let mut seen = Vec::new();
    for a in &s.associations {
        let ext = a.extension.trim();
        let good = ext.len() > 1
            && ext.starts_with('.')
            && ext[1..]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !good {
            out.push(Problem {
                tab: "Associations",
                field: "Extension",
                message: format!("\u{201c}{ext}\u{201d} is not a file extension (.todo)."),
                error: true,
            });
        } else if seen.contains(&ext.to_ascii_lowercase()) {
            out.push(Problem {
                tab: "Associations",
                field: "Extension",
                message: format!("{ext} is listed twice."),
                error: true,
            });
        }
        seen.push(ext.to_ascii_lowercase());
        if !a.mime_type.is_empty() && !a.mime_type.contains('/') {
            out.push(Problem {
                tab: "Associations",
                field: "MIME type",
                message: format!(
                    "\u{201c}{}\u{201d} is not a MIME type (application/x-todo).",
                    a.mime_type
                ),
                error: true,
            });
        }
    }
    if !s.windows.app_guid.is_empty() {
        let g = s.windows.app_guid.trim_matches(['{', '}']);
        let parts: Vec<usize> = g.split('-').map(str::len).collect();
        if parts != [8, 4, 4, 4, 12] || !g.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
            out.push(Problem {
                tab: "Windows",
                field: "App GUID",
                message: format!("{g} is not a GUID (8-4-4-4-12 hexadecimal digits)."),
                error: true,
            });
        }
    }
    for (field, cmd) in [
        ("Signing (Windows)", &s.signing.windows),
        ("Signing (Linux)", &s.signing.linux),
    ] {
        if !cmd.is_empty() && !cmd.contains("{file}") {
            out.push(Problem {
                tab: if field.contains("Linux") {
                    "Linux"
                } else {
                    "Windows"
                },
                field,
                message: "The signing command must have {file} where the file goes.".into(),
                error: true,
            });
        }
        let lower = cmd.to_ascii_lowercase();
        if ["/p ", "-p ", "--password", "/csp", "pass:"]
            .iter()
            .any(|k| lower.contains(k))
            && !cmd.contains('%')
            && !cmd.contains('$')
        {
            out.push(Problem { tab: if field.contains("Linux") { "Linux" } else { "Windows" }, field, message: "The signing command seems to hold a password: read it from an environment variable (%VAR% or $VAR) instead, settings are saved in the project.".into(), error: true });
        }
    }
    if !s.linux.package_name.is_empty()
        && package_name(&s.linux.package_name) != s.linux.package_name
    {
        out.push(Problem {
            tab: "Linux",
            field: "Package name",
            message: format!(
                "Package names are lower case letters, digits and + - . (\u{201c}{}\u{201d}).",
                package_name(&s.linux.package_name)
            ),
            error: true,
        });
    }
    for c in &s.linux.categories {
        if c.is_empty() || !c.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            out.push(Problem {
                tab: "Linux",
                field: "Categories",
                message: format!(
                    "\u{201c}{c}\u{201d} is not a menu category (Utility, Office, Development...)."
                ),
                error: true,
            });
        }
    }
    if s.targets.contains(&Target::Apk)
        && !builds_in_alpine(&p.language, s)
        && s.linux.apk_rust_target.trim().is_empty()
    {
        out.push(Problem { tab: "General", field: "Targets", message: "The .apk carries the same (glibc) program as the other Linux packages: it will not start on Alpine, which uses musl. Build it on Alpine (abuild with the APKBUILD), or give a build command that makes a musl program.".into(), error: false });
    }
    if s.targets.is_empty() {
        out.push(Problem {
            tab: "General",
            field: "Targets",
            message: "No output is chosen.".into(),
            error: false,
        });
    }
    out
}
