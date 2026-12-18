//! Connection definitions (FireDAC's `ConnectionDefs`): a connection named
//! once, by engine and parameters, that connection components refer to by
//! `ConnectionDefName` instead of carrying a machine's paths and hosts.
//!
//! A definitions file is TOML, a table per definition:
//!
//! ```toml
//! [Shop]
//! engine = "sqlite"
//! DatabaseLocation = "$(AppData)\\Shop\\shop.db"
//!
//! [Orders]
//! engine = "postgres"
//! HostName = "$(Env:ORDERS_HOST)"
//! DatabaseName = "orders"
//! UserName = "app"
//! PasswordEnv = "ORDERS_PASSWORD"
//! ```
//!
//! Values may hold the placeholders of [`super::location::expand`].  At
//! run time a program reads `connections.toml` beside it, then the one in
//! its configuration folder (`%APPDATA%\<App>`, `~/.config/<App>`); a
//! later file's keys win.  At design time the IDE supplies its own
//! definitions ([`set_design_definitions`]: the development database),
//! which win over the files.  A connection's explicitly set properties win
//! over its definition (Delphi's rule).
//!
//! `Pooled = true` (with `PoolMaximumItems`, `PoolCleanupTimeout`,
//! `PoolExpireTimeout` and `PoolWaitTimeout`) makes every connection that
//! names the definition share one pool of engine connections (`db-pool`,
//! see [`super::pool`]); a limit set on the component wins over the
//! definition's.
//!
//! The parser reads the subset of TOML these files need (tables, strings,
//! numbers, booleans, comments), so `db` brings no TOML dependency.
#![cfg_attr(
    not(any(
        feature = "db-classes",
        all(feature = "db-sqlite", feature = "db-csv", feature = "db-parquet", feature = "db-postgres", feature = "db-mysql", feature = "db-odbc")
    )),
    // What only an engine's classes use goes unused in a program without
    // them (the linker drops it): that is the point of gating them.
    allow(dead_code, unused_macros, unused_imports)
)]

use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// A named connection definition.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConnectionDef {
    pub name: String,
    /// `sqlite`, `duckdb`, `postgres`, `mysql`, `odbc` (empty: any).
    pub engine: String,
    /// The parameters, as written (`DatabaseName`, `HostName`, ...).
    pub params: Vec<(String, String)>,
}

/// A key compared without case and `_` (`User_Name` is `UserName`).
fn norm(k: &str) -> String {
    k.chars()
        .filter(|c| *c != '_' && *c != ' ')
        .flat_map(char::to_lowercase)
        .collect()
}

/// The other names a parameter is known by (FireDAC's and the properties').
fn aliases(key: &str) -> &'static [&'static str] {
    match norm(key).as_str() {
        "databasename" | "database" => &["DatabaseName", "Database"],
        "databaselocation" | "location" => &["DatabaseLocation", "Location"],
        "hostname" | "server" | "host" => &["HostName", "Server", "Host"],
        "username" | "user" => &["UserName", "User_Name", "User"],
        "datasourcename" | "dsn" => &["DataSourceName", "DSN"],
        _ => &[],
    }
}

impl ConnectionDef {
    pub fn new(name: impl Into<String>, engine: impl Into<String>) -> Self {
        ConnectionDef {
            name: name.into(),
            engine: engine.into(),
            params: Vec::new(),
        }
    }
    /// With parameter `key = value` (replacing one already there).
    pub fn with(mut self, key: &str, value: impl Into<String>) -> Self {
        self.set(key, value);
        self
    }
    /// Parameter `key` (any of its names, without case), as written.
    pub fn get(&self, key: &str) -> Option<&str> {
        let names: Vec<String> = std::iter::once(norm(key))
            .chain(aliases(key).iter().map(|a| norm(a)))
            .collect();
        self.params
            .iter()
            .rev()
            .find(|(k, _)| names.contains(&norm(k)))
            .map(|(_, v)| v.as_str())
    }
    pub fn set(&mut self, key: &str, value: impl Into<String>) {
        let value = value.into();
        match self.params.iter_mut().find(|(k, _)| norm(k) == norm(key)) {
            Some(p) => p.1 = value,
            None => self.params.push((key.to_string(), value)),
        }
    }
    /// The engine as a connection names it (`postgresql` is `postgres`).
    pub fn engine_id(&self) -> String {
        match self.engine.trim().to_ascii_lowercase().as_str() {
            "postgresql" | "pg" | "pgsql" => "postgres".into(),
            "mariadb" => "mysql".into(),
            e => e.to_string(),
        }
    }
    /// `other`'s parameters over these (a later file's definition).
    fn merge(&mut self, other: &ConnectionDef) {
        if !other.engine.trim().is_empty() {
            self.engine = other.engine.clone();
        }
        for (k, v) in &other.params {
            self.set(k, v.clone());
        }
    }
}

// ---- the file format ------------------------------------------------------------

/// The definitions of a `connections.toml` text; an error names its line.
pub fn parse(text: &str) -> Result<Vec<ConnectionDef>, String> {
    let mut defs: Vec<ConnectionDef> = Vec::new();
    for (n, raw) in text.lines().enumerate() {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        let at = |msg: &str| format!("line {}: {msg}: {}", n + 1, raw.trim());
        if let Some(rest) = line.strip_prefix('[') {
            let name = rest
                .strip_suffix(']')
                .ok_or_else(|| at("a table header needs its ]"))?
                .trim();
            let name = unquote(name).map_err(|e| at(&e))?;
            if name.is_empty() {
                return Err(at("a definition needs a name"));
            }
            defs.push(ConnectionDef::new(name, ""));
            continue;
        }
        let (k, v) = line
            .split_once('=')
            .ok_or_else(|| at("expected key = value"))?;
        let key = unquote(k.trim()).map_err(|e| at(&e))?;
        let value = value_of(v.trim()).map_err(|e| at(&e))?;
        let def = defs
            .last_mut()
            .ok_or_else(|| at("a key before any [definition]"))?;
        if norm(&key) == "engine" || norm(&key) == "driverid" {
            def.engine = value;
        } else {
            def.set(&key, value);
        }
    }
    Ok(defs)
}

/// `line` without a `#` comment (outside strings).
fn strip_comment(line: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (i, c) in line.char_indices() {
        match (quote, c) {
            (Some('"'), '\\') if !escaped => {
                escaped = true;
                continue;
            }
            (Some(q), c) if c == q && !escaped => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, '#') => return &line[..i],
            _ => {}
        }
        escaped = false;
    }
    line
}

/// A key or table name: bare, `"quoted"` or `'literal'`.
fn unquote(s: &str) -> Result<String, String> {
    if s.starts_with('"') || s.starts_with('\'') {
        value_of(s)
    } else {
        Ok(s.to_string())
    }
}

/// A value: a basic string (with `\` escapes), a literal string, a number
/// or a boolean (kept as text).
fn value_of(s: &str) -> Result<String, String> {
    if let Some(body) = s.strip_prefix('\'') {
        return body
            .strip_suffix('\'')
            .map(str::to_string)
            .ok_or_else(|| "a string needs its closing '".into());
    }
    if let Some(body) = s.strip_prefix('"') {
        let body = body
            .strip_suffix('"')
            .ok_or("a string needs its closing \"")?;
        let mut out = String::new();
        let mut chars = body.chars();
        while let Some(c) = chars.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some('"') => out.push('"'),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(c) => {
                    return Err(format!("unknown escape \\{c} (write \\\\ for a backslash)"));
                }
                None => return Err("a string ends with a lone \\".into()),
            }
        }
        return Ok(out);
    }
    if s == "true" || s == "false" || s.parse::<f64>().is_ok() {
        return Ok(s.to_string());
    }
    Err("a value is a \"string\", a number or true/false".into())
}

/// The TOML text of `defs` ([`parse`] reads it back).
pub fn to_toml(defs: &[ConnectionDef]) -> String {
    let q = |s: &str| {
        format!(
            "\"{}\"",
            s.replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('\n', "\\n")
                .replace('\t', "\\t")
        )
    };
    let bare = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    };
    let mut out = String::new();
    for d in defs {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&format!(
            "[{}]\n",
            if bare(&d.name) {
                d.name.clone()
            } else {
                q(&d.name)
            }
        ));
        if !d.engine.is_empty() {
            out.push_str(&format!("engine = {}\n", q(&d.engine)));
        }
        for (k, v) in &d.params {
            out.push_str(&format!(
                "{} = {}\n",
                if bare(k) { k.clone() } else { q(k) },
                q(v)
            ));
        }
    }
    out
}

/// The definitions of file `path` (a missing file has none).
pub fn load_file(path: &Path) -> Result<Vec<ConnectionDef>, String> {
    match std::fs::read_to_string(path) {
        Ok(t) => parse(&t).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Writes `defs` to `path` (its folder made).
pub fn save_file(path: &Path, defs: &[ConnectionDef]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    crate::fsutil::write_atomic(path, to_toml(defs)).map_err(|e| format!("{}: {e}", path.display()))
}

/// `defs` merged: a later definition of the same name (without case)
/// overrides the earlier one's keys.
pub fn merge(lists: &[Vec<ConnectionDef>]) -> Vec<ConnectionDef> {
    let mut out: Vec<ConnectionDef> = Vec::new();
    for list in lists {
        for d in list {
            match out
                .iter_mut()
                .find(|o| o.name.eq_ignore_ascii_case(&d.name))
            {
                Some(o) => o.merge(d),
                None => out.push(d.clone()),
            }
        }
    }
    out
}

// ---- the definitions in effect ------------------------------------------------------

struct Registry {
    /// The files read at run time (`None`: the usual two).
    files: Option<Vec<PathBuf>>,
    /// The files' definitions, read on first use.
    loaded: Option<Result<Vec<ConnectionDef>, String>>,
    /// The IDE's (design time).
    design: Vec<ConnectionDef>,
    /// The program's own, added in code ([`add_definition`]).
    added: Vec<ConnectionDef>,
}

static REGISTRY: Mutex<Registry> = Mutex::new(Registry {
    files: None,
    loaded: None,
    design: Vec::new(),
    added: Vec::new(),
});

fn registry() -> std::sync::MutexGuard<'static, Registry> {
    REGISTRY.lock().unwrap_or_else(|e| e.into_inner())
}

/// The files a program reads its definitions from, in order: beside the
/// executable, then its configuration folder.
pub fn definition_files() -> Vec<PathBuf> {
    if let Some(f) = registry().files.clone() {
        return f;
    }
    let mut v = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
    {
        v.push(dir.join("connections.toml"));
    }
    v.push(crate::extra::appstorage::get_app_config_dir(false).join("connections.toml"));
    v
}

/// Reads the definitions from `files` instead of the usual ones (`None`:
/// those again); they are read again on next use.
pub fn set_definition_files(files: Option<Vec<PathBuf>>) {
    let mut r = registry();
    r.files = files;
    r.loaded = None;
}

/// Reads the definition files again on next use (they changed).
pub fn reload_definitions() {
    registry().loaded = None;
}

/// The IDE's definitions, used while designing (over the files'): the
/// development databases.
pub fn set_design_definitions(defs: Vec<ConnectionDef>) {
    registry().design = defs;
}

/// A definition of the program's own (over the files'), as FireDAC's
/// `FDManager.AddConnectionDef`.
pub fn add_definition(def: ConnectionDef) {
    let mut r = registry();
    r.added.retain(|d| !d.name.eq_ignore_ascii_case(&def.name));
    r.added.push(def);
}

/// The definitions in effect: the files', the program's own over them,
/// and, while `designing`, the IDE's over all.  A file that cannot be read
/// is an error.
pub fn definitions(designing: bool) -> Result<Vec<ConnectionDef>, String> {
    let files = definition_files();
    let mut r = registry();
    if r.loaded.is_none() {
        let mut lists = Vec::new();
        let mut err = None;
        for f in &files {
            match load_file(f) {
                Ok(l) => lists.push(l),
                Err(e) => err = Some(e),
            }
        }
        r.loaded = Some(match err {
            Some(e) => Err(e),
            None => Ok(merge(&lists)),
        });
    }
    let base = r.loaded.clone().unwrap_or_else(|| Ok(Vec::new()))?;
    let mut lists = vec![base, r.added.clone()];
    if designing {
        lists.push(r.design.clone());
    }
    Ok(merge(&lists))
}

/// Definition `name` (`None` for an empty name); an error when it is not
/// defined anywhere.
pub fn definition(name: &str, designing: bool) -> Result<Option<ConnectionDef>, String> {
    let name = name.trim();
    if name.is_empty() {
        return Ok(None);
    }
    let all = definitions(designing)?;
    match all.into_iter().find(|d| d.name.eq_ignore_ascii_case(name)) {
        Some(d) => Ok(Some(d)),
        None => {
            let looked: Vec<String> = definition_files()
                .iter()
                .map(|p| p.display().to_string())
                .collect();
            Err(format!(
                "ConnectionDefName '{name}': no such connection definition (looked in {}{})",
                looked.join(", "),
                if designing { " and the IDE's" } else { "" }
            ))
        }
    }
}

/// The value of a connection's parameter: `explicit` when set (Delphi's
/// rule: a set property wins), else definition `def`'s `key`; either with
/// its placeholders expanded.  An error names the definition and the
/// placeholder.
pub fn value(def: Option<&ConnectionDef>, explicit: &str, key: &str) -> Result<String, String> {
    let explicit = explicit.trim();
    if !explicit.is_empty() {
        return super::location::expand(explicit);
    }
    match def.and_then(|d| d.get(key).map(|v| (d, v))) {
        Some((d, v)) => super::location::expand(v.trim())
            .map_err(|e| format!("connection definition '{}', {key}: {e}", d.name)),
        None => Ok(String::new()),
    }
}

/// The definition a connection names, checked against its `engine`.
pub(crate) fn of_connection(
    core: &super::transaction::ConnectionCore,
    engine: &str,
) -> Result<Option<ConnectionDef>, String> {
    let Some(def) = definition(&core.connection_def_name, core.base.is_designing())? else {
        return Ok(None);
    };
    let want = def.engine_id();
    if !want.is_empty() && want != engine {
        return Err(format!(
            "ConnectionDefName '{}' is a {} definition, not {engine}",
            def.name, def.engine
        ));
    }
    Ok(Some(def))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn definitions_parse_merge_and_write_back() {
        let text = r#"
# The shop's database.
[Shop]
engine = "sqlite"
DatabaseLocation = "$(AppData)\\Shop\\shop.db"  # per user
Port = 5432

["Orders DB"]
engine = 'postgresql'
Server = '$(Env:ORDERS_HOST)'
User_Name = "app"
"#;
        let defs = parse(text).unwrap();
        assert_eq!(defs.len(), 2);
        assert_eq!(
            defs[0].get("databaselocation"),
            Some(r"$(AppData)\Shop\shop.db")
        );
        assert_eq!(defs[0].get("Port"), Some("5432"));
        assert_eq!(defs[1].name, "Orders DB");
        assert_eq!(defs[1].engine_id(), "postgres");
        // FireDAC's names are the properties'.
        assert_eq!(defs[1].get("HostName"), Some("$(Env:ORDERS_HOST)"));
        assert_eq!(defs[1].get("UserName"), Some("app"));
        assert_eq!(parse(&to_toml(&defs)).unwrap(), defs);
        // Errors name the line.
        assert!(parse("[A]\nkey value").unwrap_err().starts_with("line 2:"));
        assert!(
            parse("key = \"x\"")
                .unwrap_err()
                .contains("before any [definition]")
        );
        assert!(
            parse("[A]\nx = \"a\\q\"")
                .unwrap_err()
                .contains("unknown escape")
        );
        // A later file's keys win; the rest are kept.
        let user =
            parse("[shop]\nDatabaseLocation = \"/data/shop.db\"\n[Other]\nengine = \"duckdb\"")
                .unwrap();
        let m = merge(&[defs, user]);
        assert_eq!(m.len(), 3);
        assert_eq!(
            (
                m[0].get("DatabaseLocation"),
                m[0].get("Port"),
                m[0].engine.as_str()
            ),
            (Some("/data/shop.db"), Some("5432"), "sqlite")
        );
    }

    #[test]
    fn values_follow_delphis_rule_and_name_what_failed() {
        let def = ConnectionDef::new("Shop", "sqlite")
            .with("DatabaseName", "/dev/shop.db")
            .with("HostName", "$(Env:CCL_TEST_NO_SUCH_VAR)");
        assert_eq!(
            value(Some(&def), "", "DatabaseName").unwrap(),
            "/dev/shop.db"
        );
        assert_eq!(
            value(Some(&def), "mine.db", "DatabaseName").unwrap(),
            "mine.db",
            "a set property wins"
        );
        assert_eq!(value(None, "", "DatabaseName").unwrap(), "");
        let e = value(Some(&def), "", "HostName").unwrap_err();
        assert!(
            e.contains("'Shop'") && e.contains("CCL_TEST_NO_SUCH_VAR"),
            "{e}"
        );
    }

    #[test]
    fn the_registry_merges_files_the_programs_own_and_the_ides() {
        let dir = std::env::temp_dir().join(format!("ccl_conndefs_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (beside, user) = (
            dir.join("app").join("connections.toml"),
            dir.join("cfg").join("connections.toml"),
        );
        save_file(
            &beside,
            &[ConnectionDef::new("Shop", "sqlite").with("DatabaseLocation", "$(AppDir)/shop.db")],
        )
        .unwrap();
        save_file(
            &user,
            &[ConnectionDef::new("Shop", "").with("DatabaseLocation", "/home/me/shop.db")],
        )
        .unwrap();
        set_definition_files(Some(vec![beside.clone(), user.clone()]));
        set_design_definitions(vec![
            ConnectionDef::new("Shop", "sqlite").with("DatabaseName", "/dev/shop.db"),
        ]);
        let run = definition("shop", false).unwrap().unwrap();
        assert_eq!(
            (
                run.get("DatabaseLocation"),
                run.get("DatabaseName"),
                run.engine.as_str()
            ),
            (Some("/home/me/shop.db"), None, "sqlite")
        );
        let design = definition("Shop", true).unwrap().unwrap();
        assert_eq!(design.get("DatabaseName"), Some("/dev/shop.db"));
        let e = definition("Nope", false).unwrap_err();
        assert!(
            e.contains("'Nope'") && e.contains("connections.toml"),
            "{e}"
        );
        set_definition_files(None);
        set_design_definitions(Vec::new());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
