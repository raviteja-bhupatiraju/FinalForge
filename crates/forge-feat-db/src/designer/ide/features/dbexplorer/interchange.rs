//! Moving connection definitions between tools: export and import of `connections.toml`
//! (CCL's format) and import of DBeaver's `data-sources.json`.  Only what is not JDBC-specific
//! is taken over: the engine, host, port, database or file, user, folder, connection type and
//! SSH tunnel.  Passwords are never read (DBeaver encrypts them, and this IDE never stores one).

use crate::designer::conndefs::ConnectionDef;

/// What an import found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Imported {
    pub defs: Vec<ConnectionDef>,
    /// Connections left out, with why (an engine this IDE has no driver for, no name).
    pub skipped: Vec<String>,
}

fn text(v: &serde_json::Value, key: &str) -> String {
    match v.get(key) {
        Some(serde_json::Value::String(s)) => s.trim().to_string(),
        Some(serde_json::Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// The CCL engine id of a DBeaver provider / driver, when this IDE has one.
fn engine_of(provider: &str, driver: &str, url: &str) -> Option<&'static str> {
    let key = format!("{provider} {driver} {url}").to_ascii_lowercase();
    if key.contains("duckdb") {
        Some("duckdb")
    } else if key.contains("sqlite") {
        Some("sqlite")
    } else if key.contains("postgres") {
        Some("postgres")
    } else if key.contains("mysql") || key.contains("mariadb") {
        Some("mysql")
    } else {
        None
    }
}

/// `jdbc:sqlite:C:/x/shop.db` and `jdbc:duckdb:/x/a.duckdb` hold the file after the last prefix.
fn file_of_url(url: &str) -> String {
    let u = url.trim();
    for p in ["jdbc:sqlite:", "jdbc:duckdb:"] {
        if let Some(rest) = u.strip_prefix(p) {
            return rest.to_string();
        }
    }
    String::new()
}

/// A DBeaver connection type id as ours.
fn kind_of(id: &str) -> &'static str {
    match id.trim().to_ascii_lowercase().as_str() {
        "prod" | "production" => "Production",
        "test" | "qa" | "staging" => "Test",
        "dev" | "development" => "Development",
        _ => "",
    }
}

/// The definitions of a DBeaver `data-sources.json`.
pub fn import_dbeaver(json: &str) -> Result<Imported, String> {
    let root: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("not a DBeaver data-sources.json: {e}"))?;
    let conns = root
        .get("connections")
        .and_then(|c| c.as_object())
        .ok_or("there is no \"connections\" object: not a DBeaver data-sources.json")?;
    let mut out = Imported::default();
    for (id, c) in conns {
        let name = text(c, "name");
        let name = if name.is_empty() { id.clone() } else { name };
        let cfg = c
            .get("configuration")
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        let url = text(&cfg, "url");
        let Some(engine) = engine_of(&text(c, "provider"), &text(c, "driver"), &url) else {
            out.skipped.push(format!("{name}: {} has no engine here (only SQLite, PostgreSQL and MySQL/MariaDB are read)", text(c, "provider")));
            continue;
        };
        let mut d = ConnectionDef {
            name: name.replace(['[', ']', '\n'], " ").trim().to_string(),
            engine: engine.into(),
            ..Default::default()
        };
        let file = file_of_url(&url);
        d.database = if !file.is_empty() {
            file
        } else {
            text(&cfg, "database")
        };
        if engine == "postgres" || engine == "mysql" {
            d.host = text(&cfg, "host");
            d.port = text(&cfg, "port").parse().unwrap_or(0);
            d.user = text(&cfg, "user");
        }
        d.folder = text(c, "folder");
        d.kind = kind_of(&text(&cfg, "type")).to_string();
        d.read_only = c
            .get("read-only")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if let Some(ssh) = cfg
            .get("handlers")
            .and_then(|h| h.get("ssh_tunnel"))
            .filter(|h| h.get("enabled").and_then(|e| e.as_bool()).unwrap_or(false))
        {
            let p = ssh
                .get("properties")
                .cloned()
                .unwrap_or(serde_json::Value::Null);
            d.ssh_host = text(&p, "host");
            d.ssh_port = text(&p, "port").parse().unwrap_or(0);
            d.ssh_user = text(&ssh.clone(), "user");
            d.ssh_key = text(&p, "keyPath");
        }
        if d.name.is_empty() {
            out.skipped.push(format!("{id}: no name"));
            continue;
        }
        out.defs.push(d);
    }
    out.defs.sort_by_key(|d| d.name.to_ascii_lowercase());
    Ok(out)
}

/// `imported` renamed where a name is taken in `taken` or twice among themselves (`Shop2`...).
pub fn unique_names(imported: Vec<ConnectionDef>, taken: &[String]) -> Vec<ConnectionDef> {
    let mut used: Vec<String> = taken.iter().map(|n| n.to_ascii_lowercase()).collect();
    imported
        .into_iter()
        .map(|mut d| {
            let base = d.name.clone();
            let mut n = 2;
            while used.contains(&d.name.to_ascii_lowercase()) {
                d.name = format!("{base} {n}");
                n += 1;
            }
            used.push(d.name.to_ascii_lowercase());
            d
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
      "folders": {"Team": {}},
      "connections": {
        "postgres-jdbc-1": {"provider": "postgresql", "driver": "postgres-jdbc", "name": "Shop (prod)", "folder": "Team",
          "configuration": {"host": "db.example.com", "port": "5432", "database": "shop", "user": "app", "type": "prod",
            "handlers": {"ssh_tunnel": {"type": "tunnel", "enabled": true, "user": "deploy", "properties": {"host": "bastion", "port": 2222, "keyPath": "/k/id"}}}}},
        "sqlite-1": {"provider": "sqlite", "driver": "sqlite_jdbc", "name": "Notes", "configuration": {"database": "C:/dev/notes.db", "url": "jdbc:sqlite:C:/dev/notes.db", "type": "dev"}},
        "oracle-1": {"provider": "oracle", "driver": "oracle_thin", "name": "Legacy", "configuration": {"host": "x"}},
        "maria": {"provider": "mysql", "driver": "mariaDB", "configuration": {"host": "m", "port": 3307, "database": "d"}, "read-only": true}
      }}"#;

    #[test]
    fn dbeavers_connections_come_across_without_jdbc_or_passwords() {
        let r = import_dbeaver(SAMPLE).unwrap();
        assert_eq!(r.defs.len(), 3, "{r:?}");
        let shop = r.defs.iter().find(|d| d.name == "Shop (prod)").unwrap();
        assert_eq!(
            (
                shop.engine.as_str(),
                shop.host.as_str(),
                shop.port,
                shop.database.as_str(),
                shop.user.as_str()
            ),
            ("postgres", "db.example.com", 5432, "shop", "app")
        );
        assert_eq!(
            (shop.folder.as_str(), shop.kind.as_str()),
            ("Team", "Production")
        );
        assert_eq!(
            (
                shop.ssh_host.as_str(),
                shop.ssh_port,
                shop.ssh_user.as_str(),
                shop.ssh_key.as_str()
            ),
            ("bastion", 2222, "deploy", "/k/id")
        );
        let notes = r.defs.iter().find(|d| d.name == "Notes").unwrap();
        assert_eq!(
            (
                notes.engine.as_str(),
                notes.database.as_str(),
                notes.kind.as_str()
            ),
            ("sqlite", "C:/dev/notes.db", "Development")
        );
        let maria = r.defs.iter().find(|d| d.name == "maria").unwrap();
        assert_eq!(
            (maria.engine.as_str(), maria.port, maria.read_only),
            ("mysql", 3307, true),
            "an unnamed connection takes its id"
        );
        assert_eq!(r.skipped.len(), 1);
        assert!(
            r.skipped[0].starts_with("Legacy: oracle"),
            "{:?}",
            r.skipped
        );
        assert!(
            import_dbeaver("[]").is_err()
                && import_dbeaver("{}").is_err()
                && import_dbeaver("nope").is_err()
        );
    }

    #[test]
    fn imported_names_never_clash() {
        let a = ConnectionDef {
            name: "Shop".into(),
            ..Default::default()
        };
        let b = ConnectionDef {
            name: "shop".into(),
            ..Default::default()
        };
        let out = unique_names(vec![a, b], &["Shop".to_string()]);
        assert_eq!(
            out.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(),
            ["Shop 2", "shop 3"]
        );
    }
}
