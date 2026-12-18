//! Deployment: the installer builder behind Project > Deployment.
//!
//! From one set of settings, kept in the project ([`settings`]), it makes:
//!
//! * on Windows a setup program (an Inno Setup script compiled with
//!   `ISCC.exe`), optionally a Windows Installer package (WiX v4), and
//!   always a portable `.zip`;
//! * on Linux, or from Windows through WSL, a `.deb`, an `.rpm`, an
//!   AppImage and an Alpine `.apk`, the program built inside Linux.
//!
//! [`generate`] writes the tools' input files (pure text, tested as
//! such), [`packages`] writes the archives Final Forge makes itself,
//! [`tools`] finds the tools, and [`build`] plans and runs the steps
//! through a [`build::Runner`], so the tests run the whole build with a
//! stand-in.

pub mod build;
pub mod generate;
pub mod packages;
pub mod payload;
pub mod settings;
pub mod tools;

pub use build::{Environment, Host, Method, Outcome, Plan, Request};
pub use settings::{InstallerSettings, ProjectInfo, Target};

/// The file name of a path that may be a Windows one (`C:\p\app.exe`):
/// after the last `\` or `/`, on any host.  The Windows installers'
/// inputs name Windows paths, also when they are written on Linux.
pub fn file_name_any(p: &std::path::Path) -> Option<String> {
    let s = p.to_string_lossy();
    let name = s.rsplit(['\\', '/']).next().unwrap_or_default();
    (!name.is_empty()).then(|| name.to_string())
}

/// A one-line summary of what can be made here, per target (the
/// assistant's `installer_status` and the dialog's notes).
pub fn status_lines(
    project: &ProjectInfo,
    settings: &InstallerSettings,
    env: &Environment,
) -> Vec<String> {
    Target::ALL
        .iter()
        .map(|t| {
            let how = match build::method(*t, env, &project.language, settings) {
                Method::Tool => "ready (system tool)".to_string(),
                Method::Builtin => "ready (built in)".to_string(),
                Method::Missing { tool, hint } => format!("needs {tool}: {hint}"),
                Method::Unsupported(why) => format!("not here: {why}"),
            };
            let chosen = if settings.targets.contains(t) {
                "[x]"
            } else {
                "[ ]"
            };
            format!("{chosen} {} ({}): {how}", t.label(), t.key())
        })
        .collect()
}
