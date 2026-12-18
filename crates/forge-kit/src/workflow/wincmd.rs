//! The one place that quotes for `cmd.exe` (README 4.7: TRUST-21, REMOTE-21, KIT-15, KIT-16, LANG-12).
//!
//! Rust quotes a `Command` argument by the C runtime's rules (`\"`), which `cmd.exe` does not read: a
//! line for `cmd /C` must go through `raw_arg`, and the words inside it need cmd's own quoting.  A word
//! in a batch file also needs `%` doubled.  The functions here are plain text functions so they can be
//! tested on every platform; only [`cmd_c`] touches `CommandExt`.
//!
//! Long lists (Windows ends a command line at 32,767 characters) do not belong on a command line at
//! all: send them on standard input or in a response file (git: `--pathspec-from-file=-`; ssh scripts:
//! stdin; tests: [`chunk_by_len`]).

use std::process::Command;

/// Characters that make a word need quotes for cmd.exe.
const SPECIAL: &[char] = &[
    ' ', '\t', '&', '(', ')', '^', ';', '<', '>', '|', ',', '=', '!', '"', '%',
];

/// `word` as one word of a batch file (or of a line given to `cmd /C`): in quotes, an inner `"` doubled, and
/// `%` doubled (a batch file expands `%` even inside quotes).  Always quotes, so `""` is an empty word.
pub fn batch_quote(word: &str) -> String {
    format!("\"{}\"", word.replace('"', "\"\"").replace('%', "%%"))
}

/// `word` quoted only when it needs it ([`batch_quote`] otherwise untouched).  An empty word is `""`.
pub fn batch_word(word: &str) -> String {
    if word.is_empty() || word.contains(SPECIAL) {
        batch_quote(word)
    } else {
        word.to_string()
    }
}

/// `word` as one argument of a line given to `cmd /C` (not a batch file: `%` cannot be escaped there,
/// so it is left as is).  `Err` when the word contains a `"`, which cmd cannot carry safely.
pub fn cmd_c_word(word: &str) -> Result<String, String> {
    if word.contains('"') {
        return Err(format!(
            "{word}: a double quote cannot be passed through cmd.exe"
        ));
    }
    Ok(if word.is_empty() || word.contains(SPECIAL) {
        format!("\"{word}\"")
    } else {
        word.to_string()
    })
}

/// The whole line `cmd /C` runs for `words` (each quoted by [`cmd_c_word`]), joined by spaces.
pub fn cmd_c_line(words: &[&str]) -> Result<String, String> {
    let quoted: Result<Vec<_>, _> = words.iter().map(|w| cmd_c_word(w)).collect();
    Ok(quoted?.join(" "))
}

/// `cmd /D /S /C "<line>"` with the line passed verbatim (Windows).  On other platforms `sh -c <line>`, so the
/// callers need no `cfg`.  `/S` makes cmd strip exactly the outer quotes added here.
pub fn cmd_c(line: &str) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("cmd");
        c.args(["/D", "/S", "/C"]).raw_arg(format!("\"{line}\""));
        c
    }
    #[cfg(not(windows))]
    {
        let mut c = Command::new("sh");
        c.args(["-c", line]);
        c
    }
}

/// True when `program` is `cmd` / `cmd.exe` and `args` is `["/C", line]`: a shell task, whose line is already cmd's.
pub fn is_cmd_c(program: &std::path::Path, args: &[String]) -> bool {
    program
        .file_stem()
        .is_some_and(|s| s.eq_ignore_ascii_case("cmd"))
        && args.len() == 2
        && args[0].eq_ignore_ascii_case("/C")
}

/// `program args` as a `Command`; a `cmd /C <line>` pair passes the line verbatim on Windows (TRUST-21).
pub fn command_of(program: &std::path::Path, args: &[String]) -> Command {
    #[cfg(windows)]
    if is_cmd_c(program, args) {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new(program);
        c.args(["/D", "/S", "/C"])
            .raw_arg(format!("\"{}\"", args[1]));
        return c;
    }
    let mut c = Command::new(program);
    c.args(args);
    c
}

/// Splits `items` into runs whose summed `len` stays within `max` (a run has at least one item): lists that
/// would make a command line too long are passed in several commands (FEATB-08).
pub fn chunk_by_len<T>(items: &[T], len: impl Fn(&T) -> usize, max: usize) -> Vec<&[T]> {
    let mut out = Vec::new();
    let (mut start, mut sum) = (0, 0);
    for (i, it) in items.iter().enumerate() {
        let l = len(it) + 1;
        if i > start && sum + l > max {
            out.push(&items[start..i]);
            start = i;
            sum = 0;
        }
        sum += l;
    }
    if start < items.len() {
        out.push(&items[start..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_words_quote_what_cmd_reads() {
        assert_eq!(batch_quote("a\"b"), "\"a\"\"b\"");
        assert_eq!(batch_quote("50%"), "\"50%%\"");
        assert_eq!(batch_word("plain"), "plain");
        assert_eq!(batch_word("-DX=a|b"), "\"-DX=a|b\"");
        assert_eq!(batch_word(""), "\"\"");
        assert_eq!(batch_word("C:\\R&D\\x"), "\"C:\\R&D\\x\"");
    }

    #[test]
    fn cmd_c_lines_refuse_a_double_quote() {
        assert_eq!(
            cmd_c_line(&["code", "C:\\a b\\x.rs"]).unwrap(),
            "code \"C:\\a b\\x.rs\""
        );
        assert!(cmd_c_word("a\"b").is_err());
        assert_eq!(cmd_c_word("x&calc").unwrap(), "\"x&calc\"");
    }

    #[test]
    fn a_shell_task_is_recognised() {
        let a = vec!["/c".to_string(), "dir | sort".to_string()];
        assert!(is_cmd_c(std::path::Path::new("cmd"), &a));
        assert!(is_cmd_c(std::path::Path::new("CMD.EXE"), &a));
        assert!(!is_cmd_c(std::path::Path::new("sh"), &a));
        assert!(!is_cmd_c(std::path::Path::new("cmd"), &a[..1]));
    }

    #[test]
    fn chunk_by_len_keeps_order_and_every_item_once() {
        let items: Vec<String> = (0..600).map(|i| format!("{:060}", i)).collect();
        let chunks = chunk_by_len(&items, |s| s.len(), 8000);
        assert!(chunks.len() > 1);
        for c in &chunks {
            assert!(c.iter().map(|s| s.len() + 1).sum::<usize>() <= 8000);
        }
        let all: Vec<&String> = chunks.iter().flat_map(|c| c.iter()).collect();
        assert_eq!(all.len(), 600);
        assert!(all.iter().zip(&items).all(|(a, b)| *a == b));
        assert!(chunk_by_len::<u8>(&[], |_| 1, 10).is_empty());
        assert_eq!(chunk_by_len(&[100usize], |n| *n, 10).len(), 1);
    }
}
