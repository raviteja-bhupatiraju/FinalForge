//! Where a file database is, at design time and at run time (Delphi
//! practice): the run-time location is a rule, not the development
//! machine's path.
//!
//! * `DatabaseLocation` (`FileLocation` on the file datasets) is a path
//!   with placeholders ([`expand`]): `$(AppDir)` (the program's folder),
//!   `$(AppData)` (the per-user data folder), `$(Documents)`, `$(Temp)`,
//!   `$(Env:NAME)`.  At run time it wins over `DatabaseName`; while
//!   designing, the development file (the connection definition's
//!   `DatabaseName`, then `DatabaseName`) is used.
//! * `LocationPrompt` (`lpNever`, `lpIfMissing`, `lpAlways`) asks the user
//!   for the file with an open dialog at run time, and remembers the choice
//!   in the program's configuration folder (`connections.ini`).
//! * `ActiveStoredUsage` (FireDAC's): when a streamed `Connected = True`
//!   (a dataset's `Active = True`) counts: `auDesignTime`, `auRunTime`.
#![cfg_attr(
    not(any(
        feature = "db-classes",
        all(feature = "db-sqlite", feature = "db-csv", feature = "db-parquet", feature = "db-postgres", feature = "db-mysql", feature = "db-odbc")
    )),
    // What only an engine's classes use goes unused in a program without
    // them (the linker drops it): that is the point of gating them.
    allow(dead_code, unused_macros, unused_imports)
)]

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use crate::app::App;
use crate::component::ComponentId;
use crate::types::EnumSet;

crate::ccl_enum! {
    /// When the user is asked where the database file is.
    #[derive(Default)]
    pub enum LocationPrompt {
        /// Never: the location rule (or `DatabaseName`) is used.
        #[default]
        Never => "lpNever",
        /// When the file the rule names does not exist.
        IfMissing => "lpIfMissing",
        /// Each run (the last choice is offered).
        Always => "lpAlways",
    }
}

crate::ccl_enum! {
    /// Where a streamed `Connected = True` (`Active = True`) counts.
    pub enum ActiveStoredUse {
        /// In the designer (live data).
        DesignTime => "auDesignTime",
        /// In the running program.
        RunTime => "auRunTime",
    }
}

/// `ActiveStoredUsage`.
pub type ActiveStoredUsage = EnumSet<ActiveStoredUse>;

/// Both, as before the property existed.
pub fn default_stored_usage() -> ActiveStoredUsage {
    ActiveStoredUsage::of(&[ActiveStoredUse::DesignTime, ActiveStoredUse::RunTime])
}

/// Whether a streamed `Connected = True` counts now (`designing` or not).
pub fn stored_active_counts(usage: ActiveStoredUsage, designing: bool) -> bool {
    usage.contains(if designing {
        ActiveStoredUse::DesignTime
    } else {
        ActiveStoredUse::RunTime
    })
}

// ---- placeholders -------------------------------------------------------------------

/// The per-user data folder: `%APPDATA%`, `~/Library/Application
/// Support`, `$XDG_DATA_HOME` or `~/.local/share`.
pub fn app_data_dir() -> PathBuf {
    let home = || std::env::var_os("HOME").map(PathBuf::from);
    #[cfg(windows)]
    let d = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let d = home().map(|h| h.join("Library").join("Application Support"));
    #[cfg(not(any(windows, target_os = "macos")))]
    let d = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| home().map(|h| h.join(".local").join("share")));
    let _ = home;
    d.unwrap_or_else(std::env::temp_dir)
}

/// The user's documents folder.
pub fn documents_dir() -> PathBuf {
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
    #[cfg(not(windows))]
    let home = std::env::var_os("HOME").map(PathBuf::from);
    home.map(|h| h.join("Documents"))
        .unwrap_or_else(std::env::temp_dir)
}

/// The program's folder.
pub fn app_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// `text` with its placeholders replaced: `$(AppDir)`, `$(AppData)`,
/// `$(Documents)`, `$(Temp)` (without case), `$(Env:NAME)`.  An unknown
/// placeholder or an unset variable is an error naming it.
pub fn expand(text: &str) -> Result<String, String> {
    if !text.contains("$(") {
        return Ok(text.to_string());
    }
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("$(") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 2..];
        let end = after
            .find(')')
            .ok_or_else(|| format!("'{text}': $( without its )"))?;
        let name = &after[..end];
        let value = match name.to_ascii_lowercase().as_str() {
            "appdir" => app_dir().to_string_lossy().into_owned(),
            "appdata" => app_data_dir().to_string_lossy().into_owned(),
            "documents" => documents_dir().to_string_lossy().into_owned(),
            "temp" => std::env::temp_dir()
                .to_string_lossy()
                .trim_end_matches(['/', '\\'])
                .to_string(),
            n if n.starts_with("env:") => {
                let var = name[4..].trim();
                std::env::var(var).map_err(|_| {
                    format!("$(Env:{var}): the environment variable {var} is not set")
                })?
            }
            _ => {
                return Err(format!(
                    "'{text}': unknown placeholder $({name}) (AppDir, AppData, Documents, Temp, Env:NAME)"
                ));
            }
        };
        out.push_str(&value);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    // A path built from parts: one kind of separator.
    Ok(normalize_separators(out, cfg!(windows)))
}

/// `path` with one kind of separator: backslashes on Windows, slashes
/// elsewhere (a rule written with `/` is valid everywhere).
fn normalize_separators(path: String, windows: bool) -> String {
    if windows {
        path.replace('/', "\\")
    } else {
        path.replace('\\', "/")
    }
}

// ---- a file database's location -----------------------------------------------------

/// A file database's run-time location (on the file connections and
/// datasets).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileLocation {
    /// `DatabaseLocation` / `FileLocation`: the rule (placeholders).
    pub location: String,
    /// `LocationPrompt`.
    pub prompt: LocationPrompt,
    /// The file the user chose (or remembered) this run.
    pub(crate) chosen: Option<String>,
    /// The user was asked and chose nothing.
    pub(crate) declined: bool,
}

impl FileLocation {
    /// The file chosen by the prompt this run, if any.
    pub fn chosen(&self) -> Option<&str> {
        self.chosen.as_deref()
    }
    /// Forgets this run's choice (the next connect asks again).
    pub fn reset(&mut self) {
        (self.chosen, self.declined) = (None, false);
    }
}

/// The file a file database opens:
/// * designing: the definition's `DatabaseName` (the development file),
///   then `DatabaseName`, then the location rule;
/// * running: the file chosen at the prompt, then the location rule (the
///   property, then the definition's), then `DatabaseName` (the property,
///   then the definition's).
///
/// A new file's folder under `$(AppData)` is made.  `what` names the
/// connection in errors.
pub fn database_file(
    what: &str,
    designing: bool,
    def: Option<&super::conndefs::ConnectionDef>,
    database_name: &str,
    loc: &FileLocation,
) -> Result<String, String> {
    use super::conndefs::value;
    if designing {
        let dev = value(def, "", "DatabaseName")?;
        if !dev.is_empty() {
            return Ok(dev);
        }
        let name = value(None, database_name, "DatabaseName")?;
        if !name.is_empty() {
            return Ok(name);
        }
        return value(def, &loc.location, "DatabaseLocation");
    }
    if let Some(c) = &loc.chosen {
        return Ok(c.clone());
    }
    if loc.declined {
        return Err(format!("{what}: no database file was chosen"));
    }
    let rule_text = if loc.location.trim().is_empty() {
        def.and_then(|d| d.get("DatabaseLocation"))
            .unwrap_or_default()
            .to_string()
    } else {
        loc.location.clone()
    };
    let rule = value(def, &loc.location, "DatabaseLocation").map_err(|e| format!("{what}: {e}"))?;
    if !rule.is_empty() {
        if rule_text.to_ascii_lowercase().contains("$(appdata)") {
            make_parent(&rule)?;
        }
        return Ok(rule);
    }
    value(def, database_name, "DatabaseName").map_err(|e| format!("{what}: {e}"))
}

/// The folder of `file`, made when missing.
fn make_parent(file: &str) -> Result<(), String> {
    match Path::new(file).parent() {
        Some(dir) if !dir.as_os_str().is_empty() && !dir.exists() => {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))
        }
        _ => Ok(()),
    }
}

// ---- the prompt -----------------------------------------------------------------------

thread_local! {
    /// Where choices are remembered (tests; `None`: the configuration
    /// folder's `connections.ini`).
    static REMEMBER_FILE: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    /// Connections with a prompt not answered yet this run.
    static PENDING: RefCell<Vec<ComponentId>> = const { RefCell::new(Vec::new()) };
}

/// Remembers the users' choices in `file` instead of the configuration
/// folder's `connections.ini` (`None`: that again).
pub fn set_remember_file(file: Option<PathBuf>) {
    REMEMBER_FILE.with(|f| *f.borrow_mut() = file);
}

fn remember_file() -> PathBuf {
    REMEMBER_FILE
        .with(|f| f.borrow().clone())
        .unwrap_or_else(|| {
            crate::extra::appstorage::get_app_config_dir(false).join("connections.ini")
        })
}

/// The file remembered for connection `key`.
pub fn remembered(key: &str) -> Option<String> {
    let ini = crate::extra::appstorage::IniFile::new(remember_file()).ok()?;
    Some(ini.read_string("Locations", key, "")).filter(|s| !s.trim().is_empty())
}

fn remember(key: &str, file: &str) {
    if let Ok(mut ini) = crate::extra::appstorage::IniFile::new(remember_file()) {
        ini.write_string("Locations", key, file);
        let _ = ini.update_file();
    }
}

/// Connection `id` asks for its file before it next opens.
pub(crate) fn register_prompt(id: ComponentId) {
    PENDING.with(|p| {
        let mut p = p.borrow_mut();
        if !p.contains(&id) {
            p.push(id);
        }
    });
}

/// Asks for the files of the connections waiting to (before a dataset
/// opens: the prompt needs the app).
pub(crate) fn run_pending(app: &mut App) {
    let ids: Vec<ComponentId> = PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()));
    for id in ids {
        if app.exists(id) {
            let _ = super::transaction::prepare_connection(app, id);
        }
    }
}

/// Runs `loc`'s prompt (at run time) for the database `key` names: `file`
/// is where the rule says it is.  The choice (or that there was none) is
/// kept in `loc` for this run, and remembered.
pub fn prompt(app: &mut App, key: &str, loc: &mut FileLocation, file: &str) {
    if loc.chosen.is_some() || loc.declined {
        return;
    }
    let exists = !file.trim().is_empty() && Path::new(file).exists();
    match loc.prompt {
        LocationPrompt::Never => return,
        LocationPrompt::IfMissing if exists => return,
        LocationPrompt::IfMissing => {
            if let Some(r) = remembered(key).filter(|r| Path::new(r).exists()) {
                loc.chosen = Some(r);
                return;
            }
        }
        LocationPrompt::Always => {}
    }
    let proposed = remembered(key).unwrap_or_else(|| file.to_string());
    let mut d = crate::dialogs::FileDialogBase {
        title: format!("Where is the database for {key}?"),
        filter: "Database files|*.db;*.sqlite;*.sqlite3;*.duckdb;*.csv;*.parquet|All files|*.*"
            .into(),
        file_name: proposed.clone(),
        initial_dir: Path::new(&proposed)
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
        ..Default::default()
    };
    if d.execute(app, false) && !d.file_name.trim().is_empty() {
        remember(key, d.file_name.trim());
        loc.chosen = Some(d.file_name.trim().to_string());
    } else {
        loc.declined = true;
    }
}

/// A file dataset's prompt before it opens (at run time).
pub(crate) fn prepare_file_data_set(
    app: &mut App,
    key: &str,
    designing: bool,
    file_name: &str,
    loc: &mut FileLocation,
) {
    if designing || loc.prompt == LocationPrompt::Never {
        return;
    }
    let file = database_file(key, false, None, file_name, loc).unwrap_or_default();
    prompt(app, key, loc, &file);
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_rule_has_one_kind_of_separator_on_each_platform() {
        assert_eq!(
            normalize_separators("C:\\Users\\X/demo/shop.db".into(), true),
            "C:\\Users\\X\\demo\\shop.db"
        );
        assert_eq!(
            normalize_separators("/home/x\\demo/shop.db".into(), false),
            "/home/x/demo/shop.db"
        );
        // A rule written with slashes expands to a path of the platform's kind.
        let p = expand("$(Temp)/demo/shop.db").unwrap();
        assert!(!p.contains(if cfg!(windows) { '/' } else { '\\' }), "{p}");
    }

    use super::*;

    /// `text` with the separators of this platform, as a rule expands to.
    fn sep(text: &str) -> String {
        normalize_separators(text.to_string(), cfg!(windows))
    }

    #[test]
    fn placeholders_expand_and_errors_name_them() {
        let app_dir = app_dir().to_string_lossy().into_owned();
        assert_eq!(
            expand("$(AppDir)/a.db").unwrap(),
            sep(&format!("{app_dir}/a.db"))
        );
        assert_eq!(
            expand("$(appdata)").unwrap(),
            app_data_dir().to_string_lossy()
        );
        assert!(
            expand("$(Documents)/x")
                .unwrap()
                .ends_with(&sep("Documents/x"))
        );
        assert_eq!(expand("plain.db").unwrap(), "plain.db");
        // SAFETY: a variable only this test reads.
        unsafe { std::env::set_var("CCL_LOCATION_TEST_DIR", "/srv/data") };
        assert_eq!(
            expand("$(Env:CCL_LOCATION_TEST_DIR)/shop.db").unwrap(),
            sep("/srv/data/shop.db")
        );
        assert!(
            expand("$(Env:CCL_LOCATION_TEST_UNSET)")
                .unwrap_err()
                .contains("CCL_LOCATION_TEST_UNSET is not set")
        );
        assert!(
            expand("$(Desktop)/a")
                .unwrap_err()
                .contains("unknown placeholder $(Desktop)")
        );
        assert!(expand("$(AppDir").unwrap_err().contains("without its )"));
    }

    #[test]
    fn the_file_follows_design_and_run_time() {
        use super::super::conndefs::ConnectionDef;
        let base = std::env::temp_dir().join(format!("ccl_location_{}", std::process::id()));
        // SAFETY: a variable only this test reads.
        unsafe { std::env::set_var("CCL_LOCATION_TEST_BASE", &base) };
        let def = ConnectionDef::new("Shop", "sqlite")
            .with("DatabaseName", "/dev/shop.db")
            .with(
                "DatabaseLocation",
                "$(Env:CCL_LOCATION_TEST_BASE)/run/shop.db",
            );
        let loc = FileLocation::default();
        // Designing: the development file.
        assert_eq!(
            database_file("Shop", true, Some(&def), "", &loc).unwrap(),
            "/dev/shop.db"
        );
        assert_eq!(
            database_file("Shop", true, None, "mine.db", &loc).unwrap(),
            "mine.db"
        );
        // Running: the rule, the property's over the definition's.
        let run = database_file("Shop", false, Some(&def), "mine.db", &loc).unwrap();
        assert!(run.ends_with(&sep("run/shop.db")), "{run}");
        let own = FileLocation {
            location: "$(Env:CCL_LOCATION_TEST_BASE)/own.db".into(),
            ..Default::default()
        };
        assert!(
            database_file("Shop", false, Some(&def), "", &own)
                .unwrap()
                .ends_with("own.db")
        );
        // No rule: DatabaseName.
        assert_eq!(
            database_file("Shop", false, None, "mine.db", &loc).unwrap(),
            "mine.db"
        );
        // A choice wins; declining is an error naming the connection.
        let chosen = FileLocation {
            chosen: Some("/picked.db".into()),
            ..own.clone()
        };
        assert_eq!(
            database_file("Shop", false, Some(&def), "", &chosen).unwrap(),
            "/picked.db"
        );
        let declined = FileLocation {
            declined: true,
            ..Default::default()
        };
        assert!(
            database_file("Shop", false, None, "", &declined)
                .unwrap_err()
                .contains("Shop: no database file was chosen")
        );
        // $(AppData) folders are made (here: the rule names Env, not AppData).
        assert!(!base.join("run").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn stored_usage() {
        let design_only = ActiveStoredUsage::of(&[ActiveStoredUse::DesignTime]);
        assert!(
            stored_active_counts(design_only, true) && !stored_active_counts(design_only, false)
        );
        assert!(stored_active_counts(default_stored_usage(), false));
    }
}
