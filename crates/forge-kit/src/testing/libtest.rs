//! The text cargo and Rust's test harness (libtest) print: which target
//! runs (`Running unittests src\lib.rs (target\debug\deps\p-1a2b.exe)`,
//! `Doc-tests p`), the tests listed by `--list --format terse`, each
//! result (`test tests::adds ... ok`), the failures' captured output
//! (`---- tests::fails stdout ----`) and where they panicked.

use crate::testing::TestStatus;

/// One line of cargo test's output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line<'a> {
    /// `Running unittests src\lib.rs (target\debug\deps\p-hash.exe)`:
    /// the source (`src\lib.rs`) and the program.
    Running {
        source: &'a str,
        program: &'a str,
    },
    /// `Doc-tests p`: the crate's doc tests (its crate name).
    DocTests(&'a str),
    /// `tests::adds: test` (`--list`).
    Listed {
        name: &'a str,
        bench: bool,
    },
    /// `test tests::adds ... ok`.
    Result {
        name: &'a str,
        status: TestStatus,
    },
    /// `---- tests::fails stdout ----`.
    OutputHeader(&'a str),
    /// `failures:` (the captured outputs follow, then the names again).
    Failures,
    /// `test result: ok. 1 passed; ...`.
    Summary(&'a str),
    /// `running 5 tests`.
    Running0(usize),
    Other,
}

/// What `line` is.
pub fn classify(line: &str) -> Line<'_> {
    let t = line.trim_end();
    let trimmed = t.trim_start();
    if let Some(rest) = trimmed.strip_prefix("Running ") {
        // `Running unittests src\lib.rs (prog)`, `Running tests\it.rs (prog)`.
        let rest = rest.strip_prefix("unittests ").unwrap_or(rest);
        if let Some(open) = rest.rfind(" (")
            && rest.ends_with(')')
        {
            return Line::Running {
                source: rest[..open].trim(),
                program: &rest[open + 2..rest.len() - 1],
            };
        }
    }
    if let Some(name) = trimmed.strip_prefix("Doc-tests ") {
        return Line::DocTests(name.trim());
    }
    if let Some(rest) = t.strip_prefix("test result: ") {
        return Line::Summary(rest);
    }
    if let Some(rest) = t.strip_prefix("running ")
        && let Some(n) = rest
            .strip_suffix(" tests")
            .or_else(|| rest.strip_suffix(" test"))
        && let Ok(n) = n.parse()
    {
        return Line::Running0(n);
    }
    if let Some(rest) = t.strip_prefix("test ")
        && let Some(at) = rest.rfind(" ... ")
    {
        let name = &rest[..at];
        let verdict = &rest[at + 5..];
        let status = if verdict.starts_with("ok") {
            TestStatus::Passed
        } else if verdict.starts_with("FAILED") {
            TestStatus::Failed
        } else if verdict.starts_with("ignored") {
            TestStatus::Ignored
        } else if verdict.starts_with("bench") {
            TestStatus::Passed
        } else {
            return Line::Other;
        };
        return Line::Result { name, status };
    }
    if let Some(rest) = t.strip_prefix("---- ")
        && let Some(name) = rest
            .strip_suffix(" stdout ----")
            .or_else(|| rest.strip_suffix(" stderr ----"))
    {
        return Line::OutputHeader(name);
    }
    if t == "failures:" {
        return Line::Failures;
    }
    if let Some(name) = t.strip_suffix(": test")
        && (!name.contains(' ') || name.contains(" - "))
    {
        return Line::Listed { name, bench: false };
    }
    if let Some(name) = t.strip_suffix(": benchmark") {
        return Line::Listed { name, bench: true };
    }
    Line::Other
}

/// Where a panic happened, from its message: `(file, line, column)`,
/// 1-based as printed.  Reads both `panicked at src\lib.rs:30:9:` (Rust
/// 1.73+) and `panicked at 'msg', src/lib.rs:30:9`.
pub fn panic_location(line: &str) -> Option<(String, usize, usize)> {
    let at = line.find("panicked at ")?;
    let rest = line[at + "panicked at ".len()..]
        .trim_end()
        .trim_end_matches(':');
    // The old form: the message in quotes, then `, file:line:col`.
    let loc = if rest.starts_with('\'') {
        rest.rsplit(", ").next()?
    } else {
        rest
    };
    let mut parts = loc.rsplitn(3, ':');
    let col: usize = parts.next()?.trim().parse().ok()?;
    let line_no: usize = parts.next()?.trim().parse().ok()?;
    let file = parts.next()?.trim();
    (!file.is_empty()).then(|| (file.to_string(), line_no, col))
}

/// The panic message of a failure's captured output: the lines after
/// `panicked at` up to the backtrace note (or the old one-line form's
/// quoted message).
pub fn panic_message(output: &str) -> String {
    let lines: Vec<&str> = output.lines().collect();
    let Some(k) = lines.iter().position(|l| l.contains("panicked at ")) else {
        return String::new();
    };
    let head = lines[k];
    if let Some(q) = head.find("panicked at '") {
        let rest = &head[q + "panicked at '".len()..];
        if let Some(end) = rest.rfind("', ") {
            return rest[..end].to_string();
        }
    }
    let mut msg = Vec::new();
    for l in &lines[k + 1..] {
        if l.starts_with("note: ") || l.starts_with("stack backtrace:") || l.starts_with("---- ") {
            break;
        }
        msg.push(*l);
    }
    while msg.last().is_some_and(|l| l.trim().is_empty()) {
        msg.pop();
    }
    msg.join("\n")
}

/// The target a `Running` line's source names, relative to the package:
/// `lib`, `bin`, `bin:x`, `test:x`, `bench:x`, `example:x` (see
/// [`crate::testing::rust`]).
pub fn target_of_source(source: &str) -> String {
    let s = source.replace('\\', "/");
    let parts: Vec<&str> = s.split('/').collect();
    let n = parts.len();
    let stem = |p: &str| p.trim_end_matches(".rs").to_string();
    // Look at the end of the path: workspace members print their folder
    // first (`crates/a/src/lib.rs`).
    for i in (0..n).rev() {
        match parts[i] {
            "tests" | "benches" | "examples" if i + 1 < n => {
                let kind = match parts[i] {
                    "tests" => "test",
                    "benches" => "bench",
                    _ => "example",
                };
                return format!("{kind}:{}", stem(parts[i + 1]));
            }
            "bin" if i > 0 && parts[i - 1] == "src" && i + 1 < n => {
                return format!("bin:{}", stem(parts[i + 1]));
            }
            _ => {}
        }
    }
    match parts.last().copied() {
        Some("main.rs") => "bin".into(),
        _ => "lib".into(),
    }
}

/// How a target shows in the tree.
pub fn target_label(target: &str) -> String {
    match target.split_once(':') {
        None if target == "doc" => "doc tests".into(),
        None => target.to_string(),
        Some(("test", n)) => format!("tests/{n}"),
        Some(("bench", n)) => format!("benches/{n}"),
        Some(("example", n)) => format!("examples/{n}"),
        Some((k, n)) => format!("{k} {n}"),
    }
}

/// A doc test's name (`src\lib.rs - add (line 3)`): the file, the item
/// and the 1-based line of its code block.
pub fn doc_test_parts(name: &str) -> Option<(&str, &str, usize)> {
    let (file, rest) = name.split_once(" - ")?;
    let open = rest.rfind("(line ")?;
    let line: usize = rest[open + 6..].trim_end_matches(')').trim().parse().ok()?;
    Some((file.trim(), rest[..open].trim(), line))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_classified() {
        assert_eq!(
            classify("     Running unittests src\\lib.rs (target\\debug\\deps\\p-b8d2.exe)"),
            Line::Running {
                source: "src\\lib.rs",
                program: "target\\debug\\deps\\p-b8d2.exe"
            }
        );
        assert_eq!(
            classify("     Running tests\\it.rs (target\\debug\\deps\\it-e78f.exe)"),
            Line::Running {
                source: "tests\\it.rs",
                program: "target\\debug\\deps\\it-e78f.exe"
            }
        );
        assert_eq!(classify("   Doc-tests p"), Line::DocTests("p"));
        assert_eq!(
            classify("inner::tests::deep: test"),
            Line::Listed {
                name: "inner::tests::deep",
                bench: false
            }
        );
        assert_eq!(
            classify("src\\lib.rs - add (line 3): test"),
            Line::Listed {
                name: "src\\lib.rs - add (line 3)",
                bench: false
            }
        );
        assert_eq!(
            classify("b::fast: benchmark"),
            Line::Listed {
                name: "b::fast",
                bench: true
            }
        );
        assert_eq!(
            classify("test tests::adds ... ok"),
            Line::Result {
                name: "tests::adds",
                status: TestStatus::Passed
            }
        );
        assert_eq!(
            classify("test tests::fails ... FAILED"),
            Line::Result {
                name: "tests::fails",
                status: TestStatus::Failed
            }
        );
        assert_eq!(
            classify("test tests::ignored ... ignored, needs network"),
            Line::Result {
                name: "tests::ignored",
                status: TestStatus::Ignored
            }
        );
        assert_eq!(
            classify("test src\\lib.rs - add (line 3) ... ok"),
            Line::Result {
                name: "src\\lib.rs - add (line 3)",
                status: TestStatus::Passed
            }
        );
        assert_eq!(
            classify("---- tests::fails stdout ----"),
            Line::OutputHeader("tests::fails")
        );
        assert_eq!(classify("failures:"), Line::Failures);
        assert_eq!(classify("running 5 tests"), Line::Running0(5));
        assert_eq!(classify("running 1 test"), Line::Running0(1));
        assert!(matches!(
            classify("test result: FAILED. 2 passed; 2 failed;"),
            Line::Summary(_)
        ));
        assert_eq!(classify("some output"), Line::Other);
        assert_eq!(classify("note: this test: test"), Line::Other);
    }

    #[test]
    fn panics_give_their_place_and_message() {
        assert_eq!(
            panic_location("thread 'tests::fails' (25984) panicked at src\\lib.rs:30:9:"),
            Some(("src\\lib.rs".into(), 30, 9))
        );
        assert_eq!(
            panic_location("thread 'x' panicked at 'boom', src/lib.rs:39:9"),
            Some(("src/lib.rs".into(), 39, 9))
        );
        assert_eq!(
            panic_location("thread 'x' panicked at C:\\p\\src\\lib.rs:4:1:"),
            Some(("C:\\p\\src\\lib.rs".into(), 4, 1))
        );
        let out = "some output\n\nthread 'tests::fails' (25984) panicked at src\\lib.rs:30:9:\nassertion `left == right` failed: math is broken\n  left: 4\n right: 5\nnote: run with `RUST_BACKTRACE=1` environment variable to display a backtrace\n";
        assert_eq!(
            panic_message(out),
            "assertion `left == right` failed: math is broken\n  left: 4\n right: 5"
        );
        assert_eq!(
            panic_message("thread 'x' panicked at 'boom', src/lib.rs:39:9\n"),
            "boom"
        );
    }

    #[test]
    fn targets_come_from_sources() {
        assert_eq!(target_of_source("src\\lib.rs"), "lib");
        assert_eq!(target_of_source("src/main.rs"), "bin");
        assert_eq!(target_of_source("src/bin/tool.rs"), "bin:tool");
        assert_eq!(target_of_source("tests\\it.rs"), "test:it");
        assert_eq!(target_of_source("crates/a/tests/it/main.rs"), "test:it");
        assert_eq!(target_of_source("crates\\a\\src\\lib.rs"), "lib");
        assert_eq!(target_of_source("benches/speed.rs"), "bench:speed");
        assert_eq!(target_label("test:it"), "tests/it");
        assert_eq!(target_label("doc"), "doc tests");
        assert_eq!(
            doc_test_parts("src\\lib.rs - add (line 3)"),
            Some(("src\\lib.rs", "add", 3))
        );
        assert_eq!(
            doc_test_parts("src/lib.rs - Foo::bar (line 12)"),
            Some(("src/lib.rs", "Foo::bar", 12))
        );
    }
}
