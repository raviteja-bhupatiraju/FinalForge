//! Connection definitions (FireDAC's ConnectionDefs): named connections
//! the Database Explorer lists and data modules refer to by name
//! (`ConnectionDefName`), so a module's `.rfm` holds no machine path.
//!
//! Two files in CCL's format ([`ccl::db::conndefs`], what programs read
//! at run time too): the user's (beside the IDE's settings) and the
//! project's (`.forge/connections.toml`); the project's wins on a name
//! clash.  Passwords are never written here: a definition names the environment
//! variable that holds one (`PasswordEnv`), or the password sits in the encrypted
//! credential store ([`super::credstore`]: the system keyring, else a vault file
//! locked by a master password), or the connection prompts.
//! The definitions are the development databases: the IDE hands them to
//! CCL for designing ([`ccl::db::conndefs::set_design_definitions`]).
//!
//! ```toml
//! [Shop]
//! engine = "sqlite"
//! DatabaseName = "C:/data/shop.db"
//! ```

use std::path::{Path, PathBuf};

use super::dbmodule::{ConnectionSpec, DbEngine};
use super::sshtunnel;
use ccl::db::conndefs as rdefs;

/// Where a definition is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DefScope {
    /// The user's, for every project.
    User,
    /// The project's (`.forge/connections.toml`).
    Project,
}

/// One named connection (CCL's definition, its parameters typed).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConnectionDef {
    pub name: String,
    /// `sqlite`, `duckdb`, `postgres`, `mysql`, `odbc` (CCL's engine names).
    pub engine: String,
    /// The file (SQLite) or the server's database: the development
    /// one (programs find theirs by their `DatabaseLocation`).
    pub database: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    /// The environment variable holding the password (never the password).
    pub password_env: String,
    pub ssl_mode: String,
    pub dsn: String,
    pub connection_string: String,
    /// The folder it is shown in (`Team/Shop`: nested folders); empty: the top.
    pub folder: String,
    /// `Development`, `Test`, `Production` or a name of the user's; empty: none.
    pub kind: String,
    /// `#RRGGBB`; empty: the kind's color.
    pub color: String,
    /// The SQL editor refuses statements that change data or the schema.
    pub read_only: bool,
    /// The SQL editor asks before it runs a statement that changes something (a kind such as
    /// Production asks anyway).
    pub confirm: bool,
    /// The SQL editor starts without auto-commit (a kind such as Production does anyway).
    pub manual_commit: bool,
    /// Statements run when the SQL editor connects, one a line.
    pub init_sql: String,
    /// Seconds between keep-alive pings of a session (0: none).
    pub keep_alive: u32,
    /// The SSH host the database is reached through (empty: directly).
    pub ssh_host: String,
    pub ssh_port: u16,
    pub ssh_user: String,
    /// The private key file (empty: the SSH client's own choice).
    pub ssh_key: String,
}

impl ConnectionDef {
    /// Whether the definition runs something on connecting: init SQL or an SSH tunnel.
    pub fn runs_on_connect(&self) -> bool {
        !self.init_sql.trim().is_empty() || !self.ssh_host.trim().is_empty()
    }

    /// DB-04: the definition of an untrusted project, without what runs on connecting.
    pub fn without_executable_parts(mut self) -> ConnectionDef {
        self.init_sql.clear();
        self.ssh_host.clear();
        self.ssh_user.clear();
        self.ssh_key.clear();
        self.ssh_port = 0;
        self
    }
}

/// What a connection allows, from its flags and its kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Policy {
    pub read_only: bool,
    pub confirm: bool,
    pub manual_commit: bool,
}

/// The kinds a connection can have, with their colors.
pub const KINDS: [(&str, (u8, u8, u8)); 3] = [
    ("Development", (0x2E, 0x7D, 0x32)),
    ("Test", (0xB2, 0x6A, 0x00)),
    ("Production", (0xC6, 0x28, 0x28)),
];

/// `#RRGGBB` as a color.
pub fn parse_color(text: &str) -> Option<(u8, u8, u8)> {
    let t = text.trim().trim_start_matches('#');
    if t.len() != 6 || !t.is_ascii() {
        return None;
    }
    let v = u32::from_str_radix(t, 16).ok()?;
    Some(((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

impl ConnectionDef {
    /// The color its tree node and tabs wear: its own, else its kind's.
    pub fn color_rgb(&self) -> Option<(u8, u8, u8)> {
        parse_color(&self.color).or_else(|| {
            KINDS
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(self.kind.trim()))
                .map(|(_, c)| *c)
        })
    }

    /// Whether this is a production database (it asks and does not auto-commit by default).
    pub fn is_production(&self) -> bool {
        self.kind.trim().eq_ignore_ascii_case("Production")
    }

    pub fn policy(&self) -> Policy {
        Policy {
            read_only: self.read_only,
            confirm: self.confirm || self.is_production(),
            manual_commit: self.manual_commit || self.is_production(),
        }
    }

    /// The folder's parts (`Team/Shop` is `["Team", "Shop"]`).
    pub fn folder_path(&self) -> Vec<String> {
        self.folder
            .split(['/', '\\'])
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(str::to_string)
            .collect()
    }

    /// `self` with the explorer-only settings of `old` (the connection wizard edits only the
    /// engine's own parameters).
    pub fn with_extras_of(mut self, old: &ConnectionDef) -> ConnectionDef {
        self.folder = old.folder.clone();
        self.kind = old.kind.clone();
        self.color = old.color.clone();
        self.read_only = old.read_only;
        self.confirm = old.confirm;
        self.manual_commit = old.manual_commit;
        self.init_sql = old.init_sql.clone();
        self.keep_alive = old.keep_alive;
        self.ssh_host = old.ssh_host.clone();
        self.ssh_port = old.ssh_port;
        self.ssh_user = old.ssh_user.clone();
        self.ssh_key = old.ssh_key.clone();
        self
    }
}

impl ConnectionDef {
    /// CCL's definition: the connection's property names as its keys.
    pub fn to_ccl(&self) -> rdefs::ConnectionDef {
        let mut d = rdefs::ConnectionDef::new(self.name.clone(), self.engine.clone());
        for (k, v) in [
            ("DatabaseName", &self.database),
            ("HostName", &self.host),
            ("UserName", &self.user),
            ("PasswordEnv", &self.password_env),
            ("SslMode", &self.ssl_mode),
            ("DataSourceName", &self.dsn),
            ("ConnectionString", &self.connection_string),
        ] {
            if !v.trim().is_empty() {
                d.set(k, v.clone());
            }
        }
        if self.port > 0 {
            d.set("Port", self.port.to_string());
        }
        // The explorer's own settings (CCL ignores keys it does not know).
        for (k, v) in [
            ("IdeFolder", &self.folder),
            ("IdeKind", &self.kind),
            ("IdeColor", &self.color),
            ("SshHost", &self.ssh_host),
            ("SshUser", &self.ssh_user),
            ("SshKey", &self.ssh_key),
        ] {
            if !v.trim().is_empty() {
                d.set(k, v.clone());
            }
        }
        for (k, on) in [
            ("IdeReadOnly", self.read_only),
            ("IdeConfirm", self.confirm),
            ("IdeManualCommit", self.manual_commit),
        ] {
            if on {
                d.set(k, "true");
            }
        }
        if !self.init_sql.trim().is_empty() {
            d.set("IdeInitSql", self.init_sql.clone());
        }
        if self.keep_alive > 0 {
            d.set("IdeKeepAlive", self.keep_alive.to_string());
        }
        if self.ssh_port > 0 {
            d.set("SshPort", self.ssh_port.to_string());
        }
        d
    }

    /// The typed definition of CCL's `d`.
    pub fn of_ccl(d: &rdefs::ConnectionDef) -> ConnectionDef {
        let g = |k: &str| d.get(k).unwrap_or_default().to_string();
        ConnectionDef {
            name: d.name.clone(),
            engine: d.engine_id(),
            database: g("DatabaseName"),
            host: g("HostName"),
            port: g("Port").trim().parse().unwrap_or(0),
            user: g("UserName"),
            password_env: g("PasswordEnv"),
            ssl_mode: g("SslMode"),
            dsn: g("DataSourceName"),
            connection_string: g("ConnectionString"),
            folder: g("IdeFolder"),
            kind: g("IdeKind"),
            color: g("IdeColor"),
            read_only: truthy(&g("IdeReadOnly")),
            confirm: truthy(&g("IdeConfirm")),
            manual_commit: truthy(&g("IdeManualCommit")),
            init_sql: g("IdeInitSql"),
            keep_alive: g("IdeKeepAlive").trim().parse().unwrap_or(0),
            ssh_host: g("SshHost"),
            ssh_port: g("SshPort").trim().parse().unwrap_or(0),
            ssh_user: g("SshUser"),
            ssh_key: g("SshKey"),
        }
    }

    fn is_file_engine(&self) -> bool {
        self.engine_kind().is_some_and(|e| e.is_file())
    }

    /// The SSH tunnel this definition's server is reached through, to the database port `port`.
    pub fn tunnel_spec(&self, port: u16) -> sshtunnel::TunnelSpec {
        sshtunnel::TunnelSpec {
            ssh_host: self.ssh_host.clone(),
            ssh_port: self.ssh_port,
            ssh_user: self.ssh_user.clone(),
            ssh_key: self.ssh_key.clone(),
            target_host: self.host.clone(),
            target_port: port,
        }
    }

    /// Ends the tunnel of this definition, if one is running (it was deleted or changed).
    pub fn close_tunnel(&self) -> bool {
        let Some(e) = self
            .engine_kind()
            .filter(|e| !e.is_file() && *e != DbEngine::Odbc)
        else {
            return false;
        };
        let port = if self.port > 0 {
            self.port
        } else if e == DbEngine::MySql {
            3306
        } else {
            5432
        };
        !self.ssh_host.trim().is_empty() && sshtunnel::close(&self.tunnel_spec(port))
    }

    pub fn engine_kind(&self) -> Option<DbEngine> {
        DbEngine::ALL
            .into_iter()
            .find(|e| e.engine().eq_ignore_ascii_case(self.engine.trim()))
    }

    /// The wizard's spec of it (no password: it comes from `password_env`
    /// or a prompt).  A definition with an SSH host reaches its server through a tunnel (opened
    /// now, kept until the IDE closes): the spec then names the tunnel's local port.
    pub fn spec(&self) -> Option<ConnectionSpec> {
        let (mut spec, tunnel) = self.spec_and_tunnel()?;
        if let Some(tunnel) = tunnel
            && let Ok(local) = sshtunnel::ensure(&tunnel)
        {
            spec.host = "127.0.0.1".into();
            spec.port = local;
        }
        Some(spec)
    }

    /// Resolves credentials and captures the tunnel settings without starting SSH.
    pub fn spec_and_tunnel(&self) -> Option<(ConnectionSpec, Option<sshtunnel::TunnelSpec>)> {
        let spec = ConnectionSpec {
            engine: self.engine_kind()?,
            database: self.database.clone(),
            host: self.host.clone(),
            port: self.port,
            user: self.user.clone(),
            // Without a PasswordEnv the password comes from the credential store (encrypted), if one was saved.
            password: if self.password_env.trim().is_empty() && !self.is_file_engine() {
                super::credstore::lookup(&self.name).unwrap_or_default()
            } else {
                String::new()
            },
            password_env: self.password_env.clone(),
            ssl_mode: self.ssl_mode.clone(),
            dsn: self.dsn.clone(),
            connection_string: self.connection_string.clone(),
        };
        let tunnel = if !self.ssh_host.trim().is_empty()
            && !spec.engine.is_file()
            && spec.engine != DbEngine::Odbc
        {
            let port = if spec.port > 0 {
                spec.port
            } else if spec.engine == DbEngine::MySql {
                3306
            } else {
                5432
            };
            Some(self.tunnel_spec(port))
        } else {
            None
        };
        Some((spec, tunnel))
    }

    /// A definition of `spec` named `name` (the password left out), with
    /// only what its engine uses: a file database its file; a server its
    /// host, port, database, user and SSL mode; ODBC its DSN or connection
    /// string.  (The wizard's spec carries defaults such as `localhost` for
    /// every engine: they do not belong in a SQLite definition.)
    pub fn of_spec(name: &str, spec: &ConnectionSpec) -> ConnectionDef {
        let (file, odbc) = (spec.engine.is_file(), spec.engine == DbEngine::Odbc);
        let server = !file && !odbc;
        let keep = |on: bool, v: &str| if on { v.to_string() } else { String::new() };
        ConnectionDef {
            name: name.trim().to_string(),
            engine: spec.engine.engine().to_string(),
            database: keep(file || server, &spec.database),
            host: keep(server, &spec.host),
            port: if server { spec.port } else { 0 },
            user: keep(!file, &spec.user),
            password_env: keep(!file, &spec.password_env),
            ssl_mode: keep(server, &spec.ssl_mode),
            dsn: keep(odbc, &spec.dsn),
            connection_string: keep(odbc, &spec.connection_string),
            ..Default::default()
        }
    }

    /// One line for the explorer's tooltip: the engine and where it is.
    pub fn describe(&self) -> String {
        let place = match self.engine_kind() {
            Some(e) if e.is_file() => self.database.clone(),
            Some(DbEngine::Odbc) => {
                if self.dsn.trim().is_empty() {
                    self.connection_string.clone()
                } else {
                    format!("DSN {}", self.dsn)
                }
            }
            _ => format!(
                "{}{}/{}",
                self.host,
                if self.port > 0 {
                    format!(":{}", self.port)
                } else {
                    String::new()
                },
                self.database
            ),
        };
        format!(
            "{}: {place}",
            self.engine_kind()
                .map_or(self.engine.as_str(), |e| e.caption())
        )
    }

    /// The file's name (`shop.db`) of a file database, for its run-time
    /// location.
    pub fn file_name(&self) -> Option<String> {
        self.engine_kind().filter(|e| e.is_file())?;
        Path::new(self.database.trim())
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
    }
}

fn truthy(v: &str) -> bool {
    matches!(v.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes")
}

/// Reads the definitions of `path` (none when it is missing or unreadable).
pub fn read(path: &Path) -> Vec<ConnectionDef> {
    rdefs::load_file(path)
        .map(|l| {
            l.iter()
                .map(ConnectionDef::of_ccl)
                .filter(|d| !d.name.trim().is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// The definitions of a `connections.toml` text.
pub fn parse(text: &str) -> Vec<ConnectionDef> {
    rdefs::parse(text)
        .map(|l| {
            l.iter()
                .map(ConnectionDef::of_ccl)
                .filter(|d| !d.name.trim().is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// A `connections.toml` text of `defs`.
pub fn to_text(defs: &[ConnectionDef]) -> String {
    let ccl: Vec<rdefs::ConnectionDef> = defs.iter().map(ConnectionDef::to_ccl).collect();
    format!(
        "# Connection definitions (Final Forge's Database Explorer): data modules refer to them by name.\n# Passwords are never kept here: PasswordEnv names the environment variable that holds one.\n\n{}",
        rdefs::to_toml(&ccl)
    )
}

/// Writes `defs` to `path` (the folder made; the file removed when there
/// are none).
pub fn write(path: &Path, defs: &[ConnectionDef]) -> Result<(), String> {
    if defs.is_empty() {
        if path.exists() {
            std::fs::remove_file(path).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    ccl::fsutil::write_atomic(path, to_text(defs)).map_err(|e| format!("{}: {e}", path.display()))
}

/// Hands `defs` (the development databases) to CCL for designing: a
/// designed connection that names one of them reaches its database.
pub fn use_for_designing(defs: &[ConnectionDef]) {
    rdefs::set_design_definitions(
        defs.iter()
            .map(|def| {
                let mut d = def.to_ccl();
                // DB-01: the stored password reaches CCL in memory only (never `to_ccl`, which
                // `save` writes to `connections.toml`, and never the form).
                if def.password_env.trim().is_empty()
                    && !def.is_file_engine()
                    && let Some(p) = super::credstore::lookup(&def.name)
                {
                    d.set("Password", p);
                }
                d
            })
            .collect(),
    );
}

/// The project's definitions file.
pub fn project_path(root: &Path) -> PathBuf {
    root.join(".forge").join("connections.toml")
}

/// The user's definitions file, beside the IDE's settings file.
pub fn user_path(settings_file: &Path) -> Option<PathBuf> {
    settings_file.parent().map(|d| d.join("connections.toml"))
}

/// The definitions shown: the user's and the project's, the project's
/// winning on a name clash, each with where it is kept; sorted by name.
pub fn merged(user: &[ConnectionDef], project: &[ConnectionDef]) -> Vec<(ConnectionDef, DefScope)> {
    let mut out: Vec<(ConnectionDef, DefScope)> = project
        .iter()
        .cloned()
        .map(|d| (d, DefScope::Project))
        .collect();
    for d in user {
        if !out
            .iter()
            .any(|(p, _)| p.name.eq_ignore_ascii_case(&d.name))
        {
            out.push((d.clone(), DefScope::User));
        }
    }
    out.sort_by_key(|(d, _)| d.name.to_ascii_lowercase());
    out
}

/// A name for a new definition of `spec` not taken in `taken`
/// (`Shop`, `Shop2`...).
pub fn free_name(spec: &ConnectionSpec, taken: &[String]) -> String {
    let base = super::dbmodule::pascal(&spec.database_title());
    let base = if base.is_empty() {
        "Database".to_string()
    } else {
        base
    };
    let mut name = base.clone();
    let mut n = 2;
    while taken.iter().any(|t| t.eq_ignore_ascii_case(&name)) {
        name = format!("{base}{n}");
        n += 1;
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn definitions_round_trip_and_the_project_wins() {
        let spec = ConnectionSpec {
            engine: DbEngine::Postgres,
            database: "shop".into(),
            host: "db.local".into(),
            port: 5432,
            user: "app".into(),
            password: "secret".into(),
            password_env: "SHOP_PW".into(),
            ..Default::default()
        };
        let d = ConnectionDef::of_spec("Shop", &spec);
        let text = to_text(std::slice::from_ref(&d));
        assert!(!text.contains("secret"), "never the password: {text}");
        assert!(text.contains("PasswordEnv = \"SHOP_PW\""), "{text}");
        assert!(
            text.contains("[Shop]")
                && text.contains("HostName = \"db.local\"")
                && text.contains("Port = \"5432\""),
            "CCL's format: {text}"
        );
        let back = parse(&text);
        assert_eq!(back, vec![d.clone()]);
        assert_eq!(back[0].spec().unwrap().password, "");
        assert_eq!(back[0].describe(), "PostgreSQL server: db.local:5432/shop");
        let file = ConnectionDef {
            name: "Notes".into(),
            engine: "sqlite".into(),
            database: "C:/dev/notes.db".into(),
            ..Default::default()
        };
        assert_eq!(file.file_name().as_deref(), Some("notes.db"));
        let local = ConnectionDef {
            database: "other".into(),
            ..d.clone()
        };
        let m = merged(&[d.clone(), file.clone()], std::slice::from_ref(&local));
        assert_eq!(
            m.iter()
                .map(|(d, s)| (d.name.as_str(), d.database.as_str(), *s))
                .collect::<Vec<_>>(),
            [
                ("Notes", "C:/dev/notes.db", DefScope::User),
                ("Shop", "other", DefScope::Project)
            ]
        );
        // Only the keys of the engine: a SQLite file has no host or SSL mode.
        let sqlite = ConnectionDef::of_spec(
            "Notes",
            &ConnectionSpec {
                engine: DbEngine::Sqlite,
                database: "C:/dev/notes.db".into(),
                host: "localhost".into(),
                ssl_mode: "prefer".into(),
                user: "x".into(),
                ..Default::default()
            },
        );
        let text = to_text(std::slice::from_ref(&sqlite));
        assert!(
            text.contains("DatabaseName")
                && !text.contains("HostName")
                && !text.contains("SslMode")
                && !text.contains("UserName"),
            "{text}"
        );
        let odbc = ConnectionDef::of_spec(
            "Legacy",
            &ConnectionSpec {
                engine: DbEngine::Odbc,
                dsn: "Sales".into(),
                host: "localhost".into(),
                database: "ignored".into(),
                ..Default::default()
            },
        );
        let text = to_text(std::slice::from_ref(&odbc));
        assert!(
            text.contains("DataSourceName")
                && !text.contains("HostName")
                && !text.contains("DatabaseName"),
            "{text}"
        );
        assert_eq!(
            free_name(
                &ConnectionSpec {
                    database: "C:/x/shop.db".into(),
                    ..Default::default()
                },
                &["Shop".into()]
            ),
            "Shop2"
        );
        assert!(parse("not toml [").is_empty());
        let dir = std::env::temp_dir().join(format!("rs-conndefs-{}", std::process::id()));
        let p = project_path(&dir);
        write(&p, std::slice::from_ref(&file)).unwrap();
        assert_eq!(read(&p), vec![file]);
        write(&p, &[]).unwrap();
        assert!(!p.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
