//! The product's name, in one place.  `brand.toml` (repository root) holds the
//! same values for the installer and the help generator; the test below keeps
//! the two in step.  User-visible text says `NAME`, never a literal.

pub const NAME: &str = "Final Forge";
pub const SHORT_NAME: &str = "Forge";
pub const TAGLINE: &str = "The IDE is dead. Long live the IDE.";
pub const DESCRIPTION: &str = "The IDE for native code, built for people and their agents.";
/// The author, as the splash screen names them.
pub const AUTHOR: &str = "Ravi Teja Bhupatiraju";

pub const EXE_STEM: &str = "final-forge";
pub const INSTALL_DIR: &str = "FinalForge";

/// The folder under `%APPDATA%` / `%LOCALAPPDATA%`.
pub const DATA_DIR: &str = "Final Forge";
/// The folder under `~/.config` / `~/.cache`.
pub const UNIX_DIR: &str = "final-forge";
pub const LEGACY_DATA_DIR: &str = "Rust Studio";
pub const LEGACY_UNIX_DIR: &str = "rust-studio";

pub const ENV_PREFIX: &str = "FINAL_FORGE_";
pub const LEGACY_ENV_PREFIX: &str = "RUST_STUDIO_";

/// REL-12: what was built, for About and `--version`: the commit (plus `-dirty`) and the UTC date
/// of a release build (`FINAL_FORGE_BUILD_ID` overrides it), `dev` for any other build, `unknown` without Git.
pub const BUILD_ID: &str = env!("FINAL_FORGE_BUILD_ID");
pub const MCP_SERVER_NAME: &str = "final-forge";
pub const LEGACY_MCP_SERVER_NAME: &str = "rust-studio";

/// The name and tagline as the About box and the Start page show them.
pub fn title_line() -> String {
    format!("{NAME}. {TAGLINE}")
}

// ---- the old name: environment variables and user data -----------------------------------

use std::path::{Path, PathBuf};
use std::sync::Mutex;

static NOTES: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn note(text: String) {
    if let Ok(mut n) = NOTES.lock() {
        n.push(text);
    }
}

/// Adds a one-time note for Messages (shown once at start-up; see [`take_startup_notes`]).
pub fn add_startup_note(text: String) {
    note(text);
}

/// One-time notes for Messages (an old variable in use, settings copied); returns them once.
pub fn take_startup_notes() -> Vec<String> {
    NOTES
        .lock()
        .map(|mut n| std::mem::take(&mut *n))
        .unwrap_or_default()
}

/// `RUST_STUDIO_X` -> `FINAL_FORGE_X`; `None` for any other name.
pub fn legacy_env_to_new(name: &str) -> Option<String> {
    name.strip_prefix(LEGACY_ENV_PREFIX)
        .map(|rest| format!("{ENV_PREFIX}{rest}"))
}

/// Makes each old `RUST_STUDIO_X` variable that is set answer to `FINAL_FORGE_X` (the new one
/// wins when both are set) and leaves a note.  Call first thing in `main`, before any thread
/// starts: it changes the process environment.
pub fn adopt_legacy_env() {
    let old: Vec<(String, std::ffi::OsString)> = std::env::vars_os()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v)))
        .filter(|(k, _)| legacy_env_to_new(k).is_some())
        .collect();
    for (k, v) in old {
        let Some(new) = legacy_env_to_new(&k) else {
            continue;
        };
        if std::env::var_os(&new).is_none() {
            // SAFETY: called at the start of main, while the process is single-threaded.
            unsafe { std::env::set_var(&new, v) };
        }
        note(format!(
            "The environment variable {k} is deprecated; use {new}."
        ));
    }
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let (src, dst) = (e.path(), to.join(e.file_name()));
        // A link is followed: a link to a file is copied as a file, a link to a
        // folder (or one that leads nowhere) is skipped.
        let meta = match std::fs::symlink_metadata(&src) {
            Ok(m) if m.file_type().is_symlink() => match std::fs::metadata(&src) {
                Ok(m) => m,
                Err(_) => continue,
            },
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        if meta.is_dir() {
            if e.file_type()?.is_symlink() {
                continue;
            }
            copy_tree(&src, &dst)?;
        } else {
            match std::fs::copy(&src, &dst) {
                Ok(_) => {}
                // A file that vanished during the copy.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
        }
    }
    Ok(())
}

/// Copies each old folder to its new place when the old one exists and the new one does not.
/// The copy is made in a staging folder next to the new one and renamed when complete, so a
/// failed copy leaves no half-filled folder and the next start tries again.  Never moves or
/// deletes the old folder.  Returns the notes.
pub fn migrate_dirs(pairs: &[(PathBuf, PathBuf)]) -> Vec<String> {
    let mut out = Vec::new();
    for (old, new) in pairs {
        if !old.is_dir() || new.exists() {
            continue;
        }
        let Some(file_name) = new.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        // Left over from a start that crashed.
        remove_stale_staging(new, &file_name);
        let staging = new.with_file_name(format!("{file_name}.migrating-{}", std::process::id()));
        let copied = copy_tree(old, &staging).and_then(|()| std::fs::rename(&staging, new));
        match copied {
            Ok(()) => out.push(format!(
                "Copied your {} settings from {} to {}. The old folder is untouched.",
                NAME,
                old.display(),
                new.display()
            )),
            Err(e) => {
                let _ = std::fs::remove_dir_all(&staging);
                // A second instance made the new folder meanwhile: nothing to say.
                if new.exists() {
                    continue;
                }
                out.push(format!(
                    "Could not copy {} to {}: {e}. {} starts with default settings.",
                    old.display(),
                    new.display(),
                    NAME
                ));
            }
        }
    }
    out
}

fn remove_stale_staging(new: &Path, file_name: &str) {
    let Some(parent) = new.parent() else { return };
    let prefix = format!("{file_name}.migrating-");
    let Ok(rd) = std::fs::read_dir(parent) else {
        return;
    };
    for e in rd.flatten() {
        if e.file_name().to_string_lossy().starts_with(&prefix) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// The first start under the new name: the old settings, themes, recent projects, AI and MCP
/// configuration and keymaps are copied to the new folders: `%APPDATA%\Rust Studio` and
/// `%APPDATA%\rust-studio` on Windows, `$XDG_CONFIG_HOME|~/.config/rust-studio` elsewhere (REL-14).
/// Caches, packages' build output and crash reports of the old name (`%LOCALAPPDATA%`, `~/.cache`,
/// `~/.local/state`) are not copied: they are rebuilt, and can be gigabytes.  Call first thing in `main`.
pub fn migrate_user_data() {
    let mut pairs = Vec::new();
    #[cfg(windows)]
    {
        // CCL keeps settings in a folder named like the executable; the IDE's own files use the product name.
        if let Some(base) = std::env::var_os("APPDATA").map(PathBuf::from) {
            pairs.push((base.join(LEGACY_DATA_DIR), base.join(DATA_DIR)));
            pairs.push((base.join(LEGACY_UNIX_DIR), base.join(UNIX_DIR)));
        }
    }
    #[cfg(not(windows))]
    {
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            let config = std::env::var_os("XDG_CONFIG_HOME")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".config"));
            pairs.push((config.join(LEGACY_UNIX_DIR), config.join(UNIX_DIR)));
        }
    }
    for n in migrate_dirs(&pairs) {
        note(n);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_copies_once_and_never_deletes() {
        let root = std::env::temp_dir().join(format!("ff-brand-migrate-{}", std::process::id()));
        let (old, new) = (root.join("Rust Studio"), root.join("Final Forge"));
        std::fs::create_dir_all(old.join("themes")).unwrap();
        std::fs::write(old.join("settings.ini"), "a=1").unwrap();
        std::fs::write(old.join("themes").join("dark.json"), "{}").unwrap();
        let pairs = [(old.clone(), new.clone())];
        assert_eq!(migrate_dirs(&pairs).len(), 1);
        assert_eq!(
            std::fs::read_to_string(new.join("settings.ini")).unwrap(),
            "a=1"
        );
        assert!(new.join("themes").join("dark.json").is_file());
        assert!(
            old.join("settings.ini").is_file(),
            "the old folder is never deleted"
        );
        // A second start copies nothing, and does not overwrite what the user changed since.
        std::fs::write(new.join("settings.ini"), "a=2").unwrap();
        assert!(migrate_dirs(&pairs).is_empty());
        assert_eq!(
            std::fs::read_to_string(new.join("settings.ini")).unwrap(),
            "a=2"
        );
        // No old folder: nothing happens.
        assert!(migrate_dirs(&[(root.join("none"), root.join("also-none"))]).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// DESIGN-09: a link to a folder is skipped, not a failure.
    #[cfg(unix)]
    #[test]
    fn migration_skips_directory_links() {
        let root = std::env::temp_dir().join(format!("ff-brand-link-{}", std::process::id()));
        let (old, new) = (root.join("Rust Studio"), root.join("Final Forge"));
        std::fs::create_dir_all(old.join("sub")).unwrap();
        std::fs::write(old.join("settings.ini"), "a=1").unwrap();
        std::os::unix::fs::symlink(&root, old.join("sub").join("loop")).unwrap();
        let notes = migrate_dirs(&[(old, new.clone())]);
        assert!(notes[0].starts_with("Copied"), "{notes:?}");
        assert!(new.join("settings.ini").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// DESIGN-09: a failed copy leaves no new folder, so the next start retries.
    #[cfg(unix)]
    #[test]
    fn a_failed_copy_leaves_no_new_folder() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("ff-brand-fail-{}", std::process::id()));
        let (old, new) = (root.join("Rust Studio"), root.join("Final Forge"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("a.ini"), "a=1").unwrap();
        let locked = old.join("b.ini");
        std::fs::write(&locked, "b=1").unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::read(&locked).is_err() {
            let notes = migrate_dirs(&[(old.clone(), new.clone())]);
            assert!(notes[0].starts_with("Could not copy"), "{notes:?}");
            assert!(!new.exists());
            // The next start copies it.
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert!(migrate_dirs(&[(old, new.clone())])[0].starts_with("Copied"));
            assert!(new.join("b.ini").is_file());
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    fn toml_value(text: &str, key: &str) -> String {
        text.lines()
            .filter_map(|l| l.split_once('='))
            .find(|(k, _)| k.trim() == key)
            .map(|(_, v)| v.trim().trim_matches('"').to_string())
            .unwrap_or_else(|| panic!("brand.toml has no `{key}`"))
    }

    #[test]
    fn brand_toml_matches_constants() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../brand.toml");
        let text = std::fs::read_to_string(path).expect("brand.toml at the repository root");
        let pairs = [
            ("name", NAME),
            ("short_name", SHORT_NAME),
            ("tagline", TAGLINE),
            ("description", DESCRIPTION),
            ("author", AUTHOR),
            ("exe_stem", EXE_STEM),
            ("install_dir", INSTALL_DIR),
            ("data_dir", DATA_DIR),
            ("unix_dir", UNIX_DIR),
            ("legacy_data_dir", LEGACY_DATA_DIR),
            ("legacy_unix_dir", LEGACY_UNIX_DIR),
            ("env_prefix", ENV_PREFIX),
            ("legacy_env_prefix", LEGACY_ENV_PREFIX),
            ("mcp_server_name", MCP_SERVER_NAME),
            ("legacy_mcp_server_name", LEGACY_MCP_SERVER_NAME),
        ];
        for (key, want) in pairs {
            assert_eq!(
                toml_value(&text, key),
                want,
                "brand.toml `{key}` differs from brand.rs"
            );
        }
    }

    #[test]
    fn install_dir_has_no_spaces() {
        assert!(!INSTALL_DIR.contains(' ') && !EXE_STEM.contains(' '));
    }
}
