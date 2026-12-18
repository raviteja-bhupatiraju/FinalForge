//! What the database server connections share: `PostgreSQLConnection`
//! and `MySQLConnection` reach a server by `HostName`, `Port`,
//! `DatabaseName`, `UserName` and `Password` (or `PasswordEnv`, the
//! environment variable holding it), with `SslMode`; `ConnectionDefName`
//! fills what is not set, and `$(Env:NAME)` works in each of them (see
//! [`super::conndefs`] and [`super::location::expand`]); their tables are
//! written back by primary key with generated `UPDATE` / `INSERT` /
//! `DELETE` statements.
#![cfg_attr(
    not(any(
        feature = "db-classes",
        all(feature = "db-sqlite", feature = "db-csv", feature = "db-parquet", feature = "db-postgres", feature = "db-mysql", feature = "db-odbc")
    )),
    // What only an engine's classes use goes unused in a program without
    // them (the linker drops it): that is the point of gating them.
    allow(dead_code, unused_macros, unused_imports)
)]

use super::FieldValue;

crate::ccl_enum! {
    /// Whether a connection uses TLS (`sslmode`).
    pub enum SslMode {
        /// Never.
        Disable => "smDisable",
        /// When the server offers it (and the program has TLS: the
        /// `db-postgres-tls` / `db-mysql-tls` features).
        Prefer => "smPrefer",
        /// Always; connecting fails without it.
        Require => "smRequire",
        /// Always, and the server's certificate must be signed by a trusted
        /// authority (the host name is not compared).
        VerifyCa => "smVerifyCa",
        /// Always, with the certificate and its host name checked.
        VerifyFull => "smVerifyFull",
    }
}

/// An integer beyond `i64` without losing a digit: a decimal when the build has them, else text.
/// Only the MySQL and ODBC engines read such values.
#[cfg(any(feature = "db-mysql", feature = "db-odbc"))]
pub(crate) fn exact_wide(text: String) -> FieldValue {
    #[cfg(feature = "db-decimal")]
    if let Ok(d) = super::Decimal::parse(&text) {
        return FieldValue::Decimal(d);
    }
    FieldValue::Text(text)
}

impl SslMode {
    /// The engine parameter's value.
    pub fn as_param(self) -> &'static str {
        match self {
            SslMode::Disable => "disable",
            SslMode::Prefer => "prefer",
            SslMode::Require => "require",
            SslMode::VerifyCa => "verify-ca",
            SslMode::VerifyFull => "verify-full",
        }
    }
}

/// A password: kept for the engine, never shown by `Debug` (nor in an
/// error message).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(s: impl Into<String>) -> Self {
        Secret(s.into())
    }
    pub fn expose(&self) -> &str {
        &self.0
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_empty() { "\"\"" } else { "\"***\"" })
    }
}

/// The password to use: environment variable `env` when it is set and
/// named, else `password`.
pub fn resolve_password(password: &Secret, env: &str) -> String {
    let env = env.trim();
    if !env.is_empty()
        && let Ok(v) = std::env::var(env)
    {
        return v;
    }
    password.expose().to_string()
}

/// Declares a server connection component (`HostName`, `Port`,
/// `DatabaseName`, `UserName`, `Password`, `PasswordEnv`, `SslMode`,
/// `ConnectTimeout`, and the connection's `Params` lines passed on).
macro_rules! server_connection {
    ($(#[$m:meta])* $name:ident, $class:literal, $engine:literal, $port:expr) => {
        $(#[$m])*
        #[derive(Debug)]
        pub struct $name {
            pub(crate) conn: $crate::db::transaction::ConnectionCore,
            /// `HostName` (`localhost` when empty).
            pub host_name: String,
            /// `Port` (0: the server's usual port).
            pub port: u16,
            /// `DatabaseName`.
            pub database_name: String,
            /// `UserName`.
            pub user_name: String,
            /// `Password` (prefer `PasswordEnv`: a password in a form
            /// file is a password in the source tree).
            pub password: $crate::db::server::Secret,
            /// `PasswordEnv`: the environment variable holding the
            /// password (used when it is set).
            pub password_env: String,
            /// `SslMode`.
            pub ssl_mode: $crate::db::server::SslMode,
            /// `ConnectTimeout` in seconds (0: none).
            pub connect_timeout: u32,
        }

        impl Default for $name {
            fn default() -> Self {
                $name {
                    conn: $crate::db::transaction::ConnectionCore::new($engine),
                    host_name: String::new(),
                    port: 0,
                    database_name: String::new(),
                    user_name: String::new(),
                    password: Default::default(),
                    password_env: String::new(),
                    ssl_mode: $crate::db::server::SslMode::Prefer,
                    connect_timeout: 15,
                }
            }
        }

        impl $name {
            /// The server's usual port.
            pub const DEFAULT_PORT: u16 = $port;
            /// Runs statements that return no rows; the rows they changed.
            pub fn execute(&self, sql: &str) -> Result<usize, String> {
                $crate::db::engine::execute($engine, &self.params()?, sql)
            }
            /// A property that reaches the server changed: the open
            /// connection is closed (the next use reconnects).
            fn changed(&mut self) {
                $crate::db::engine::release($engine, &self.conn.key);
            }
            pub fn set_host_name(&mut self, v: impl Into<String>) {
                self.host_name = v.into();
                self.changed();
            }
            pub fn set_port(&mut self, v: u16) {
                self.port = v;
                self.changed();
            }
            pub fn set_database_name(&mut self, v: impl Into<String>) {
                self.database_name = v.into();
                self.changed();
            }
            pub fn set_user_name(&mut self, v: impl Into<String>) {
                self.user_name = v.into();
                self.changed();
            }
            pub fn set_password(&mut self, v: impl Into<String>) {
                self.password = $crate::db::server::Secret::new(v);
                self.changed();
            }
            pub fn set_password_env(&mut self, v: impl Into<String>) {
                self.password_env = v.into();
                self.changed();
            }
            pub fn set_ssl_mode(&mut self, v: $crate::db::server::SslMode) {
                self.ssl_mode = v;
                self.changed();
            }
            /// What the engine needs to reach the database: the properties,
            /// the definition's values for those not set, placeholders
            /// expanded.
            fn params(&self) -> Result<$crate::db::engine::Params, String> {
                use $crate::db::conndefs::value;
                let def = $crate::db::conndefs::of_connection(&self.conn, $engine)?;
                let def = def.as_ref();
                let what = |e: String| format!("{}: {e}", self.conn.base.name());
                let port = value(def, &if self.port == 0 { String::new() } else { self.port.to_string() }, "Port").map_err(what)?;
                let port: u16 = if port.is_empty() { Self::DEFAULT_PORT } else { port.trim().parse().map_err(|_| what(format!("Port '{port}' is not a number")))? };
                let password = if !self.password.is_empty() || !self.password_env.trim().is_empty() {
                    $crate::db::server::resolve_password(&self.password, &self.password_env)
                } else {
                    let env = value(def, "", "PasswordEnv").map_err(what)?;
                    $crate::db::server::resolve_password(&$crate::db::server::Secret::new(def.and_then(|d| d.get("Password")).unwrap_or_default()), &env)
                };
                // The definition's SslMode when the property was left at its default.
                let ssl = match def.and_then(|d| d.get("SslMode")).filter(|_| self.ssl_mode == $crate::db::server::SslMode::Prefer) {
                    Some(m) => <$crate::db::server::SslMode as $crate::types::EnumValue>::ALL.iter().copied().find(|v| $crate::types::EnumValue::ident(*v).eq_ignore_ascii_case(m.trim()) || v.as_param().eq_ignore_ascii_case(m.trim())).unwrap_or(self.ssl_mode),
                    None => self.ssl_mode,
                };
                let mut p: $crate::db::engine::Params = vec![
                    ("connection".into(), self.conn.key.clone()),
                    ("host".into(), value(def, &self.host_name, "HostName").map_err(what)?),
                    ("port".into(), port.to_string()),
                    ("database".into(), value(def, &self.database_name, "DatabaseName").map_err(what)?),
                    ("user".into(), value(def, &self.user_name, "UserName").map_err(what)?),
                    ("password".into(), password),
                    ("sslmode".into(), ssl.as_param().into()),
                    ("timeout".into(), self.connect_timeout.to_string()),
                ];
                p.extend(self.conn.engine_extras());
                for line in &self.conn.params {
                    if let Some((k, v)) = line.split_once('=') {
                        p.push((format!("opt:{}", k.trim()), $crate::db::location::expand(v.trim()).map_err(what)?));
                    }
                }
                Ok(p)
            }
        }

        $crate::impl_component!($name, class = $class, base = conn.base);
        $crate::db::transaction::connection_component!($name, $engine, server);

        $crate::published! {
            impl $name {
                @base conn;
                HostName: Str { get(s) s.host_name.clone(); set(s, v) s.set_host_name(v); }
                Port: Int { get(s) s.port; set(s, v) s.set_port(v); }
                DatabaseName: Str { get(s) s.database_name.clone(); set(s, v) s.set_database_name(v); }
                UserName: Str { get(s) s.user_name.clone(); set(s, v) s.set_user_name(v); }
                Password: Str { get(s) s.password.expose().to_string(); set(s, v) s.set_password(v); }
                PasswordEnv: Str { get(s) s.password_env.clone(); set(s, v) s.set_password_env(v); }
                SslMode: Ident { get(s) s.ssl_mode; set(s, v) s.set_ssl_mode(v); }
                ConnectTimeout: Int { get(s) s.connect_timeout; set(s, v) s.connect_timeout = v; }
            }
        }
    };
}
pub(crate) use server_connection;

/// The parameters of `connection` (a component of type `T`), and `extra`.
pub(crate) fn connection_params<T: crate::db::transaction::Connection + 'static>(
    app: &crate::app::App,
    connection: Option<crate::component::ComponentId>,
    extra: Vec<(String, String)>,
) -> Result<super::engine::Params, String> {
    let mut p = connection
        .and_then(|c| app.get::<T>(c))
        .ok_or("Connection is not set")?
        .engine_params()?;
    p.extend(extra);
    Ok(p)
}

/// `UPDATE`, `INSERT` and `DELETE` of a table by primary key, in a
/// server's dialect.
#[allow(dead_code)]
pub(crate) struct KeyedSql<'a> {
    /// The table, quoted.
    pub table: &'a str,
    /// Quotes an identifier.
    pub quote: fn(&str) -> String,
    /// The `n`th (1-based) parameter's placeholder.
    pub placeholder: fn(usize) -> String,
}

#[allow(dead_code)]
impl KeyedSql<'_> {
    fn where_key(
        &self,
        names: &[&str],
        key: &[usize],
        old: &[FieldValue],
        args: &mut Vec<FieldValue>,
    ) -> String {
        key.iter()
            .map(|&k| {
                if old[k].is_null() {
                    format!("{} IS NULL", (self.quote)(names[k]))
                } else {
                    args.push(old[k].clone());
                    format!(
                        "{} = {}",
                        (self.quote)(names[k]),
                        (self.placeholder)(args.len())
                    )
                }
            })
            .collect::<Vec<_>>()
            .join(" AND ")
    }
    /// `UPDATE` of the changed columns of the record whose key columns
    /// (`key`, indices) are `old`'s; `None` when nothing changed.
    pub fn update(
        &self,
        names: &[&str],
        key: &[usize],
        old: &[FieldValue],
        new: &[FieldValue],
    ) -> Option<(String, Vec<FieldValue>)> {
        let changed: Vec<usize> = (0..names.len())
            .filter(|&i| old.get(i) != new.get(i))
            .collect();
        if changed.is_empty() {
            return None;
        }
        let mut args = Vec::new();
        let set = changed
            .iter()
            .map(|&i| {
                args.push(new[i].clone());
                format!(
                    "{} = {}",
                    (self.quote)(names[i]),
                    (self.placeholder)(args.len())
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        let w = self.where_key(names, key, old, &mut args);
        Some((format!("UPDATE {} SET {set} WHERE {w}", self.table), args))
    }
    /// `DELETE` of the record whose key columns are `old`'s.
    pub fn delete(
        &self,
        names: &[&str],
        key: &[usize],
        old: &[FieldValue],
    ) -> (String, Vec<FieldValue>) {
        let mut args = Vec::new();
        let w = self.where_key(names, key, old, &mut args);
        (format!("DELETE FROM {} WHERE {w}", self.table), args)
    }
    /// `INSERT` of the columns given (not `NULL`: the database fills in
    /// the others), and the indices of those columns.
    pub fn insert(&self, names: &[&str], new: &[FieldValue]) -> (String, Vec<FieldValue>) {
        let given: Vec<usize> = (0..names.len()).filter(|&i| !new[i].is_null()).collect();
        let cols = given
            .iter()
            .map(|&i| (self.quote)(names[i]))
            .collect::<Vec<_>>()
            .join(", ");
        let marks = (1..=given.len())
            .map(self.placeholder)
            .collect::<Vec<_>>()
            .join(", ");
        let args = given.iter().map(|&i| new[i].clone()).collect();
        (
            format!("INSERT INTO {} ({cols}) VALUES ({marks})", self.table),
            args,
        )
    }
    /// `SELECT *` of the record whose key columns are `values`'.
    pub fn select_by_key(
        &self,
        names: &[&str],
        key: &[usize],
        values: &[FieldValue],
    ) -> (String, Vec<FieldValue>) {
        let mut args = Vec::new();
        let w = self.where_key(names, key, values, &mut args);
        (format!("SELECT * FROM {} WHERE {w}", self.table), args)
    }
}

// A statement changed `n` records where one was meant (the error; in
// `writer`, which every program with `db` has, not only those with a
// server engine).
#[allow(unused_imports)]
pub(crate) use super::writer::one_row;

/// `` `name` ``, quoted as a MySQL identifier (MySQL's and the ODBC
/// drivers that quote with a backtick).
#[allow(dead_code)]
pub(crate) fn backtick(name: &str) -> String {
    format!("`{}`", name.replace('`', "``"))
}

/// Date and time text in ISO 8601 form, from days since 1970-01-01 and
/// microseconds of the day (the servers' binary forms convert to these).
#[allow(dead_code)]
pub(crate) mod datetime {
    /// The civil date of `days` since 1970-01-01 (Howard Hinnant's
    /// algorithm).
    pub fn civil(days: i64) -> (i64, u32, u32) {
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        (if m <= 2 { y + 1 } else { y }, m, d)
    }
    pub fn date(days: i64) -> String {
        let (y, m, d) = civil(days);
        if y < 0 {
            format!("{:04}-{m:02}-{d:02} BC", 1 - y)
        } else {
            format!("{y:04}-{m:02}-{d:02}")
        }
    }
    /// `HH:MM:SS` with the fraction when there is one.
    pub fn time(micros: i64) -> String {
        let (s, us) = (micros.div_euclid(1_000_000), micros.rem_euclid(1_000_000));
        let t = format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60);
        if us == 0 {
            t
        } else {
            format!("{t}.{}", format!("{us:06}").trim_end_matches('0'))
        }
    }
    /// `YYYY-MM-DD HH:MM:SS[.ffffff]` of microseconds since 1970.
    pub fn timestamp(micros: i64) -> String {
        let days = micros.div_euclid(86_400_000_000);
        format!("{} {}", date(days), time(micros.rem_euclid(86_400_000_000)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_do_not_show() {
        let s = Secret::new("hunter2");
        assert_eq!(format!("{s:?}"), "\"***\"");
        assert_eq!(resolve_password(&s, ""), "hunter2");
        assert_eq!(
            resolve_password(&s, "CCL_SURELY_UNSET_VARIABLE_42"),
            "hunter2"
        );
    }

    #[test]
    fn keyed_statements() {
        let k = KeyedSql {
            table: "\"t\"",
            quote: crate::db::ident,
            placeholder: |n| format!("${n}"),
        };
        let names = ["id", "name", "note"];
        let old = [
            FieldValue::Integer(1),
            FieldValue::Text("a".into()),
            FieldValue::Null,
        ];
        let new = [
            FieldValue::Integer(1),
            FieldValue::Text("b".into()),
            FieldValue::Text("x".into()),
        ];
        let (sql, args) = k.update(&names, &[0], &old, &new).unwrap();
        assert_eq!(
            sql,
            "UPDATE \"t\" SET \"name\" = $1, \"note\" = $2 WHERE \"id\" = $3"
        );
        assert_eq!(
            args,
            [
                FieldValue::Text("b".into()),
                FieldValue::Text("x".into()),
                FieldValue::Integer(1)
            ]
        );
        assert!(k.update(&names, &[0], &old, &old).is_none());
        let (sql, args) = k.insert(
            &names,
            &[
                FieldValue::Null,
                FieldValue::Text("n".into()),
                FieldValue::Null,
            ],
        );
        assert_eq!(sql, "INSERT INTO \"t\" (\"name\") VALUES ($1)");
        assert_eq!(args.len(), 1);
        let (sql, _) = k.delete(&names, &[0, 2], &old);
        assert_eq!(
            sql,
            "DELETE FROM \"t\" WHERE \"id\" = $1 AND \"note\" IS NULL"
        );
    }

    #[test]
    fn epoch_values_format_as_dates_times_and_timestamps() {
        use datetime::*;
        assert_eq!(date(0), "1970-01-01");
        assert_eq!(date(19_782), "2024-02-29");
        assert_eq!(date(10_957), "2000-01-01");
        assert_eq!(time(49_530_000_000), "13:45:30");
        assert_eq!(time(49_530_500_000), "13:45:30.5");
        assert_eq!(timestamp(-1_000_000), "1969-12-31 23:59:59");
    }
}
