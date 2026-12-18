//! Files dropped from the desktop arrive as a `text/uri-list` (GTK, Qt, X11, Wayland): one `file://` URI per line,
//! percent-escaped.  [`paths_from_uri_list`] turns that into the paths the application opens, the same on every
//! system, so a drop from a Windows file manager under Wine or a remote desktop reads like a Linux one:
//!
//! | URI | Path |
//! | --- | --- |
//! | `file:///home/ann/my%20file.txt` | `/home/ann/my file.txt` |
//! | `file://localhost/tmp/a` | `/tmp/a` |
//! | `file:///C:/Users/Ann/a%20b.rs` | `C:\Users\Ann\a b.rs` |
//! | `file://server/share/a.txt` | `\\server\share\a.txt` |
//!
//! Lines that are comments (`#`), empty, or not files (`http:`) are skipped.  A line that is already a path
//! (some sources send plain paths, one per line) is kept as it is.

/// The paths a `text/uri-list` holds, in order.
pub fn paths_from_uri_list(list: &str) -> Vec<String> {
    list.split(['\r', '\n', '\0'])
        .filter_map(|line| path_from_uri(line.trim()))
        .collect()
}

/// The path a `file:` URI names; a plain absolute path is returned as it is; `None` for anything else.
pub fn path_from_uri(line: &str) -> Option<String> {
    path_from_uri_with_host(line, local_host_name().as_deref())
}

/// XPLAT-27: this machine's host name (Unix only; `file://<this-host>/path` is a local path there).
fn local_host_name() -> Option<String> {
    #[cfg(not(windows))]
    {
        std::fs::read_to_string("/proc/sys/kernel/hostname")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }
    #[cfg(windows)]
    {
        None
    }
}

fn path_from_uri_with_host(line: &str, local_host: Option<&str>) -> Option<String> {
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let rest = match line.get(..5) {
        Some(s) if s.eq_ignore_ascii_case("file:") => &line[5..],
        _ => return plain_path(line),
    };
    // `file:///path`, `file://host/path`, `file:/path`.
    let (host, path) = match rest.strip_prefix("//") {
        Some(after) => match after.find('/') {
            Some(i) => (&after[..i], &after[i..]),
            None => (after, ""),
        },
        None => ("", rest),
    };
    let decoded = percent_decode(path);
    if decoded.is_empty() {
        return None;
    }
    let host = percent_decode(host);
    if let Some(local) = local_host
        && !host.is_empty()
        && (host.eq_ignore_ascii_case(local)
            || host.eq_ignore_ascii_case(local.split('.').next().unwrap_or(local)))
    {
        return Some(decoded);
    }
    if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
        // `file://server/share/x`: a network path.
        return Some(format!(r"\\{host}{}", decoded.replace('/', r"\")));
    }
    // `/C:/dir/x` and `/C|/dir/x`: a drive.
    let b = decoded.as_bytes();
    if b.len() >= 3 && b[0] == b'/' && b[1].is_ascii_alphabetic() && (b[2] == b':' || b[2] == b'|')
    {
        let rest = &decoded[3..];
        if rest.is_empty() || rest.starts_with('/') {
            return Some(format!(
                "{}:{}",
                b[1].to_ascii_uppercase() as char,
                if rest.is_empty() {
                    r"\".to_string()
                } else {
                    rest.replace('/', r"\")
                }
            ));
        }
    }
    Some(decoded)
}

/// A line that is a path already (`/home/a`, `C:\a`, `\\server\share`).
fn plain_path(line: &str) -> Option<String> {
    let b = line.as_bytes();
    let drive =
        b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/');
    (line.starts_with('/') || line.starts_with(r"\\") || drive).then(|| line.to_string())
}

/// `%XX` escapes decoded as UTF-8 bytes (a malformed escape stays as it is).
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2]))
        {
            out.push(h << 4 | l);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(c: u8) -> Option<u8> {
    (c as char).to_digit(16).map(|d| d as u8)
}

#[cfg(test)]
mod tests {
    // Ticket XPLAT-27.
    #[test]
    fn the_own_host_name_in_a_file_uri_is_a_local_path() {
        assert_eq!(
            super::path_from_uri_with_host("file://box/tmp/a", Some("BOX.lan")).as_deref(),
            Some("/tmp/a")
        );
        assert_eq!(
            super::path_from_uri_with_host("file://other/tmp/a", Some("box")).as_deref(),
            Some(r"\\other\tmp\a")
        );
    }

    use super::*;

    #[test]
    fn linux_uris() {
        assert_eq!(
            path_from_uri("file:///home/ann/my%20file.txt").unwrap(),
            "/home/ann/my file.txt"
        );
        assert_eq!(path_from_uri("file://localhost/tmp/a").unwrap(), "/tmp/a");
        assert_eq!(path_from_uri("FILE:///tmp/a").unwrap(), "/tmp/a");
        assert_eq!(path_from_uri("file:/tmp/a").unwrap(), "/tmp/a");
        assert_eq!(
            path_from_uri("file:///tmp/100%25%20done%23x").unwrap(),
            "/tmp/100% done#x"
        );
    }

    #[test]
    fn unicode_and_malformed_escapes() {
        assert_eq!(
            path_from_uri("file:///tmp/%E6%97%A5%E6%9C%AC.txt").unwrap(),
            "/tmp/日本.txt"
        );
        assert_eq!(path_from_uri("file:///tmp/caf%C3%A9").unwrap(), "/tmp/café");
        assert_eq!(path_from_uri("file:///tmp/a%2").unwrap(), "/tmp/a%2");
        assert_eq!(path_from_uri("file:///tmp/a%zz").unwrap(), "/tmp/a%zz");
        assert_eq!(path_from_uri("file:///tmp/a%").unwrap(), "/tmp/a%");
    }

    #[test]
    fn windows_uris() {
        assert_eq!(
            path_from_uri("file:///C:/Users/Ann/a%20b.rs").unwrap(),
            r"C:\Users\Ann\a b.rs"
        );
        assert_eq!(path_from_uri("file:///c|/x").unwrap(), r"C:\x");
        assert_eq!(path_from_uri("file:///D:/").unwrap(), r"D:\");
        assert_eq!(path_from_uri("file:///D:").unwrap(), r"D:\");
        assert_eq!(
            path_from_uri("file://server/share/a.txt").unwrap(),
            r"\\server\share\a.txt"
        );
        // A unix path that only looks like a drive is not one.
        assert_eq!(path_from_uri("file:///c:x/y").unwrap(), "/c:x/y");
        assert_eq!(path_from_uri(r"C:\Users\a.txt").unwrap(), r"C:\Users\a.txt");
        assert_eq!(
            path_from_uri(r"\\server\share\a").unwrap(),
            r"\\server\share\a"
        );
    }

    #[test]
    fn uri_lists_skip_comments_blank_http_and_relative_entries() {
        let list = "# dropped\r\nfile:///a%20b\r\n\r\nhttp://example.com/x\r\nfile:///c\r\n/plain/path\n\0";
        assert_eq!(paths_from_uri_list(list), vec!["/a b", "/c", "/plain/path"]);
        assert!(paths_from_uri_list("").is_empty());
        assert!(paths_from_uri_list("file://").is_empty());
        assert!(paths_from_uri_list("relative/path").is_empty());
    }
}
