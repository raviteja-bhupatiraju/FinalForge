//! Settings in `key = value` lines, whose errors are a `thiserror` enum:
//! each variant has its message (`#[error]`) and, where there is one,
//! the lower-level error that caused it (`#[source]`).
//!
//! ```
//! let s = $ID::Settings::parse("name = demo\nport = 8080\n").unwrap();
//! assert_eq!(s.port, 8080);
//! ```

use std::num::ParseIntError;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use thiserror::Error;

/// What can go wrong reading settings.
#[derive(Debug, Error)]
pub enum SettingsError {
    /// The file could not be read.
    #[error("cannot read {}", .path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// A line that is not `key = value`.
    #[error("line {line}: expected `key = value`, found {text:?}")]
    Syntax { line: usize, text: String },
    /// A key the settings do not have.
    #[error("line {line}: unknown key `{key}`")]
    UnknownKey { line: usize, key: String },
    /// A number that is not one.
    #[error("line {line}: `{key}` must be a whole number")]
    BadNumber {
        line: usize,
        key: String,
        #[source]
        source: ParseIntError,
    },
    /// A required key that is not there.
    #[error("`{0}` is missing")]
    Missing(&'static str),
}

/// The settings: `name` and `port` are required.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub name: String,
    pub port: u16,
    pub workers: u32,
    pub verbose: bool,
}

impl Settings {
    /// Reads the settings file at `path`.
    pub fn load(path: impl AsRef<Path>) -> Result<Settings, SettingsError> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path).map_err(|source| SettingsError::Io { path: path.to_path_buf(), source })?;
        Settings::parse(&text)
    }

    /// Reads settings from text; `#` starts a comment.
    pub fn parse(text: &str) -> Result<Settings, SettingsError> {
        let (mut name, mut port, mut workers, mut verbose) = (None, None, 4, false);
        for (i, raw) in text.lines().enumerate() {
            let line = i + 1;
            let content = raw.split('#').next().unwrap_or_default().trim();
            if content.is_empty() {
                continue;
            }
            let Some((key, value)) = content.split_once('=') else {
                return Err(SettingsError::Syntax { line, text: raw.to_string() });
            };
            let (key, value) = (key.trim(), value.trim());
            match key {
                "name" => name = Some(value.to_string()),
                "port" => port = Some(number(line, key, value)?),
                "workers" => workers = number(line, key, value)?,
                "verbose" => verbose = matches!(value, "true" | "yes" | "1"),
                _ => return Err(SettingsError::UnknownKey { line, key: key.to_string() }),
            }
        }
        Ok(Settings { name: name.ok_or(SettingsError::Missing("name"))?, port: port.ok_or(SettingsError::Missing("port"))?, workers, verbose })
    }
}

fn number<T: FromStr<Err = ParseIntError>>(line: usize, key: &str, value: &str) -> Result<T, SettingsError> {
    value.parse().map_err(|source| SettingsError::BadNumber { line, key: key.to_string(), source })
}

/// `error` and the chain of its causes, one per line: what a program
/// shows its user.
pub fn report(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(c) = cause {
        text.push_str(&format!("\n  caused by: {c}"));
        cause = c.source();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_settings_with_defaults_and_comments() {
        let s = Settings::parse("# a comment\nname = demo\nport = 80  # http\nverbose = yes\n").unwrap();
        assert_eq!(s, Settings { name: "demo".into(), port: 80, workers: 4, verbose: true });
    }

    #[test]
    fn syntax_and_unknown_keys() {
        assert!(matches!(Settings::parse("name demo"), Err(SettingsError::Syntax { line: 1, .. })));
        assert!(matches!(Settings::parse("name = a\ncolour = red"), Err(SettingsError::UnknownKey { line: 2, ref key }) if key == "colour"));
    }

    #[test]
    fn a_bad_number_keeps_its_cause() {
        let e = Settings::parse("name = a\nport = 99999").unwrap_err();
        assert_eq!(e.to_string(), "line 2: `port` must be a whole number");
        let text = report(&e);
        assert!(text.contains("caused by: number too large"), "{text}");
    }

    #[test]
    fn missing_keys() {
        assert_eq!(Settings::parse("port = 1").unwrap_err().to_string(), "`name` is missing");
    }

    #[test]
    fn a_missing_file() {
        let e = Settings::load("no/such/file.conf").unwrap_err();
        assert!(matches!(e, SettingsError::Io { .. }));
        assert!(report(&e).starts_with("cannot read no"));
    }
}
