//! What a link in a reply points at.

/// Where a link goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkKind {
    /// `http`, `https` or `mailto`: for the browser.
    Web,
    /// A file (a path, relative or absolute; `file:` URLs and
    /// `path:line[:col]` and `path#Lline` references): for the editor.
    File {
        path: String,
        line: Option<usize>,
        col: Option<usize>,
    },
    /// `#anchor`: nothing to open.
    Anchor,
    /// `javascript:`, `data:` and every other scheme: never opened.
    Blocked,
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(h), Some(l)) = (
                (b[i + 1] as char).to_digit(16),
                (b[i + 2] as char).to_digit(16),
            )
        {
            out.push((h * 16 + l) as u8);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Splits `path:12`, `path:12:3` and `path#L12` / `path#L12-L20`.
fn split_position(s: &str) -> (String, Option<usize>, Option<usize>) {
    if let Some((p, frag)) = s.rsplit_once('#') {
        let f = frag.strip_prefix('L').or_else(|| frag.strip_prefix('l'));
        if let Some(f) = f {
            let n = f.split(['-', ':', 'C']).next().unwrap_or("");
            if let Ok(line) = n.parse::<usize>() {
                return (p.to_string(), Some(line), None);
            }
        }
    }
    let parts: Vec<&str> = s.rsplitn(3, ':').collect();
    // `rsplitn` yields from the right: col, line, rest -- or line, rest.
    if parts.len() == 3
        && let (Ok(c), Ok(l)) = (parts[0].parse::<usize>(), parts[1].parse::<usize>())
    {
        // `C:` alone must not be taken for a position.
        if !parts[2].is_empty() {
            return (parts[2].to_string(), Some(l), Some(c));
        }
    }
    if parts.len() >= 2
        && let Ok(l) = parts[0].parse::<usize>()
        && !parts[1].is_empty()
        && !(parts.len() == 2
            && parts[1].len() == 1
            && parts[1].chars().all(|c| c.is_ascii_alphabetic()))
    {
        let rest = s[..s.len() - parts[0].len() - 1].to_string();
        return (rest, Some(l), None);
    }
    (s.to_string(), None, None)
}

/// Sorts a link's target.
pub fn classify_link(url: &str) -> LinkKind {
    let u = url.trim();
    if u.is_empty() {
        return LinkKind::Blocked;
    }
    if u.starts_with('#') {
        return LinkKind::Anchor;
    }
    let lower = u.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")
    {
        return LinkKind::Web;
    }
    if let Some(rest) = lower.strip_prefix("file:") {
        let _ = rest;
        let raw = &u[5..];
        let raw = match raw.strip_prefix("//") {
            Some(r) => {
                // `file://host/share`: a remote authority is never a local file.
                let authority = r.split('/').next().unwrap_or("");
                if !authority.is_empty() && !authority.eq_ignore_ascii_case("localhost") {
                    return LinkKind::Blocked;
                }
                if authority.is_empty() {
                    r
                } else {
                    &r[authority.len()..]
                }
            }
            None => raw,
        };
        // `file:///C:/x` keeps its drive; `file:///home/x` its root.
        let raw = if raw.len() > 2 && raw.starts_with('/') && raw.as_bytes()[2] == b':' {
            &raw[1..]
        } else {
            raw
        };
        let (path, line, col) = split_position(&percent_decode(raw));
        if path.starts_with("\\\\")
            || path.starts_with("//")
            || path
                .strip_prefix('/')
                .is_some_and(|p| p.starts_with("\\\\"))
        {
            return LinkKind::Blocked;
        }
        return LinkKind::File { path, line, col };
    }
    // A Windows drive path.
    let b = u.as_bytes();
    let drive = b.len() >= 3
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && (b[2] == b'\\' || b[2] == b'/');
    if !drive {
        // A scheme: letters, digits, + - . then a colon.
        if let Some(i) = u.find(':') {
            let scheme = &u[..i];
            let looks_scheme = !scheme.is_empty()
                && scheme
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphabetic())
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
            let after = &u[i + 1..];
            let position = !after.is_empty()
                && after.chars().next().is_some_and(|c| c.is_ascii_digit())
                && after.split(':').all(|p| p.parse::<usize>().is_ok());
            if looks_scheme && !position && !scheme.contains('.') && !scheme.contains('/') {
                return LinkKind::Blocked;
            }
        }
    }
    let (path, line, col) = split_position(&percent_decode(u));
    if path.is_empty() || path.starts_with("\\\\") || path.starts_with("//") {
        return LinkKind::Blocked;
    }
    LinkKind::File { path, line, col }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(p: &str, l: Option<usize>, c: Option<usize>) -> LinkKind {
        LinkKind::File {
            path: p.into(),
            line: l,
            col: c,
        }
    }

    #[test]
    fn schemes_are_sorted() {
        assert_eq!(classify_link("https://example.com/a"), LinkKind::Web);
        assert_eq!(classify_link("HTTP://x"), LinkKind::Web);
        assert_eq!(classify_link("mailto:a@b.c"), LinkKind::Web);
        assert_eq!(classify_link("javascript:alert(1)"), LinkKind::Blocked);
        assert_eq!(classify_link("JaVaScRiPt:alert(1)"), LinkKind::Blocked);
        assert_eq!(
            classify_link("data:text/html;base64,AAAA"),
            LinkKind::Blocked
        );
        assert_eq!(classify_link("vbscript:x"), LinkKind::Blocked);
        assert_eq!(classify_link("ftp://host/f"), LinkKind::Blocked);
        for u in [
            "\\\\host\\share\\a.rs",
            "//host/share/a.rs",
            "file://host/share/a.rs",
            "file:///%5C%5Chost/share",
        ] {
            assert_eq!(classify_link(u), LinkKind::Blocked, "EDITOR-25 {u}");
        }
        assert!(matches!(
            classify_link("file://localhost/home/u/a.rs"),
            LinkKind::File { .. }
        ));
        assert_eq!(classify_link("#section"), LinkKind::Anchor);
        assert_eq!(classify_link(""), LinkKind::Blocked);
    }

    #[test]
    fn paths_and_positions() {
        assert_eq!(
            classify_link("src/main.rs"),
            file("src/main.rs", None, None)
        );
        assert_eq!(
            classify_link("src/main.rs:42"),
            file("src/main.rs", Some(42), None)
        );
        assert_eq!(
            classify_link("src/main.rs:42:7"),
            file("src/main.rs", Some(42), Some(7))
        );
        assert_eq!(
            classify_link("src/main.rs#L42"),
            file("src/main.rs", Some(42), None)
        );
        assert_eq!(
            classify_link("src/main.rs#L42-L50"),
            file("src/main.rs", Some(42), None)
        );
        assert_eq!(
            classify_link("C:\\Code\\a.rs"),
            file("C:\\Code\\a.rs", None, None)
        );
        assert_eq!(
            classify_link("C:\\Code\\a.rs:9"),
            file("C:\\Code\\a.rs", Some(9), None)
        );
        assert_eq!(
            classify_link("C:/Code/a.rs:9:2"),
            file("C:/Code/a.rs", Some(9), Some(2))
        );
        assert_eq!(
            classify_link("file:///home/u/a.rs:3"),
            file("/home/u/a.rs", Some(3), None)
        );
        assert_eq!(
            classify_link("file:///C:/Code/a%20b.rs"),
            file("C:/Code/a b.rs", None, None)
        );
        assert_eq!(
            classify_link("./docs/readme.md"),
            file("./docs/readme.md", None, None)
        );
    }
}
