//! Links in terminal text: `path:line[:col]` (rustc, gcc, zig, go,
//! TypeScript), `path(line[,col])` (MSVC, Nim, C#), Python's `File "path",
//! line N`, and `http(s)://` URLs.

use unicode_width::UnicodeWidthChar;

/// A link found in a line of text; columns are character indexes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TermLink {
    pub start: usize,
    pub end: usize,
    /// The path or URL.
    pub target: String,
    /// 1-based; 0 when the link names no line.
    pub line: u32,
    pub col: u32,
    pub url: bool,
}

fn path_char(c: char) -> bool {
    c.is_alphanumeric()
        || matches!(c, '_' | '.' | '/' | '\\' | '-' | '~' | '+' | '@' | '$')
        // An accent after its letter.
        || c.width() == Some(0)
}

/// A plausible file name: an extension or a directory part, and not only
/// dots and digits (`1.2.3` is a version).
fn plausible_path(p: &str) -> bool {
    let p = p.trim_end_matches(['.', ',']);
    if p.is_empty() || p.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return false;
    }
    let name = p.rsplit(['/', '\\']).next().unwrap_or(p);
    let has_ext = name.rfind('.').is_some_and(|i| {
        i > 0 && i + 1 < name.len() && name[i + 1..].chars().all(|c| c.is_alphanumeric())
    });
    has_ext || (p.contains(['/', '\\']) && !p.ends_with(['/', '\\']))
}

/// Digits at `chars[i..]`: the number and where they end.
fn number(chars: &[char], i: usize) -> Option<(u32, usize)> {
    let mut j = i;
    let mut v: u32 = 0;
    while j < chars.len() && chars[j].is_ascii_digit() {
        v = v
            .saturating_mul(10)
            .saturating_add(chars[j] as u32 - '0' as u32);
        j += 1;
    }
    (j > i).then_some((v, j))
}

/// The links in `line`.
pub fn find_links(line: &str) -> Vec<TermLink> {
    let chars: Vec<char> = line.chars().collect();
    let n = chars.len();
    let mut out: Vec<TermLink> = Vec::new();
    let text = |a: usize, b: usize| -> String { chars[a..b].iter().collect() };
    // (Compared in place: this runs on every mouse move with Ctrl held.)
    let starts_with = |i: usize, p: &str| {
        p.chars()
            .enumerate()
            .all(|(k, c)| chars.get(i + k) == Some(&c))
    };
    // URLs first: they would read as paths.
    let mut i = 0;
    while i < n {
        if chars[i] == 'h'
            && (starts_with(i, "https://") || starts_with(i, "http://"))
            && (i == 0 || !chars[i - 1].is_alphanumeric())
        {
            let mut j = i;
            while j < n
                && !chars[j].is_whitespace()
                && !matches!(chars[j], '"' | '\'' | '<' | '>' | '`')
            {
                j += 1;
            }
            while j > i && matches!(chars[j - 1], '.' | ',' | ')' | ']' | ';' | ':') {
                j -= 1;
            }
            out.push(TermLink {
                start: i,
                end: j,
                target: text(i, j),
                line: 0,
                col: 0,
                url: true,
            });
            i = j;
            continue;
        }
        i += 1;
    }
    let in_url =
        |k: usize, out: &Vec<TermLink>| out.iter().any(|l| l.url && k >= l.start && k < l.end);
    // Python: File "path", line N
    let mut search = 0;
    while search < n {
        let tail = text(search, n);
        let Some(off) = tail.find("File \"") else {
            break;
        };
        let at = search + tail[..off].chars().count() + 6;
        let Some(close) = (at..n).find(|&k| chars[k] == '"') else {
            break;
        };
        if starts_with(close, "\", line ") {
            let skip = close + 8;
            if let Some((ln, end)) = number(&chars, skip) {
                out.push(TermLink {
                    start: at,
                    end: close,
                    target: text(at, close),
                    line: ln,
                    col: 0,
                    url: false,
                });
                search = end;
                continue;
            }
        }
        search = close + 1;
    }
    // path:line[:col] and path(line[,col]).
    let mut i = 0;
    while i < n {
        let boundary = i == 0
            || matches!(
                chars[i - 1],
                ' ' | '\t' | '"' | '\'' | '(' | '[' | '<' | '=' | ',' | '`' | '>' | '|'
            );
        if !boundary || in_url(i, &out) || out.iter().any(|l| i >= l.start && i < l.end) {
            i += 1;
            continue;
        }
        let start = i;
        let mut j = i;
        // A drive letter.
        if j + 2 < n
            && chars[j].is_ascii_alphabetic()
            && chars[j + 1] == ':'
            && matches!(chars[j + 2], '\\' | '/')
        {
            j += 2;
        }
        while j < n && path_char(chars[j]) {
            j += 1;
        }
        let path = text(start, j);
        if j > start && j < n && plausible_path(&path) {
            if chars[j] == ':' {
                if let Some((ln, k)) = number(&chars, j + 1) {
                    let (col, end) = match (k < n && chars[k] == ':')
                        .then(|| number(&chars, k + 1))
                        .flatten()
                    {
                        Some((c, e)) => (c, e),
                        None => (0, k),
                    };
                    out.push(TermLink {
                        start,
                        end,
                        target: path,
                        line: ln,
                        col,
                        url: false,
                    });
                    i = end;
                    continue;
                }
            } else if chars[j] == '('
                && let Some((ln, k)) = number(&chars, j + 1)
            {
                let mut c0 = k + 1;
                while c0 < n && chars[c0] == ' ' {
                    c0 += 1;
                }
                let (col, k) = match (k < n && chars[k] == ',')
                    .then(|| number(&chars, c0))
                    .flatten()
                {
                    Some((c, e)) => (c, e),
                    None => (0, k),
                };
                if k < n && chars[k] == ')' {
                    out.push(TermLink {
                        start,
                        end: k + 1,
                        target: path,
                        line: ln,
                        col,
                        url: false,
                    });
                    i = k + 1;
                    continue;
                }
            }
        }
        i = j.max(i + 1);
    }
    out.sort_by_key(|l| l.start);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(s: &str) -> (String, u32, u32) {
        let l = find_links(s);
        assert_eq!(l.len(), 1, "{s:?}: {l:?}");
        (l[0].target.clone(), l[0].line, l[0].col)
    }

    #[test]
    fn compiler_locations() {
        assert_eq!(one("  --> src/main.rs:12:5"), ("src/main.rs".into(), 12, 5));
        assert_eq!(one("src\\lib.rs:3: error"), ("src\\lib.rs".into(), 3, 0));
        assert_eq!(
            one("C:\\code\\app\\main.zig:10:3: error: expected ';'"),
            ("C:\\code\\app\\main.zig".into(), 10, 3)
        );
        assert_eq!(
            one("app.nim(7, 3) Error: undeclared identifier"),
            ("app.nim".into(), 7, 3)
        );
        assert_eq!(
            one("main.cpp(42,7): error C2065"),
            ("main.cpp".into(), 42, 7)
        );
        assert_eq!(
            one("  File \"/tmp/x.py\", line 4, in <module>"),
            ("/tmp/x.py".into(), 4, 0)
        );
    }

    #[test]
    fn urls_and_non_links() {
        let l = find_links("see https://doc.rust-lang.org/std/vec. now");
        assert_eq!(
            (l.len(), l[0].target.as_str(), l[0].url),
            (1, "https://doc.rust-lang.org/std/vec", true)
        );
        assert!(find_links("version 1.2.3:4 and 12:30").is_empty());
        assert!(find_links("http://localhost:8080/x").iter().all(|l| l.url));
        let l = find_links("a.rs:1 b.rs:2");
        assert_eq!(
            l.iter().map(|l| (l.start, l.end)).collect::<Vec<_>>(),
            [(0, 6), (7, 13)]
        );
    }
}
