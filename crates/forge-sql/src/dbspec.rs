//! The database engines and a connection's settings: plain data the SQL tools and the designer share.

use std::path::Path;

use ccl::app::App;
use ccl::component::ComponentId;
use ccl::db::schema::{self, Schema};
use ccl::reflect::Value;

// ---- engines -----------------------------------------------------------------

/// The databases the wizard connects to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DbEngine {
    #[default]
    Sqlite,
    Postgres,
    MySql,
    Odbc,
}

impl DbEngine {
    pub const ALL: [DbEngine; 4] = [
        DbEngine::Sqlite,
        DbEngine::Postgres,
        DbEngine::MySql,
        DbEngine::Odbc,
    ];

    pub fn caption(self) -> &'static str {
        match self {
            DbEngine::Sqlite => "SQLite database file",
            DbEngine::Postgres => "PostgreSQL server",
            DbEngine::MySql => "MySQL / MariaDB server",
            DbEngine::Odbc => "ODBC data source or connection string",
        }
    }

    /// The engine's name in CCL (`ccl::db::engine`).
    pub fn engine(self) -> &'static str {
        match self {
            DbEngine::Sqlite => "sqlite",
            DbEngine::Postgres => "postgres",
            DbEngine::MySql => "mysql",
            DbEngine::Odbc => "odbc",
        }
    }

    fn prefix(self) -> &'static str {
        match self {
            DbEngine::Sqlite => "SQLite",
            DbEngine::Postgres => "PostgreSQL",
            DbEngine::MySql => "MySQL",
            DbEngine::Odbc => "ODBC",
        }
    }

    pub fn connection_class(self) -> String {
        format!("{}Connection", self.prefix())
    }
    pub fn table_class(self) -> String {
        format!("{}Table", self.prefix())
    }
    pub fn query_class(self) -> String {
        format!("{}Query", self.prefix())
    }

    /// The engine of a connection, table or query class.
    pub fn of_class(class: &str) -> Option<DbEngine> {
        DbEngine::ALL.into_iter().find(|e| {
            class.starts_with(e.prefix())
                && [e.connection_class(), e.table_class(), e.query_class()]
                    .iter()
                    .any(|c| c == class)
        })
    }

    /// A database file (no server).
    pub fn is_file(self) -> bool {
        matches!(self, DbEngine::Sqlite)
    }

    /// Whether the server lists its databases.
    pub fn lists_databases(self) -> bool {
        matches!(self, DbEngine::Postgres | DbEngine::MySql)
    }

    /// An identifier as this database's SQL writes it (quoted only when
    /// it has to be).
    pub fn quote(self, name: &str) -> String {
        // A name with capitals keeps them on every engine, those behind ODBC included.
        let capitals = name.chars().any(|c| c.is_ascii_uppercase());
        self.dialect().quote_ident(name, capitals)
    }

    /// `schema.table` (or `table`) quoted.
    pub fn quote_table(self, name: &str) -> String {
        let (s, t) = schema::split_table_name(name);
        if s.is_empty() {
            self.quote(&t)
        } else {
            format!("{}.{}", self.quote(&s), self.quote(&t))
        }
    }

    /// The SQL dialect of this engine (ODBC: the generic one).
    pub fn dialect(self) -> crate::sqltools::dialect::Dialect {
        crate::sqltools::dialect::Dialect::from_engine(self.engine())
    }

    /// `text` as a string literal of this engine (quotes doubled; MySQL's backslashes too).
    pub fn string_literal(self, text: &str) -> String {
        crate::dbdata::text_literal(self.dialect(), text)
    }
}

// ---- the connection ----------------------------------------------------------

/// What the wizard's connection page says: enough to make the connection
/// component.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConnectionSpec {
    pub engine: DbEngine,
    /// The file (SQLite, DuckDB) or the server's database.
    pub database: String,
    pub host: String,
    /// 0: the server's usual port.
    pub port: u16,
    pub user: String,
    /// Kept in the form only when no `password_env` is given.
    pub password: String,
    /// The environment variable holding the password (`PasswordEnv`).
    pub password_env: String,
    /// TLS (`smDisable`, `smPrefer`, `smRequire`, `smVerifyFull`; empty: the default).
    pub ssl_mode: String,
    /// ODBC: the data source name, or a whole connection string.
    pub dsn: String,
    pub connection_string: String,
}

impl ConnectionSpec {
    /// The connection component's properties.
    pub fn props(&self) -> Vec<(&'static str, Value)> {
        let s = |v: &str| Value::Str(v.trim().to_string());
        match self.engine {
            DbEngine::Sqlite => vec![("DatabaseName", s(&self.database))],
            DbEngine::Postgres | DbEngine::MySql => {
                let mut p = vec![
                    ("HostName", s(&self.host)),
                    ("Port", Value::Int(self.port as i64)),
                    ("DatabaseName", s(&self.database)),
                    ("UserName", s(&self.user)),
                ];
                if self.password_env.trim().is_empty() {
                    p.push(("Password", Value::Str(self.password.clone())));
                } else {
                    p.push(("PasswordEnv", s(&self.password_env)));
                }
                if !self.ssl_mode.is_empty() {
                    p.push(("SslMode", Value::Ident(self.ssl_mode.clone())));
                }
                p
            }
            DbEngine::Odbc => {
                let mut p = vec![
                    ("DataSourceName", s(&self.dsn)),
                    (
                        "ConnectionString",
                        Value::Str(self.connection_string.clone()),
                    ),
                    ("UserName", s(&self.user)),
                ];
                if self.password_env.trim().is_empty() {
                    p.push(("Password", Value::Str(self.password.clone())));
                } else {
                    p.push(("PasswordEnv", s(&self.password_env)));
                }
                p
            }
        }
    }

    /// The spec of connection component `id` (`None`: not a connection).
    pub fn of_component(app: &App, id: ComponentId) -> Option<ConnectionSpec> {
        let c = app.get_dyn(id)?;
        let engine = DbEngine::of_class(c.class_name())
            .filter(|e| e.connection_class() == c.class_name())?;
        // A property left empty comes from the connection's definition
        // (`ConnectionDefName`: the development database while designing).
        let def = c
            .get_prop("ConnectionDefName")
            .map(|v| v.to_text())
            .filter(|n| !n.trim().is_empty())
            .and_then(|n| ccl::db::conndefs::definition(&n, true).ok().flatten());
        let t = |p: &str| {
            let own = c.get_prop(p).map(|v| v.to_text()).unwrap_or_default();
            let own = if p == "Port" && own.trim() == "0" {
                String::new()
            } else {
                own
            };
            if own.trim().is_empty() {
                def.as_ref()
                    .and_then(|d| d.get(p))
                    .map(str::to_string)
                    .unwrap_or(own)
            } else {
                own
            }
        };
        Some(ConnectionSpec {
            engine,
            database: t("DatabaseName"),
            host: t("HostName"),
            port: t("Port").parse().unwrap_or(0),
            user: t("UserName"),
            password: t("Password"),
            password_env: t("PasswordEnv"),
            ssl_mode: t("SslMode"),
            dsn: t("DataSourceName"),
            connection_string: t("ConnectionString"),
        })
    }

    /// What the database is called, for names and captions: the file's
    /// stem, the server's database, the data source.
    pub fn database_title(&self) -> String {
        match self.engine {
            DbEngine::Sqlite => Path::new(self.database.trim())
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default(),
            DbEngine::Postgres | DbEngine::MySql => self.database.trim().to_string(),
            DbEngine::Odbc => {
                if !self.dsn.trim().is_empty() {
                    self.dsn.trim().to_string()
                } else {
                    // `Database=...` (or `DBQ=` / `DSN=`) of a connection string.
                    self.connection_string
                        .split(';')
                        .filter_map(|kv| kv.split_once('='))
                        .find(|(k, _)| {
                            ["database", "dbq", "dsn"]
                                .contains(&k.trim().to_ascii_lowercase().as_str())
                        })
                        .map(|(_, v)| v.trim().to_string())
                        .unwrap_or_default()
                }
            }
        }
    }

    /// The connection component's name (`ShopConnection`).
    pub fn component_name(&self) -> String {
        let t = pascal(&self.database_title());
        if t.is_empty() || t == "Memory" {
            "DatabaseConnection".into()
        } else {
            format!("{t}Connection")
        }
    }

    /// A connection of its own (owned by nobody) with these settings.
    pub fn make(&self, app: &mut App) -> Result<ComponentId, String> {
        let class = self.engine.connection_class();
        let mut c = app
            .classes
            .construct(&class)
            .ok_or_else(|| format!("unknown class {class}"))?;
        for (p, v) in self.props() {
            c.set_prop(p, v).map_err(|e| format!("{p}: {e:?}"))?;
        }
        Ok(app.insert_boxed(c, None))
    }

    /// Connects (and disconnects): `Ok` when it can.
    pub fn test(&self, app: &mut App) -> Result<(), String> {
        // DB-21: connecting would create an empty file for a mistyped path.
        if let Some(missing) = self.missing_file() {
            return Err(format!("The database file {missing} does not exist"));
        }
        let id = self.make(app)?;
        let r = ccl::db::transaction::connect(app, id);
        let _ = ccl::db::transaction::disconnect(app, id);
        app.destroy(id);
        r
    }

    /// The databases on the server (PostgreSQL, MySQL).
    pub fn databases(&self, app: &mut App) -> Result<Vec<String>, String> {
        let id = self.make(app)?;
        let r = schema::list(app, id, "databases");
        app.destroy(id);
        r
    }

    /// The file of a file database (SQLite, DuckDB) when it is not there.
    pub fn missing_file(&self) -> Option<String> {
        let db = self.database.trim();
        if !self.engine.is_file()
            || db.is_empty()
            || db.starts_with(':')
            || db.to_ascii_lowercase().starts_with("file:")
        {
            return None;
        }
        let path = ccl::db::location::expand(db).unwrap_or_else(|_| db.to_string());
        (!Path::new(&path).exists()).then_some(path)
    }

    /// What the database holds.
    pub fn schema(&self, app: &mut App) -> Result<Schema, String> {
        // A database file that is not there: say so (connecting would create an empty one, or fail
        // in a way that tells nothing).
        if let Some(missing) = self.missing_file() {
            return Err(format!("The database file {missing} does not exist"));
        }
        let id = self.make(app)?;
        let r = schema::of_connection(app, id);
        let _ = ccl::db::transaction::disconnect(app, id);
        app.destroy(id);
        r
    }
}

// ---- names ---------------------------------------------------------------------

/// `order_items` -> `OrderItems` (words of a snake, kebab, spaced or
/// camel name; a leading digit gets `T`).
pub fn pascal(name: &str) -> String {
    let mut out = String::new();
    for w in words(name) {
        let mut cs = w.chars();
        if let Some(f) = cs.next() {
            out.extend(f.to_uppercase());
            out.push_str(&cs.as_str().to_lowercase());
        }
    }
    if out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert(0, 'T');
    }
    out
}

/// The words of a name: split at `_`, `-`, blanks, dots and lower-to-upper
/// case changes (`OrderItems`, `order_items`).
pub fn words(name: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut prev_lower = false;
    for c in name.chars() {
        if !c.is_alphanumeric() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            prev_lower = false;
            continue;
        }
        if c.is_uppercase() && prev_lower && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        prev_lower = c.is_lowercase() || c.is_ascii_digit();
        cur.push(c);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// A column's caption: `customer_id` -> `Customer ID`, `unit_price` ->
/// `Unit Price`.
pub fn label_of(column: &str) -> String {
    const UPPER: &[&str] = &[
        "id", "url", "sku", "uuid", "ip", "vat", "iso", "api", "html", "pdf", "gps", "ean", "isbn",
    ];
    words(column)
        .iter()
        .map(|w| {
            let lw = w.to_lowercase();
            if UPPER.contains(&lw.as_str()) {
                lw.to_uppercase()
            } else {
                let mut cs = lw.chars();
                cs.next()
                    .map(|f| f.to_uppercase().collect::<String>() + cs.as_str())
                    .unwrap_or_default()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The base of a table's component names (`order_items` -> `OrderItems`).
pub fn base_name(table: &str) -> String {
    let (_, t) = schema::split_table_name(table);
    let p = pascal(&t);
    if p.is_empty() { "Data".into() } else { p }
}

/// The dataset's name for a table (`OrderItemsTable`) or view
/// (`OrderTotalsView`).
pub fn data_set_name(table: &str, view: bool) -> String {
    format!(
        "{}{}",
        base_name(table),
        if view { "View" } else { "Table" }
    )
}

/// `name`, or `name2`, `name3`, ... : the first not taken in `root`.
pub fn free_name(app: &App, root: ComponentId, name: &str) -> String {
    let taken = |n: &str| {
        app.find_component(root, n).is_some()
            || app
                .get_dyn(root)
                .is_some_and(|c| c.name().eq_ignore_ascii_case(n))
    };
    if !taken(name) {
        return name.to_string();
    }
    (2..)
        .map(|k| format!("{name}{k}"))
        .find(|n| !taken(n))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_quoted_by_the_dialects_words_and_capitals_always() {
        assert_eq!(DbEngine::Postgres.quote("user"), "\"user\"");
        assert_eq!(DbEngine::Postgres.quote("array"), "\"array\"");
        assert_eq!(DbEngine::MySql.quote("rank"), "`rank`");
        assert_eq!(DbEngine::Odbc.quote("top"), "\"top\"");
        assert_eq!(DbEngine::Sqlite.quote("Orders"), "\"Orders\"");
        assert_eq!(
            DbEngine::Postgres.quote_table("sales.orders"),
            "sales.orders"
        );
    }

    #[test]
    fn testing_a_missing_sqlite_file_fails_and_creates_nothing() {
        // DB-21
        let dir = std::env::temp_dir().join(format!("forge-dbspec-missing-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("missing.db");
        let _ = std::fs::remove_file(&path);
        let spec = ConnectionSpec {
            engine: DbEngine::Sqlite,
            database: path.display().to_string(),
            ..Default::default()
        };
        let mut app = App::headless();
        assert!(spec.test(&mut app).is_err());
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
