//! Lints: Clippy's diagnostics, their machine-applicable suggestions as
//! fixes the editor can apply, the documentation of a lint, and
//! rust-analyzer's check command (`check` or `clippy` on save).

use std::path::{Path, PathBuf};
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};

use cargo_metadata::diagnostic::{Applicability, Diagnostic};

static CLIPPY_ON_SAVE: AtomicBool = AtomicBool::new(false);
static EXTRA_ARGS: RwLock<String> = RwLock::new(String::new());

/// rust-analyzer's check command: `clippy` when "Clippy on save" is on.
pub fn check_command() -> &'static str {
    if CLIPPY_ON_SAVE.load(Ordering::Relaxed) {
        "clippy"
    } else {
        "check"
    }
}

/// The arguments after `--` of every Clippy run (`-W clippy::pedantic`).
pub fn extra_args() -> Vec<String> {
    crate::cmdline::split_args(&EXTRA_ARGS.read().unwrap())
}

/// rust-analyzer's `check.extraArgs`: the lint arguments after `--` when
/// it checks with Clippy.
pub fn check_extra_args() -> Vec<String> {
    let extra = extra_args();
    if check_command() != "clippy" || extra.is_empty() {
        return Vec::new();
    }
    std::iter::once("--".to_string()).chain(extra).collect()
}

/// Sets what [`check_command`] and [`extra_args`] answer; `true` when
/// that changed.
pub fn configure(clippy_on_save: bool, extra: &str) -> bool {
    let was = CLIPPY_ON_SAVE.swap(clippy_on_save, Ordering::Relaxed);
    let mut e = EXTRA_ARGS.write().unwrap();
    let changed = was != clippy_on_save || *e != extra.trim();
    *e = extra.trim().to_string();
    changed
}

/// The page of a lint (`clippy::needless_return`, `unused_variables`,
/// `E0308`); `None` for codes with no page.
pub fn docs_url(code: &str) -> Option<String> {
    let c = code.trim().trim_start_matches('[').trim_end_matches(']');
    if let Some(l) = c.strip_prefix("clippy::") {
        return Some(format!(
            "https://rust-lang.github.io/rust-clippy/master/index.html#{l}"
        ));
    }
    if c.len() == 5 && c.starts_with('E') && c[1..].chars().all(|d| d.is_ascii_digit()) {
        return Some(format!("https://doc.rust-lang.org/error_codes/{c}.html"));
    }
    if !c.is_empty() && c.chars().all(|ch| ch.is_ascii_lowercase() || ch == '_') {
        return Some(format!(
            "https://doc.rust-lang.org/rustc/lints/listing/index.html#{}",
            c.replace('_', "-")
        ));
    }
    None
}

/// One replacement of a fix, in the file's text before any fix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replacement {
    /// 1-based lines, 1-based columns in characters (rustc's).
    pub line_start: usize,
    pub col_start: usize,
    pub line_end: usize,
    pub col_end: usize,
    pub byte_start: usize,
    pub byte_end: usize,
    pub text: String,
}

/// A machine-applicable suggestion: all its replacements go together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fix {
    pub file: PathBuf,
    /// The lint (`clippy::needless_return`) or empty.
    pub code: String,
    pub message: String,
    pub replacements: Vec<Replacement>,
}

/// The machine-applicable fixes of `d` (paths made absolute against
/// `root`).
pub fn fixes_of(root: &Path, d: &Diagnostic) -> Vec<Fix> {
    let code = d.code.as_ref().map(|c| c.code.clone()).unwrap_or_default();
    let mut out = Vec::new();
    for (msg, spans) in std::iter::once((&d.message, &d.spans))
        .chain(d.children.iter().map(|c| (&c.message, &c.spans)))
    {
        let reps: Vec<_> = spans
            .iter()
            .filter(|s| {
                s.suggested_replacement.is_some()
                    && matches!(
                        s.suggestion_applicability,
                        Some(Applicability::MachineApplicable)
                    )
            })
            .collect();
        if reps.is_empty() {
            continue;
        }
        // A suggestion's parts are in one file.
        let file = abs(root, &reps[0].file_name);
        if reps.iter().any(|s| abs(root, &s.file_name) != file) {
            continue;
        }
        out.push(Fix {
            file,
            code: code.clone(),
            message: format!("{}: {msg}", d.message),
            replacements: reps
                .iter()
                .map(|s| Replacement {
                    line_start: s.line_start,
                    col_start: s.column_start,
                    line_end: s.line_end,
                    col_end: s.column_end,
                    byte_start: s.byte_start as usize,
                    byte_end: s.byte_end as usize,
                    text: s.suggested_replacement.clone().unwrap_or_default(),
                })
                .collect(),
        });
    }
    out
}

fn abs(root: &Path, f: &str) -> PathBuf {
    let p = Path::new(f);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        root.join(p)
    }
}

/// The fixes that can go together: in order, each one that overlaps none
/// taken before it (and duplicates once).
pub fn compatible(fixes: &[Fix]) -> Vec<&Fix> {
    let mut taken: Vec<&Fix> = Vec::new();
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for f in fixes {
        if taken.iter().any(|t| t.replacements == f.replacements) {
            continue;
        }
        let overlaps = f.replacements.iter().any(|r| {
            ranges.iter().any(|(s, e)| {
                r.byte_start < *e && *s < r.byte_end
                    || (r.byte_start == r.byte_end && r.byte_start == *s)
            })
        });
        if overlaps {
            continue;
        }
        ranges.extend(f.replacements.iter().map(|r| (r.byte_start, r.byte_end)));
        taken.push(f);
    }
    taken
}

/// `text` with `fixes` applied (by byte offsets): the new text and how
/// many fixes went in.
pub fn apply_to_text(text: &str, fixes: &[Fix]) -> (String, usize) {
    let ok = compatible(fixes);
    let mut reps: Vec<&Replacement> = ok
        .iter()
        .flat_map(|f| f.replacements.iter())
        .filter(|r| {
            r.byte_end <= text.len()
                && text.is_char_boundary(r.byte_start)
                && text.is_char_boundary(r.byte_end)
        })
        .collect();
    reps.sort_by_key(|r| std::cmp::Reverse(r.byte_start));
    let mut out = text.to_string();
    for r in reps {
        out.replace_range(r.byte_start..r.byte_end, &r.text);
    }
    (out, ok.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIAG: &str = r#"{"$message_type":"diagnostic","message":"unneeded `return` statement","code":{"code":"clippy::needless_return","explanation":null},"level":"warning","spans":[{"file_name":"src/lib.rs","byte_start":30,"byte_end":39,"line_start":2,"line_end":2,"column_start":5,"column_end":14,"is_primary":true,"text":[],"label":null,"suggested_replacement":null,"suggestion_applicability":null,"expansion":null}],"children":[{"message":"remove `return`","code":null,"level":"help","spans":[{"file_name":"src/lib.rs","byte_start":30,"byte_end":39,"line_start":2,"line_end":2,"column_start":5,"column_end":14,"is_primary":true,"text":[],"label":null,"suggested_replacement":"1","suggestion_applicability":"MachineApplicable","expansion":null}],"children":[],"rendered":null}],"rendered":"warning: unneeded"}"#;

    #[test]
    fn machine_applicable_suggestions_become_fixes() {
        let d: Diagnostic = serde_json::from_str(DIAG).unwrap();
        let fixes = fixes_of(Path::new("/p"), &d);
        assert_eq!(fixes.len(), 1);
        let f = &fixes[0];
        assert_eq!(f.code, "clippy::needless_return");
        assert_eq!(f.file, Path::new("/p").join("src/lib.rs"));
        assert_eq!(
            (
                f.replacements[0].line_start,
                f.replacements[0].col_start,
                f.replacements[0].text.as_str()
            ),
            (2, 5, "1")
        );
        let text = "pub fn f() -> i32 {\n    return 1;\n}\n";
        // bytes 30..39 are not this text's; make one that fits.
        let start = text.find("return 1").unwrap();
        let mut g = f.clone();
        g.replacements[0].byte_start = start;
        g.replacements[0].byte_end = start + "return 1".len();
        let (out, n) = apply_to_text(text, &[g.clone(), g.clone()]);
        assert_eq!(n, 1, "a duplicate goes in once");
        assert_eq!(out, "pub fn f() -> i32 {\n    1;\n}\n");
    }

    #[test]
    fn overlapping_fixes_are_skipped() {
        let rep = |s: usize, e: usize, t: &str| Replacement {
            line_start: 1,
            col_start: s + 1,
            line_end: 1,
            col_end: e + 1,
            byte_start: s,
            byte_end: e,
            text: t.into(),
        };
        let fix = |r: Replacement| Fix {
            file: PathBuf::from("a.rs"),
            code: String::new(),
            message: String::new(),
            replacements: vec![r],
        };
        let (out, n) = apply_to_text(
            "abcdef",
            &[
                fix(rep(0, 2, "X")),
                fix(rep(1, 3, "Y")),
                fix(rep(4, 6, "Z")),
            ],
        );
        assert_eq!((out.as_str(), n), ("XcdZ", 2));
    }

    #[test]
    fn lint_pages_and_the_check_command() {
        assert_eq!(
            docs_url("clippy::needless_return").unwrap(),
            "https://rust-lang.github.io/rust-clippy/master/index.html#needless_return"
        );
        assert_eq!(
            docs_url("E0308").unwrap(),
            "https://doc.rust-lang.org/error_codes/E0308.html"
        );
        assert!(
            docs_url("unused_variables")
                .unwrap()
                .ends_with("#unused-variables")
        );
        assert!(docs_url("Some Thing").is_none());
        assert!(configure(true, "-W clippy::pedantic"));
        assert_eq!(check_command(), "clippy");
        assert_eq!(extra_args(), ["-W", "clippy::pedantic"]);
        assert!(!configure(true, "-W clippy::pedantic"));
        configure(false, "");
        assert_eq!(check_command(), "check");
    }
}
