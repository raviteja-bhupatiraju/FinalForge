//! Nim's tests: `unittest` blocks (`suite "math":` with `test "adds":`
//! inside, or `test` at the top) in the project's `.nim` files that
//! import unittest, and testament-style files (`tests/t*.nim` without
//! unittest: the file is the test).  Every test runs with `nimble test`;
//! a selection runs file by file with `nim c -r file "suite::test"`.
//!
//! A test's id is `<file stem>::<suite>::<test>` (`test1::math::adds`), or
//! `<file stem>::<test>` at the top, or `<file stem>` for a whole file.

use std::path::{Path, PathBuf};

use super::{
    TestCommand, TestEvent, TestItem, TestOutputParser, TestResult, TestStatus, TestSupport,
};

pub struct NimTests;

/// The unittest blocks of `text`: `(suite, test, line)`.
pub fn scan_source(text: &str) -> Vec<(Option<String>, String, usize)> {
    let mut out = Vec::new();
    let mut suite: Option<(String, usize)> = None;
    for (n, line) in text.lines().enumerate() {
        let indent = line.len() - line.trim_start().len();
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if suite.as_ref().is_some_and(|(_, at)| indent <= *at) {
            suite = None;
        }
        if let Some(name) = block_name(t, "suite") {
            suite = Some((name, indent));
        } else if let Some(name) = block_name(t, "test") {
            out.push((suite.as_ref().map(|(s, _)| s.clone()), name, n));
        }
    }
    out
}

/// `suite "name":` → `name`.
fn block_name(t: &str, word: &str) -> Option<String> {
    let rest = t.strip_prefix(word)?.trim_start();
    let rest = rest.strip_prefix('(').unwrap_or(rest);
    let q = rest.strip_prefix('"')?;
    let end = q.find('"')?;
    q[end + 1..]
        .trim_start()
        .trim_start_matches(')')
        .trim_start()
        .starts_with(':')
        .then(|| q[..end].to_string())
}

fn uses_unittest(text: &str) -> bool {
    text.lines().any(|l| {
        let t = l.trim_start();
        (t.starts_with("import") || t.starts_with("from")) && t.contains("unittest")
    })
}

fn stem(file: &Path) -> String {
    file.file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default()
}

fn scan_file_in(root: &Path, file: &Path, text: &str) -> Vec<TestItem> {
    let rel = file
        .strip_prefix(root)
        .unwrap_or(file)
        .to_string_lossy()
        .replace('\\', "/");
    let module = stem(file);
    let target = file.to_string_lossy().to_string();
    if !uses_unittest(text) {
        // testament: `tests/t*.nim` is a test of its own.
        let in_tests = rel.starts_with("tests/");
        if in_tests && module.starts_with('t') {
            return vec![TestItem {
                id: module.clone(),
                groups: vec!["tests".into()],
                label: rel.clone(),
                filter: String::new(),
                file: Some(file.to_path_buf()),
                target,
                ..Default::default()
            }];
        }
        return Vec::new();
    }
    scan_source(text)
        .into_iter()
        .map(|(suite, name, line)| {
            let mut groups = vec![rel.clone()];
            let (id, filter) = match &suite {
                Some(s) => {
                    groups.push(s.clone());
                    (format!("{module}::{s}::{name}"), format!("{s}::{name}"))
                }
                None => (format!("{module}::{name}"), name.clone()),
            };
            TestItem {
                id,
                groups,
                label: name,
                filter,
                file: Some(file.to_path_buf()),
                line,
                lens_line: line,
                target: target.clone(),
                ..Default::default()
            }
        })
        .collect()
}

/// `nim` beside `nimble` (or on `PATH`).
fn nim_program(nimble: &Path) -> PathBuf {
    let exe = format!("nim{}", std::env::consts::EXE_SUFFIX);
    let beside = nimble.with_file_name(&exe);
    if beside.is_file() {
        return beside;
    }
    crate::lang::find_on_path("nim").unwrap_or_else(|| PathBuf::from("nim"))
}

impl TestSupport for NimTests {
    fn runner_name(&self) -> &'static str {
        "nimble test"
    }

    fn scan(&self, root: &Path) -> Vec<TestItem> {
        let mut out = Vec::new();
        for file in super::source_files(root, "nim") {
            if let Ok(text) = std::fs::read_to_string(&file) {
                out.extend(scan_file_in(root, &file, &text));
            }
        }
        out
    }

    fn scan_file(&self, root: &Path, file: &Path, text: &str) -> Vec<TestItem> {
        scan_file_in(root, file, text)
    }

    fn run_commands(
        &self,
        root: &Path,
        tool: &Path,
        items: Option<&[TestItem]>,
    ) -> Vec<TestCommand> {
        let has_nimble = std::fs::read_dir(root)
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| e.path().extension().is_some_and(|x| x == "nimble"));
        let all: Vec<TestItem>;
        let items = match items {
            None if has_nimble => {
                let mut args = vec!["test".to_string()];
                args.extend(crate::lang::nim::c_compiler_switches(root));
                return vec![TestCommand {
                    program: tool.to_path_buf(),
                    args,
                    dir: root.to_path_buf(),
                }];
            }
            None => {
                all = self.scan(root);
                &all[..]
            }
            Some(i) => i,
        };
        let nim = nim_program(tool);
        let mut files: Vec<&str> = Vec::new();
        for i in items {
            if !files.contains(&i.target.as_str()) {
                files.push(&i.target);
            }
        }
        let src = root.join("src");
        files
            .into_iter()
            .map(|f| {
                let mut args: Vec<String> = vec!["c".into(), "-r".into(), "--hints:off".into()];
                args.extend(crate::lang::nim::c_compiler_switches(root));
                if src.is_dir() {
                    args.push(format!("--path:{}", src.display()));
                }
                args.push(f.to_string());
                // A whole file (testament) or every test of it: no filter.
                let mine: Vec<&TestItem> = items.iter().filter(|i| i.target == f).collect();
                if !mine.iter().any(|i| i.filter.is_empty()) {
                    args.extend(mine.iter().map(|i| i.filter.clone()));
                }
                TestCommand {
                    program: nim.clone(),
                    args,
                    dir: root.to_path_buf(),
                }
            })
            .collect()
    }

    fn parser(&self, root: &Path, known: &[TestItem]) -> Box<dyn TestOutputParser> {
        Box::new(NimParser::new(root, known))
    }

    fn empty_hint(&self) -> &'static str {
        "No tests found. Add tests/test1.nim:\n\nimport unittest\n\nsuite \"math\":\n  test \"adds\":\n    check 2 + 2 == 4\n\nthen click Refresh. nimble test runs every tests/t*.nim file."
    }
}

/// Reads unittest's output (`[Suite] math`, `  [OK] adds`, `  [FAILED]
/// fails`, `  [SKIPPED] skips`), with or without nimble's `... ` prefix.
pub struct NimParser {
    root: PathBuf,
    known: Vec<TestItem>,
    module: Option<String>,
    suite: Option<String>,
    /// What was printed since the last result (a failure's checks come
    /// before its `[FAILED]`).
    buffer: Vec<String>,
    any_result: bool,
}

impl NimParser {
    pub fn new(root: &Path, known: &[TestItem]) -> Self {
        NimParser {
            root: root.to_path_buf(),
            known: known.to_vec(),
            module: None,
            suite: None,
            buffer: Vec::new(),
            any_result: false,
        }
    }

    fn resolve(&self, suite: Option<&str>, name: &str) -> Option<&TestItem> {
        let matches = |i: &&TestItem| {
            i.label == name
                && match suite {
                    Some(s) => i.groups.get(1).is_some_and(|g| g == s),
                    None => i.groups.len() == 1,
                }
        };
        let mine = |i: &&TestItem| {
            self.module
                .as_deref()
                .is_some_and(|m| i.id.starts_with(&format!("{m}::")))
        };
        self.known
            .iter()
            .filter(matches)
            .find(mine)
            .or_else(|| self.known.iter().find(matches))
    }
}

/// `/p/tests/test1.nim(9, 20): Check failed: ...`: the file and 0-based
/// line.
pub fn location(root: &Path, line: &str) -> Option<(PathBuf, usize)> {
    let t = line.trim();
    let at = t.find(".nim(")?;
    let file = &t[..at + 4];
    let n: usize = t[at + 5..].split([',', ')']).next()?.trim().parse().ok()?;
    Some((super::absolute(root, file), n.saturating_sub(1)))
}

impl TestOutputParser for NimParser {
    fn line(&mut self, line: &str) -> Vec<TestEvent> {
        // nimble's prefix: `        ... `, or ` Nim Output ` on the first line.
        let mut body = line.trim_end();
        for p in [" Nim Output ", "        ... "] {
            if let Some(rest) = body.strip_prefix(p) {
                body = rest;
            }
        }
        let t = body.trim_start();
        if let Some(rest) = t.strip_prefix("Compiling ") {
            // `Compiling /p/tests/test1 (from package np) using c backend`.
            let path = rest.split(" (").next().unwrap_or(rest).trim();
            self.module = Some(
                Path::new(path)
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default(),
            );
            return Vec::new();
        }
        if let Some(name) = t.strip_prefix("[Suite] ") {
            self.suite = Some(name.trim().to_string());
            self.buffer.clear();
            return Vec::new();
        }
        let verdicts = [
            ("[OK] ", TestStatus::Passed),
            ("[FAILED] ", TestStatus::Failed),
            ("[SKIPPED] ", TestStatus::Ignored),
        ];
        if let Some((name, status)) = verdicts
            .iter()
            .find_map(|(p, s)| t.strip_prefix(p).map(|n| (n.trim(), *s)))
        {
            self.any_result = true;
            // A test at the top prints without the suite's indentation.
            let suite = if body.starts_with("  ") {
                self.suite.clone()
            } else {
                None
            };
            let printed = std::mem::take(&mut self.buffer);
            let mut r = TestResult {
                status,
                output: printed.join("\n"),
                ..Default::default()
            };
            if status == TestStatus::Failed {
                let checks: Vec<&String> = printed
                    .iter()
                    .filter(|l| {
                        l.contains("Check failed") || l.contains("Error:") || l.contains(" was ")
                    })
                    .collect();
                r.message = checks
                    .iter()
                    .map(|l| l.trim().to_string())
                    .collect::<Vec<_>>()
                    .join("\n");
                if let Some(loc) = printed.iter().find_map(|l| location(&self.root, l)) {
                    r.location = Some(loc);
                }
            }
            let ev = match self.resolve(suite.as_deref(), name) {
                Some(i) => TestEvent::Finished(i.id.clone(), r),
                None => {
                    let module = self.module.clone().unwrap_or_default();
                    let (id, groups) = match &suite {
                        Some(s) => (
                            format!("{module}::{s}::{name}"),
                            vec![format!("{module}.nim"), s.clone()],
                        ),
                        None => (format!("{module}::{name}"), vec![format!("{module}.nim")]),
                    };
                    TestEvent::Discovered(
                        TestItem {
                            id,
                            groups,
                            label: name.to_string(),
                            ..Default::default()
                        },
                        r,
                    )
                }
            };
            return vec![ev];
        }
        if !t.is_empty() {
            self.buffer.push(body.trim_start_matches("  ").to_string());
        }
        Vec::new()
    }

    fn finish(&mut self, exit: Option<i32>) -> Vec<TestEvent> {
        // testament-style files report by their exit code.
        if self.any_result {
            return Vec::new();
        }
        let whole: Vec<&TestItem> = self.known.iter().filter(|i| i.filter.is_empty()).collect();
        let status = match exit {
            Some(0) => TestStatus::Passed,
            Some(_) => TestStatus::Failed,
            None => return Vec::new(),
        };
        let output = self.buffer.join("\n");
        whole
            .into_iter()
            .filter(|i| self.module.is_none() || self.module.as_deref() == Some(i.id.as_str()))
            .map(|i| {
                TestEvent::Finished(
                    i.id.clone(),
                    TestResult {
                        status,
                        output: output.clone(),
                        ..Default::default()
                    },
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "import unittest\nimport np\n\nsuite \"math\":\n  test \"adds\":\n    check add(1, 2) == 3\n  test \"fails\":\n    echo \"some output\"\n    check add(2, 2) == 5\n  test \"skips\":\n    skip()\n\ntest \"top level\":\n  check true\n";

    const NIMBLE: &str = "      Info: using /usr/sbin/nim for compilation
  Compiling /p/tests/test1 (from package np) using c backend
 Nim Output [Suite] math
        ...   [OK] adds
        ... some output
        ...     /p/tests/test1.nim(9, 20): Check failed: add(2, 2) == 5
        ...     add(2, 2) was 4
        ...   [FAILED] fails
        ...   [SKIPPED] skips
        ... [OK] top level
        ... Error: execution of an external program failed: '/p/tests/test1'";

    fn items() -> Vec<TestItem> {
        scan_file_in(Path::new("/p"), Path::new("/p/tests/test1.nim"), SRC)
    }

    #[test]
    fn suites_and_tests_are_found() {
        crate::register();
        let it = items();
        let ids: Vec<&str> = it.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "test1::math::adds",
                "test1::math::fails",
                "test1::math::skips",
                "test1::top level"
            ]
        );
        assert_eq!(it[1].filter, "math::fails");
        assert_eq!(it[3].filter, "top level");
        assert_eq!(it[1].line, 6);
        assert_eq!(it[0].groups, ["tests/test1.nim", "math"]);
        // testament: a file of its own.
        let t = scan_file_in(
            Path::new("/p"),
            Path::new("/p/tests/tparse.nim"),
            "doAssert 1 + 1 == 2\n",
        );
        assert_eq!(t.len(), 1);
        assert!(t[0].filter.is_empty());
    }

    #[test]
    fn nimble_test_output_gives_results() {
        crate::register();
        let mut p = NimParser::new(Path::new("/p"), &items());
        let ev: Vec<TestEvent> = NIMBLE.lines().flat_map(|l| p.line(l)).collect();
        let st: Vec<(String, TestStatus)> = ev
            .iter()
            .map(|e| match e {
                TestEvent::Finished(i, r) => (i.clone(), r.status),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            st,
            [
                ("test1::math::adds".to_string(), TestStatus::Passed),
                ("test1::math::fails".to_string(), TestStatus::Failed),
                ("test1::math::skips".to_string(), TestStatus::Ignored),
                ("test1::top level".to_string(), TestStatus::Passed)
            ]
        );
        let TestEvent::Finished(_, r) = &ev[1] else {
            panic!()
        };
        assert!(
            r.message.contains("Check failed: add(2, 2) == 5"),
            "{}",
            r.message
        );
        assert_eq!(r.location.as_ref().map(|(_, l)| *l), Some(8));
        assert!(r.output.contains("some output"));
    }

    #[test]
    fn a_selection_runs_file_by_file_with_filters() {
        crate::register();
        let it = items();
        let cmds = NimTests.run_commands(Path::new("/p"), Path::new("/x/nimble"), Some(&it[..2]));
        assert_eq!(cmds.len(), 1);
        assert_eq!(cmds[0].args[..3], ["c", "-r", "--hints:off"]);
        assert_eq!(
            cmds[0].args[cmds[0].args.len() - 2..],
            ["math::adds", "math::fails"]
        );
    }
}

#[cfg(test)]
mod run_tests {
    use super::*;
    use crate::testing::run_all;
    use crate::testing::*;

    /// A Nim project run for real (needs nimble on PATH).
    #[test]
    #[ignore = "external: nimble"]
    fn a_nim_project_runs_when_nim_is_installed() {
        crate::register();
        let nimble = crate::lang::find_on_path("nimble").expect("nimble is not on PATH");
        let dir = std::env::temp_dir().join(format!("rs_nim_tests_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::create_dir_all(dir.join("tests")).unwrap();
        std::fs::write(dir.join("np.nimble"), "version = \"0.1.0\"\nauthor = \"x\"\ndescription = \"x\"\nlicense = \"MIT\"\nsrcDir = \"src\"\n").unwrap();
        std::fs::write(
            dir.join("src/np.nim"),
            "proc add*(a, b: int): int = a + b\n",
        )
        .unwrap();
        std::fs::write(dir.join("tests/test1.nim"), "import unittest\nimport np\n\nsuite \"math\":\n  test \"adds\":\n    check add(1, 2) == 3\n  test \"fails\":\n    check add(2, 2) == 5\n\ntest \"top level\":\n  check true\n").unwrap();
        let s = &NimTests;
        let items = s.scan(&dir);
        assert_eq!(items.len(), 3, "{items:?}");
        let r = run_all(s, &dir, &nimble, None);
        assert_eq!(
            r.get("test1::math::adds"),
            Some(&TestStatus::Passed),
            "{r:?}"
        );
        assert_eq!(
            r.get("test1::math::fails"),
            Some(&TestStatus::Failed),
            "{r:?}"
        );
        assert_eq!(
            r.get("test1::top level"),
            Some(&TestStatus::Passed),
            "{r:?}"
        );
        let r = run_all(s, &dir, &nimble, Some(&items[..1]));
        assert_eq!(
            r.get("test1::math::adds"),
            Some(&TestStatus::Passed),
            "{r:?}"
        );
        assert!(!r.contains_key("test1::math::fails"), "{r:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
