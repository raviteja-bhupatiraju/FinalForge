//! Compiler messages, whatever the language: the Messages pane's rows.
//! Rust's come from cargo's JSON (`designer::build::build_message`);
//! other compilers print lines, which [`parse_build_line`] reads in the
//! two shapes nearly all of them use:
//!
//! ```text
//! src/main.zig:12:5: error: expected ';' after statement     (Zig, GCC, Clang, rustc --short)
//! src\hello.nim(12, 5) Error: undeclared identifier: 'x'     (Nim, MSVC, Free Pascal)
//! ```

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// One compiler message of a build (the IDE's Messages pane).
#[derive(Clone, Debug, PartialEq)]
pub struct BuildMessage {
    /// `error`, `warning`, `note`, ...
    pub level: String,
    pub text: String,
    /// Where it points, made absolute against the project folder.
    pub file: Option<PathBuf>,
    pub line: usize,
    pub column: usize,
    /// The full text rustc renders (with the source excerpt), if any.
    pub detail: String,
}

/// Whether `a` and `b` name the same file (by canonical path when both
/// exist, else case-insensitively on Windows).
pub fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ if cfg!(windows) => a
            .to_string_lossy()
            .eq_ignore_ascii_case(&b.to_string_lossy()),
        _ => a == b,
    }
}

impl BuildMessage {
    pub fn is_error(&self) -> bool {
        self.level.starts_with("error")
    }
}

impl std::fmt::Display for BuildMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.file {
            Some(p) => write!(
                f,
                "{}({},{}): {}: {}",
                p.file_name()
                    .map(|n| n.to_string_lossy())
                    .unwrap_or_default(),
                self.line,
                self.column,
                self.level,
                self.text
            ),
            None => write!(f, "{}: {}", self.level, self.text),
        }
    }
}

/// Turns the byte columns gcc, clang and OCaml print into the editor's character columns by
/// reading the source line.  The files read are kept, so a build's many messages about one file
/// read it once; a file that cannot be read keeps the column as it is.
#[derive(Debug, Default)]
pub struct ByteColumns {
    files: HashMap<PathBuf, Option<Vec<u8>>>,
    /// The columns are display columns (gcc 11 and later: a tab goes to the next multiple of 8, a wide
    /// character counts 2), not bytes.
    pub display: bool,
}

impl ByteColumns {
    /// Files larger than this are not read (the column stays as printed).
    const MAX_FILE: u64 = 16 << 20;
    /// The most files kept at once.
    const MAX_FILES: usize = 64;

    pub fn new() -> Self {
        Self::default()
    }

    /// The 1-based character column of the 1-based byte `column` on 1-based `line` of `file`.
    pub fn char_column(&mut self, file: &Path, line: usize, column: usize) -> usize {
        if column <= 1 || line == 0 {
            return column;
        }
        if !self.files.contains_key(file) {
            if self.files.len() >= Self::MAX_FILES {
                self.files.clear();
            }
            let text = std::fs::metadata(file)
                .ok()
                .filter(|m| m.is_file() && m.len() <= Self::MAX_FILE)
                .and_then(|_| std::fs::read(file).ok());
            self.files.insert(file.to_path_buf(), text);
        }
        match self.files.get(file) {
            Some(Some(text)) => match text.split(|b| *b == b'\n').nth(line - 1) {
                Some(src) if self.display => display_to_char_column(src, column),
                Some(src) => byte_to_char_column(src, column),
                None => column,
            },
            _ => column,
        }
    }

    /// `m`'s column made a character column, when it names a file.
    pub fn fix(&mut self, m: &mut BuildMessage) {
        if let Some(f) = &m.file {
            m.column = self.char_column(f, m.line, m.column);
        }
    }
}

/// The 1-based character column of 1-based byte `column` in the UTF-8 line `src`; a column past
/// the end counts on in bytes, one in the middle of a character points at that character.
pub fn byte_to_char_column(src: &[u8], column: usize) -> usize {
    let off = column.saturating_sub(1);
    let head = &src[..off.min(src.len())];
    let chars = head.iter().filter(|b| (**b & 0xC0) != 0x80).count();
    chars + off.saturating_sub(src.len()) + 1
}

/// The 1-based character column of 1-based display `column` (gcc's default unit since gcc 11: a tab
/// advances to the next multiple of 8, a wide East Asian character or emoji counts 2) in the line `src`;
/// a column past the end counts on one per character.  A line that is not UTF-8 is read as bytes.
pub fn display_to_char_column(src: &[u8], column: usize) -> usize {
    let Ok(text) = std::str::from_utf8(src) else {
        return byte_to_char_column(src, column);
    };
    let text = text.strip_suffix('\r').unwrap_or(text);
    let mut display = 1;
    let mut count = 0;
    for c in text.chars() {
        if display >= column {
            return count + 1;
        }
        display += match c {
            '\t' => 8 - (display - 1) % 8,
            c if is_wide(c) => 2,
            _ => 1,
        };
        count += 1;
    }
    count + column.saturating_sub(display) + 1
}

/// Whether terminals (and gcc) give `c` two columns: the East Asian wide and fullwidth blocks and emoji.
fn is_wide(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x115F | 0x2E80..=0x303E | 0x3041..=0x33FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xA000..=0xA4CF
        | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6
        | 0x1F300..=0x1F64F | 0x1F900..=0x1F9FF | 0x20000..=0x3FFFD)
}

const LEVELS: [&str; 4] = ["error", "warning", "note", "help"];

/// The messages in a compiler's output (`cargo build --message-format=short`:
/// `src\unit1.rs:12:5: error[E0425]: cannot find value ...`), paths made
/// absolute against `dir`.  Progress lines (`Compiling ...`) are skipped.
pub fn parse_build_output(dir: &Path, output: &str) -> Vec<BuildMessage> {
    output
        .lines()
        .filter_map(|l| parse_build_line(dir, l))
        .collect()
}

/// One line of a compiler's output as a message: `path:line:col: level:
/// text`, `level: text` (no location), or `path(line, col) Level: text`
/// (Nim's and MSVC's shape; the level is lowercased).  `None` for any
/// other line.
pub fn parse_build_line(dir: &Path, line: &str) -> Option<BuildMessage> {
    let line = line.trim_end();
    let file_in = |path: &str| {
        let path = Path::new(path.trim());
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            dir.join(path)
        }
    };
    // `level: text` with no location (`error: could not compile ...`).
    if let Some(level) = LEVELS.iter().find(|l| {
        line.strip_prefix(**l)
            .is_some_and(|r| r.starts_with(':') || r.starts_with('['))
    }) {
        let (lv, text) = line.split_once(": ").unwrap_or((line, ""));
        if *level == "warning" && text.contains(") generated ") {
            return None; // "warning: `x` (bin "x") generated 2 warnings"
        }
        return Some(BuildMessage {
            level: lv.to_string(),
            text: text.to_string(),
            file: None,
            line: 0,
            column: 0,
            detail: String::new(),
        });
    }
    // `path:line:col: level: text`
    if let Some((at, level)) = LEVELS
        .iter()
        .filter_map(|l| line.find(&format!(": {l}")).map(|i| (i, *l)))
        .min_by_key(|(i, _)| *i)
    {
        let mut loc = line[..at].rsplitn(3, ':');
        if let (Some(col), Some(ln), Some(path)) = (loc.next(), loc.next(), loc.next())
            && let (Ok(col), Ok(ln)) = (col.trim().parse::<usize>(), ln.trim().parse::<usize>())
        {
            let rest = &line[at + 2..];
            let (lv, text) = rest.split_once(": ").unwrap_or((level, rest));
            return Some(BuildMessage {
                level: lv.to_string(),
                text: text.to_string(),
                file: Some(file_in(path)),
                line: ln,
                column: col,
                detail: String::new(),
            });
        }
        // KIT-27: `path:line: level: text` (no column; a drive letter is not a path).
        if let Some((path, ln)) = line[..at].rsplit_once(':')
            && let Ok(ln) = ln.trim().parse::<usize>()
            && !path.trim().is_empty()
            && !(path.trim().len() == 1 && path.trim().chars().all(|c| c.is_ascii_alphabetic()))
        {
            let rest = &line[at + 2..];
            let (lv, text) = rest.split_once(": ").unwrap_or((level, rest));
            return Some(BuildMessage {
                level: lv.to_string(),
                text: text.to_string(),
                file: Some(file_in(path)),
                line: ln,
                column: 0,
                detail: String::new(),
            });
        }
    }
    // `path(line, col) Level: text` (also `path(line): level ...`): the
    // first `(numbers)` followed by a level, so a path may hold
    // parentheses (`C:\Program Files (x86)\...`).
    for (open, _) in line.match_indices('(') {
        let Some(close) = line[open..].find(')').map(|c| open + c) else {
            break;
        };
        let mut nums = line[open + 1..close]
            .split(',')
            .map(|n| n.trim().parse::<usize>());
        let Some(Ok(ln)) = nums.next() else { continue };
        let col = nums.next().and_then(Result::ok).unwrap_or(0);
        let rest = line[close + 1..]
            .trim_start()
            .trim_start_matches(':')
            .trim_start();
        let word: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphabetic())
            .collect();
        let level = word.to_ascii_lowercase();
        if open == 0
            || !matches!(
                level.as_str(),
                "error" | "warning" | "note" | "hint" | "fatal"
            )
        {
            continue;
        }
        let text = rest[word.len()..]
            .trim_start_matches([':', ' '])
            .to_string();
        let level = if level == "fatal" {
            "error".to_string()
        } else {
            level
        };
        return Some(BuildMessage {
            level,
            text,
            file: Some(file_in(&line[..open])),
            line: ln,
            column: col,
            detail: String::new(),
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_without_a_column_are_messages() {
        let dir = Path::new("proj");
        let m = parse_build_line(dir, "src/a.c:12: error: boom").unwrap();
        assert_eq!((m.line, m.column), (12, 0));
        assert_eq!(m.text, "boom");
        let m = parse_build_line(dir, "C:\\x\\a.c:12: warning: w").unwrap();
        assert!(m.file.unwrap().to_string_lossy().ends_with("x\\a.c"));
        assert_eq!(m.line, 12);
        assert!(parse_build_line(dir, "C: error: nothing").is_none_or(|m| m.file.is_none()));
    }

    #[test]
    fn build_messages_are_parsed() {
        let dir = Path::new("proj");
        let out = "   Compiling app v0.1.0 (C:\\proj)\n\
                   src\\unit1.rs:12:5: error[E0425]: cannot find value `x` in this scope\n\
                   src/main.rs:3:9: warning: unused variable: `y`\n\
                   warning: `app` (bin \"app\") generated 1 warning\n\
                   error: could not compile `app` (bin \"app\") due to 1 previous error\n";
        let m = parse_build_output(dir, out);
        assert_eq!(m.len(), 3, "{m:?}");
        assert_eq!(
            (m[0].level.as_str(), m[0].line, m[0].column),
            ("error[E0425]", 12, 5)
        );
        assert_eq!(m[0].file, Some(dir.join("src\\unit1.rs")));
        assert!(m[0].is_error() && !m[1].is_error() && m[2].is_error());
        assert_eq!(m[1].text, "unused variable: `y`");
        assert_eq!(m[2].file, None);
        assert_eq!(
            m[0].to_string(),
            "unit1.rs(12,5): error[E0425]: cannot find value `x` in this scope".replace(
                "unit1.rs",
                &dir.join("src\\unit1.rs")
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
            )
        );
    }

    #[test]
    fn other_compilers_messages_are_parsed() {
        let dir = Path::new("proj");
        let zig = parse_build_line(
            dir,
            "src/main.zig:12:5: error: expected ';' after statement",
        )
        .unwrap();
        assert_eq!(
            (zig.level.as_str(), zig.line, zig.column, zig.text.as_str()),
            ("error", 12, 5, "expected ';' after statement")
        );
        assert_eq!(zig.file, Some(dir.join("src/main.zig")));
        let nim =
            parse_build_line(dir, "src/hello.nim(7, 3) Error: undeclared identifier: 'x'").unwrap();
        assert_eq!(
            (nim.level.as_str(), nim.line, nim.column, nim.text.as_str()),
            ("error", 7, 3, "undeclared identifier: 'x'")
        );
        assert!(nim.is_error());
        let hint = parse_build_line(
            dir,
            "/abs/a.nim(1, 1) Hint: 'y' is declared but not used [XDeclaredButNotUsed]",
        )
        .unwrap();
        assert_eq!(
            (hint.level.as_str(), hint.file.as_deref()),
            ("hint", Some(Path::new("/abs/a.nim")))
        );
        // Windows paths: a drive letter, spaces, parentheses.
        let w = parse_build_line(
            dir,
            r"C:\Users\Jo Smith\p\src\main.zig:12:5: error: expected ';'",
        )
        .unwrap();
        assert_eq!(
            (
                w.file
                    .as_deref()
                    .is_some_and(|f| f.ends_with(r"C:\Users\Jo Smith\p\src\main.zig")),
                w.line,
                w.column
            ),
            (true, 12, 5)
        );
        let w = parse_build_line(
            dir,
            r"C:\Program Files (x86)\p (2)\unit1.nim(8, 25) Error: undeclared identifier: 'x'",
        )
        .unwrap();
        assert_eq!(
            (
                w.file
                    .as_deref()
                    .is_some_and(|f| f.ends_with(r"C:\Program Files (x86)\p (2)\unit1.nim")),
                w.line,
                w.column,
                w.level.as_str()
            ),
            (true, 8, 25, "error")
        );
        let msvc = parse_build_line(
            dir,
            r"C:\p\nimcache\@munit1.nim.c(120): error C2065: 'x': undeclared identifier",
        )
        .unwrap();
        assert_eq!((msvc.line, msvc.level.as_str()), (120, "error"));
        for noise in [
            "Hint: used config file '/etc/nim/nim.cfg' [Conf]",
            "install",
            "CC: stdlib_system.nim",
            "Success (12 lines compiled)",
            "foo(bar) baz",
        ] {
            assert_eq!(parse_build_line(dir, noise), None, "{noise}");
        }
    }

    #[test]
    fn display_columns_become_char_columns() {
        // gcc: a tab goes to column 9, `\u{e9}` is one column, `\u{4e2d}` two.
        assert_eq!(display_to_char_column(b"\tx", 9), 2);
        assert_eq!(display_to_char_column("\u{e9}\u{e9}x".as_bytes(), 3), 3);
        assert_eq!(display_to_char_column("\u{4e2d}x".as_bytes(), 3), 2);
        assert_eq!(display_to_char_column(b"ab\r", 5), 5);
        assert_eq!(display_to_char_column(b"abc", 1), 1);
    }

    #[test]
    fn byte_columns_become_char_columns() {
        let src = "let s = \"\u{e9}t\u{e9}\" + x".as_bytes();
        // `x` is at byte 18 (column 19) but character 16 (column 17): each `\u{e9}` is two bytes.
        assert_eq!(byte_to_char_column(src, 19), 17);
        assert_eq!(byte_to_char_column(src, 1), 1);
        assert_eq!(byte_to_char_column(b"abc", 3), 3);
        assert_eq!(byte_to_char_column(b"abc", 6), 6);
        let dir = std::env::temp_dir().join(format!("ff-bytecol-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.ml");
        std::fs::write(&file, "(* first *)\nlet \u{3bb} = \u{65e5}\u{672c} + y\n").unwrap();
        let mut cols = ByteColumns::new();
        // `y` on line 2: bytes `let ` 4 + 2 + ` = ` 3 + 6 + ` + ` 3 = 18, so byte column 19; characters 4+1+3+2+3 = 13, column 14.
        assert_eq!(cols.char_column(&file, 2, 19), 14);
        assert_eq!(cols.char_column(&file, 1, 5), 5);
        let mut m = BuildMessage {
            level: "error".into(),
            text: String::new(),
            file: Some(file.clone()),
            line: 2,
            column: 19,
            detail: String::new(),
        };
        cols.fix(&mut m);
        assert_eq!(m.column, 14);
        assert_eq!(cols.char_column(&dir.join("missing.ml"), 1, 9), 9);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
