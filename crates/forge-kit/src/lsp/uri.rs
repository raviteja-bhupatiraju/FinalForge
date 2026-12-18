//! `file:` URI <-> path conversion that round-trips Windows paths.
//!
//! rust-analyzer may answer with URIs spelled differently from the ones we
//! sent (`file:///c%3A/...` vs `file:///C:/...`), so URIs are never compared
//! as strings: everything is turned back into a normalized [`PathBuf`]
//! (uppercase drive letter, backslashes on Windows) and compared with
//! [`same_path`].

use std::path::{Component, Path, PathBuf, Prefix};

use lsp_types::Uri;

/// Converts a filesystem path into a `file:` URI (`file:///C:/x%20y/a.rs`).
///
/// Relative paths are made absolute against the current directory first.
pub fn path_to_uri(path: &Path) -> Uri {
    let s = uri_string(&normalize_path(path));
    s.parse()
        .unwrap_or_else(|_| "file:///".parse().expect("static uri"))
}

/// Converts a `file:` URI back into a normalized path; `None` for other
/// schemes or malformed escapes.
pub fn uri_to_path(uri: &Uri) -> Option<PathBuf> {
    uri_str_to_path(uri.as_str())
}

/// True when both paths name the same file after normalization
/// (case-insensitive on Windows).
pub fn same_path(a: &Path, b: &Path) -> bool {
    path_key(a) == path_key(b)
}

/// The key open documents are stored under: normalized and, on Windows,
/// lowercased so that differently-cased spellings map to one entry.
pub(crate) fn path_key(path: &Path) -> String {
    let s = fold_dots(&normalize_path(path))
        .to_string_lossy()
        .into_owned();
    if cfg!(windows) { s.to_lowercase() } else { s }
}

/// `path` with its `.` and `..` parts folded away by name (`a/../b` is `b`): a comparison key only,
/// since folding `..` before a link would change what it names.
fn fold_dots(path: &Path) -> PathBuf {
    if !path
        .components()
        .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return path.to_path_buf();
    }
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            c => out.push(c.as_os_str()),
        }
    }
    out
}

/// Makes `path` absolute, strips the `\\?\` verbatim prefix, uppercases the
/// drive letter and uses the platform separator.
pub(crate) fn normalize_path(path: &Path) -> PathBuf {
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    if !cfg!(windows) {
        return abs;
    }
    let mut s = abs.to_string_lossy().replace('/', "\\");
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        s = format!(r"\\{rest}");
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        s = rest.to_string();
    }
    let b = s.as_bytes();
    if b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
        s.replace_range(0..1, &(b[0] as char).to_ascii_uppercase().to_string());
    }
    // gopls refuses a folder spelled other than the way Windows spells it ("component A12345~1 is listed by
    // Windows as A12345678": a temp folder, a 8.3 name, another case): the spelling on disk goes to the servers.
    if !s.starts_with(r"\\") {
        s = on_disk_spelling(&s);
    }
    PathBuf::from(s)
}

/// `path` (an absolute Windows path) with every existing part spelled as the file system has it: the long names
/// in place of 8.3 ones, the stored case.  A path that does not exist yet keeps its last parts as given (its
/// folder is spelled).  Remembered (it is asked for on every request about a file).
#[cfg(windows)]
fn on_disk_spelling(path: &str) -> String {
    use std::cell::RefCell;
    use std::collections::HashMap;
    thread_local! {
        static SPELLED: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
    }
    if let Some(known) = SPELLED.with(|m| m.borrow().get(path).cloned()) {
        return known;
    }
    fn spell(p: &Path) -> Option<PathBuf> {
        match std::fs::canonicalize(p) {
            Ok(c) => {
                let s = c.to_string_lossy();
                // A verbatim UNC path (a share) is left as it was.
                if s.starts_with(r"\\?\UNC\") {
                    return None;
                }
                Some(PathBuf::from(
                    s.strip_prefix(r"\\?\").unwrap_or(&s).to_string(),
                ))
            }
            // Not there (yet): its folder, with the name as given.
            Err(_) => {
                let name = p.file_name()?;
                Some(spell(p.parent()?)?.join(name))
            }
        }
    }
    let mut spelled = spell(Path::new(path))
        .map_or_else(|| path.to_string(), |p| p.to_string_lossy().into_owned());
    let b = spelled.as_bytes();
    if b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
        spelled.replace_range(0..1, &(b[0] as char).to_ascii_uppercase().to_string());
    }
    SPELLED.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 4096 {
            m.clear();
        }
        m.insert(path.to_string(), spelled.clone());
    });
    spelled
}

#[cfg(not(windows))]
fn on_disk_spelling(path: &str) -> String {
    path.to_string()
}

fn uri_string(path: &Path) -> String {
    let mut out = String::from("file://");
    if cfg!(windows) {
        let s = path.to_string_lossy().replace('\\', "/");
        let unc = matches!(
            path.components().next(),
            Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..))
        );
        if unc {
            // `//server/share/x` -> authority `server`, path `/share/x`.
            let rest = s.trim_start_matches('/');
            let (host, tail) = rest.split_once('/').unwrap_or((rest, ""));
            out.push_str(host);
            out.push('/');
            encode_into(&mut out, tail);
        } else {
            out.push('/');
            encode_into(&mut out, &s);
        }
    } else {
        encode_into(&mut out, &path.to_string_lossy());
    }
    out
}

/// Percent-encodes everything except unreserved characters, `/` and `:`
/// (the drive colon stays literal, like the `url` crate does).
fn encode_into(out: &mut String, s: &str) {
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/:".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
}

fn decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut bytes = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            bytes.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            bytes.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(bytes).ok()
}

pub(crate) fn uri_str_to_path(uri: &str) -> Option<PathBuf> {
    uri_str_to_path_as(uri, cfg!(windows))
}

/// [`uri_str_to_path`] for Windows (`windows`) or another system, so the Windows spelling is
/// tested everywhere.
fn uri_str_to_path_as(uri: &str, windows: bool) -> Option<PathBuf> {
    // `get`: a multi-byte char in the first bytes is not a file URI (no panic).
    let rest = match uri.get(..7) {
        Some(scheme) if scheme.eq_ignore_ascii_case("file://") => &uri[7..],
        _ => return None,
    };
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let path = decode(path)?;
    let authority = decode(authority)?;
    if !windows {
        return Some(PathBuf::from(path));
    }
    let s = if !authority.is_empty() && !authority.eq_ignore_ascii_case("localhost") {
        format!(r"\\{}{}", authority, path.replace('/', "\\"))
    } else {
        // `/c:/x` or `/c|/x` -> `C:\x`.
        let b = path.as_bytes();
        let p = if b.len() >= 3
            && b[0] == b'/'
            && b[1].is_ascii_alphabetic()
            && (b[2] == b':' || b[2] == b'|')
        {
            let mut p = format!("{}:{}", (b[1] as char).to_ascii_uppercase(), &path[3..]);
            if p.len() == 2 {
                p.push('/');
            }
            p
        } else {
            path
        };
        p.replace('/', "\\")
    };
    Some(PathBuf::from(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// gopls: "invalid workspace folder path ... component A12345~1 is listed by Windows as A12345678": a folder
    /// is sent as the file system spells it (the long name, the stored case), however the IDE was given it.
    #[cfg(windows)]
    #[test]
    fn a_folder_goes_to_the_servers_as_windows_spells_it() {
        let dir = std::env::temp_dir().join(format!(
            "rs-spelling-{}-Mixed Case Folder",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let real = normalize_path(&dir);
        // The same folder spelled in lower case, and by its 8.3 name when it has one: the same text.
        let lower = PathBuf::from(dir.to_string_lossy().to_lowercase());
        assert_eq!(normalize_path(&lower), real, "case");
        assert_eq!(path_to_uri(&lower).as_str(), path_to_uri(&dir).as_str());
        assert!(
            !real.to_string_lossy().contains('~') || !dir.to_string_lossy().contains('~'),
            "{real:?}"
        );
        // A path that does not exist is left as it is.
        let none = Path::new(r"C:\no such folder here\x.rs");
        assert_eq!(
            normalize_path(none),
            PathBuf::from(r"C:\no such folder here\x.rs")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn windows_round_trips() {
        let p = Path::new(r"C:\x y\ünï\日本\a#b%c.rs");
        let uri = path_to_uri(p);
        assert_eq!(
            uri.as_str(),
            "file:///C:/x%20y/%C3%BCn%C3%AF/%E6%97%A5%E6%9C%AC/a%23b%25c.rs"
        );
        assert_eq!(uri_to_path(&uri).unwrap(), p);

        let lower: Uri = "file:///c%3A/x%20y/a.rs".parse().unwrap();
        assert_eq!(uri_to_path(&lower).unwrap(), Path::new(r"C:\x y\a.rs"));
        let plain: Uri = "file:///c:/Code/CCL/src/app.rs".parse().unwrap();
        assert!(same_path(
            &uri_to_path(&plain).unwrap(),
            Path::new(r"c:/code/ccl/SRC/app.rs")
        ));
        assert!(same_path(
            Path::new(r"\\?\C:\a\b.rs"),
            Path::new(r"c:\A\B.rs")
        ));

        let unc = path_to_uri(Path::new(r"\\server\share\d\f.rs"));
        assert_eq!(unc.as_str(), "file://server/share/d/f.rs");
        assert_eq!(
            uri_to_path(&unc).unwrap(),
            Path::new(r"\\server\share\d\f.rs")
        );
    }

    #[test]
    fn windows_uris_read_as_windows_paths_on_any_system() {
        let r = |u: &str| uri_str_to_path_as(u, true).map(|p| p.to_string_lossy().into_owned());
        assert_eq!(
            r("file:///C:/Users/me/My%20proj/a.craw").as_deref(),
            Some(r"C:\Users\me\My proj\a.craw")
        );
        assert_eq!(
            r("file:///c%3A/Users/me/a.craw").as_deref(),
            Some(r"C:\Users\me\a.craw")
        );
        assert_eq!(r("file:///c:/").as_deref(), Some(r"C:\"));
        assert_eq!(r("file://localhost/C:/x").as_deref(), Some(r"C:\x"));
        assert_eq!(
            r("file://server/share/d/f.craw").as_deref(),
            Some(r"\\server\share\d\f.craw")
        );
        assert_eq!(
            r("file:///C:/%C3%BCn%C3%AF/%E6%97%A5.craw").as_deref(),
            Some("C:\\\u{fc}n\u{ef}\\\u{65e5}.craw")
        );
        assert_eq!(
            uri_str_to_path_as("file:///home/me/a%20b.craw", false),
            Some(PathBuf::from("/home/me/a b.craw"))
        );
    }

    #[test]
    fn rejects_non_file_uris() {
        let u: Uri = "untitled:Untitled-1".parse().unwrap();
        assert!(uri_to_path(&u).is_none());
        assert!(uri_str_to_path("file:///bad%zz").is_none());
    }
}
