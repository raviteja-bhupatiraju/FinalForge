//! Reads what Cargo and rust-analyzer say about a manifest they cannot load, so the IDE can put
//! it on the line instead of in a dialog.  Two spellings exist:
//!
//! * Cargo 1.80 and later: `error: <message>` then ` --> Cargo.toml:7:9`;
//! * older Cargo: ``failed to parse manifest at `<path>` `` with `TOML parse error at line 5, column 3`.

/// A manifest error found in a tool's message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestError {
    /// The manifest as the message spells it (absolute, or relative to the tool's folder).
    pub file: String,
    /// 1-based `(line, column)`, when the message has one.
    pub at: Option<(usize, usize)>,
    pub message: String,
}

fn is_manifest_name(file: &str) -> bool {
    let name = file.rsplit(['/', '\\']).next().unwrap_or(file);
    name.eq_ignore_ascii_case("Cargo.toml") || name.eq_ignore_ascii_case("craw.toml")
}

/// The manifest error in `text`, if it names a manifest.
pub fn manifest_error(text: &str) -> Option<ManifestError> {
    let lines: Vec<&str> = text.lines().collect();
    arrow_form(&lines).or_else(|| parse_error_form(&lines))
}

/// ` --> path:line:column`, with the `error:` line above it.
fn arrow_form(lines: &[&str]) -> Option<ManifestError> {
    let (n, rest) = lines
        .iter()
        .enumerate()
        .find_map(|(n, l)| Some((n, l.trim_start().strip_prefix("--> ")?)))?;
    let mut parts = rest.trim().rsplitn(3, ':');
    let col = parts.next()?.parse().ok()?;
    let line = parts.next()?.parse().ok()?;
    let file = parts.next().filter(|f| is_manifest_name(f))?;
    let message = lines[..n]
        .iter()
        .rev()
        .find_map(|l| {
            Some(
                l[l.rfind("error: ")? + "error: ".len()..]
                    .trim()
                    .to_string(),
            )
        })
        .unwrap_or_default();
    Some(ManifestError {
        file: file.into(),
        at: Some((line, col)),
        message,
    })
}

/// ``failed to parse manifest at `path` `` and, when there, `TOML parse error at line N, column M`.
fn parse_error_form(lines: &[&str]) -> Option<ManifestError> {
    let file = lines.iter().find_map(|l| {
        let (_, rest) = l.split_once("failed to parse manifest at `")?;
        Some(rest.split('`').next()?.to_string())
    })?;
    let toml = lines
        .iter()
        .position(|l| l.contains("TOML parse error at line"));
    let at = toml.and_then(|n| {
        let (_, rest) = lines[n].split_once("at line ")?;
        let (line, col) = rest.split_once(", column ")?;
        Some((line.trim().parse().ok()?, col.trim().parse().ok()?))
    });
    // The explanation follows the line with the `^` marker.
    let message = toml
        .and_then(|n| {
            lines[n..]
                .iter()
                .position(|l| l.trim() == "^" || l.trim_end().ends_with('^'))
        })
        .map(|k| {
            let from = toml.unwrap_or(0) + k + 1;
            lines[from..]
                .iter()
                .map(|l| l.trim())
                .filter(|l| !l.is_empty())
                .collect::<Vec<_>>()
                .join("; ")
        })
        .filter(|m| !m.is_empty())
        .or_else(|| {
            let n = lines.iter().position(|l| l.trim() == "Caused by:")?;
            Some(lines.get(n + 1)?.trim().to_string())
        })
        .unwrap_or_else(|| "the manifest could not be parsed".into());
    Some(ManifestError { file, at, message })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_cargo_prints_the_position_after_an_arrow() {
        let text = "error: string values must be quoted, expected literal string\n --> Cargo.toml:7:9\n  |\n7 | serde = \n  |         ^\n";
        assert_eq!(
            manifest_error(text),
            Some(ManifestError {
                file: "Cargo.toml".into(),
                at: Some((7, 9)),
                message: "string values must be quoted, expected literal string".into(),
            })
        );
    }

    #[test]
    fn rust_analyzer_wraps_cargo_text_and_windows_paths_keep_their_drive() {
        let text = "rust-analyzer failed to load workspace: Failed to read Cargo metadata from Cargo.toml file C:\\p\\Cargo.toml, Some(Version { major: 1 }): Failed to run `cargo metadata`: error: expected `=`\n --> C:\\p\\crates\\a\\Cargo.toml:3:5\n  |\n";
        let e = manifest_error(text).unwrap();
        assert_eq!(
            (e.file.as_str(), e.at),
            ("C:\\p\\crates\\a\\Cargo.toml", Some((3, 5)))
        );
        assert!(e.message.ends_with("expected `=`"), "{}", e.message);
    }

    #[test]
    fn older_cargo_says_toml_parse_error_at_line_and_column() {
        let text = "error: failed to parse manifest at `/w/Cargo.toml`\n\nCaused by:\n  TOML parse error at line 5, column 3\n    |\n  5 | foo = \n    |   ^\n  invalid string\n  expected `\"`, `'`\n";
        let e = manifest_error(text).unwrap();
        assert_eq!((e.file.as_str(), e.at), ("/w/Cargo.toml", Some((5, 3))));
        assert_eq!(e.message, "invalid string; expected `\"`, `'`");
    }

    #[test]
    fn a_manifest_error_without_a_position_has_none() {
        let text = "error: failed to parse manifest at `/w/Cargo.toml`\n\nCaused by:\n  failed to parse the `edition` key\n";
        let e = manifest_error(text).unwrap();
        assert_eq!((e.file.as_str(), e.at), ("/w/Cargo.toml", None));
        assert_eq!(e.message, "failed to parse the `edition` key");
    }

    #[test]
    fn other_messages_and_other_files_are_not_manifest_errors() {
        assert_eq!(manifest_error("proc macro server crashed"), None);
        assert_eq!(manifest_error("error: x\n --> src/main.rs:3:5\n"), None);
    }
}
