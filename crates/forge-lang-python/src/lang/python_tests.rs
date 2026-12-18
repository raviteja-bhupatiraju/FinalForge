//! Python's tests, for the Test Explorer: pytest's (`def test_x()` in
//! `test_*.py` and `*_test.py`, methods of `class TestX`), run through the
//! project's manager (`uv run pytest`, `pixi run python -m pytest`).
//!
//! A test's id is pytest's node id (`tests/test_app.py::TestApp::test_x`),
//! which also selects it on the command line.  `pytest -v` prints a line
//! per test (`tests/test_app.py::test_x PASSED`); a failure's details come
//! after all of them (its `___ test_x ___` section, ending at the
//! `tests/test_app.py:9: AssertionError` line, which is where it failed)
//! and the short summary gives its message (`FAILED <id> - <message>`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::python_project::{Manager, manager_of};
use crate::testing::{
    TestCommand, TestEvent, TestItem, TestOutputParser, TestResult, TestStatus, TestSupport,
};

pub struct PythonTests;

/// Whether `file` is a test module by pytest's default names.
fn is_test_file(file: &Path) -> bool {
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    name.ends_with(".py") && (name.starts_with("test_") || name.ends_with("_test.py"))
}

/// The tests of a test module's text: `(class, function, line, lens line,
/// skipped)`, lines 0-based.
pub fn scan_source(text: &str) -> Vec<(Option<String>, String, usize, usize, bool)> {
    let mut out = Vec::new();
    let mut class: Option<String> = None;
    let (mut decorator_line, mut skipped) = (None::<usize>, false);
    for (n, line) in text.lines().enumerate() {
        let t = line.trim_start();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let top = t.len() == line.len();
        if let Some(d) = t.strip_prefix('@') {
            decorator_line.get_or_insert(n);
            skipped |= d.starts_with("pytest.mark.skip") || d.starts_with("unittest.skip");
            continue;
        }
        let def = t
            .strip_prefix("async def ")
            .or_else(|| t.strip_prefix("def "));
        if top {
            class = t
                .strip_prefix("class ")
                .map(|r| {
                    r.chars()
                        .take_while(|c| c.is_alphanumeric() || *c == '_')
                        .collect::<String>()
                })
                .filter(|c| c.starts_with("Test"));
        }
        if let Some(rest) = def {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if name.starts_with("test") && (top || class.is_some()) {
                out.push((
                    if top { None } else { class.clone() },
                    name,
                    n,
                    decorator_line.unwrap_or(n),
                    skipped,
                ));
            }
        }
        decorator_line = None;
        skipped = false;
    }
    out
}

fn relative(root: &Path, file: &Path) -> String {
    file.strip_prefix(root)
        .unwrap_or(file)
        .to_string_lossy()
        .replace('\\', "/")
}

fn scan_file_in(root: &Path, file: &Path, text: &str) -> Vec<TestItem> {
    if !is_test_file(file) {
        return Vec::new();
    }
    let rel = relative(root, file);
    scan_source(text)
        .into_iter()
        .map(|(class, name, line, lens_line, ignored)| {
            let mut groups = vec![rel.clone()];
            let id = match &class {
                Some(c) => {
                    groups.push(c.clone());
                    format!("{rel}::{c}::{name}")
                }
                None => format!("{rel}::{name}"),
            };
            TestItem {
                id: id.clone(),
                groups,
                label: name,
                filter: id,
                kind: crate::testing::TestKind::Unit,
                file: Some(file.to_path_buf()),
                line,
                lens_line,
                ignored,
                target: rel.clone(),
            }
        })
        .collect()
}

/// pytest's options for output the parser reads: a line per test, no
/// colors, no progress percentages.
const PYTEST_ARGS: &[&str] = &["-v", "--color=no", "-o", "console_output_style=classic"];

impl TestSupport for PythonTests {
    fn runner_name(&self) -> &'static str {
        "pytest"
    }

    fn scan(&self, root: &Path) -> Vec<TestItem> {
        let mut out = Vec::new();
        for file in crate::testing::source_files(root, "py")
            .into_iter()
            .filter(|f| is_test_file(f))
        {
            if let Ok(text) = std::fs::read_to_string(&file) {
                out.extend(scan_file_in(root, &file, &text));
            }
        }
        out
    }

    fn scan_file(&self, root: &Path, file: &Path, text: &str) -> Vec<TestItem> {
        scan_file_in(root, file, text)
    }

    /// `uv run pytest -v [ids]`, `pixi run python -m pytest -v [ids]`
    /// (`tool` is whichever manager was found; the project's own is used).
    fn run_commands(
        &self,
        root: &Path,
        tool: &Path,
        items: Option<&[TestItem]>,
    ) -> Vec<TestCommand> {
        let manager = manager_of(root).unwrap_or(Manager::Uv);
        let program = manager.locate().unwrap_or_else(|| tool.to_path_buf());
        let mut args: Vec<String> = match manager {
            Manager::Uv => vec!["run".into(), "pytest".into()],
            Manager::Pixi => vec!["run".into(), "python".into(), "-m".into(), "pytest".into()],
        };
        args.extend(PYTEST_ARGS.iter().map(|a| a.to_string()));
        // FEATB-08: one pytest command per chunk of node ids.
        let Some(items) = items else {
            return vec![TestCommand {
                program,
                args,
                dir: root.to_path_buf(),
            }];
        };
        let chunks = crate::testing::chunk_by_len(items, |i| i.filter.len(), 8000);
        if chunks.is_empty() {
            return vec![TestCommand {
                program,
                args,
                dir: root.to_path_buf(),
            }];
        }
        chunks
            .into_iter()
            .map(|chunk| {
                let mut a = args.clone();
                a.extend(chunk.iter().map(|i| i.filter.clone()));
                TestCommand {
                    program: program.clone(),
                    args: a,
                    dir: root.to_path_buf(),
                }
            })
            .collect()
    }

    fn parser(&self, root: &Path, known: &[TestItem]) -> Box<dyn TestOutputParser> {
        Box::new(PytestParser::new(root, known))
    }

    fn empty_hint(&self) -> &'static str {
        "No tests found. pytest runs the test_ functions of files named test_*.py (or *_test.py), say tests/test_app.py:\n\ndef test_addition() -> None:\n    assert 2 + 2 == 4\n\npytest must be in the project's environment: uv add --dev pytest (pixi add pytest)."
    }
}

/// Reads `pytest -v` output.
pub struct PytestParser {
    root: PathBuf,
    known: HashMap<String, TestItem>,
    /// Failed tests waiting for their details and message.
    failed: Vec<(String, TestResult)>,
    /// The failure whose section is being read (an index into `failed`).
    section: Option<usize>,
    /// In the FAILURES (ERRORS) part, before the short summary.
    in_failures: bool,
}

impl PytestParser {
    pub fn new(root: &Path, known: &[TestItem]) -> Self {
        PytestParser {
            root: root.to_path_buf(),
            known: known.iter().map(|i| (i.id.clone(), i.clone())).collect(),
            failed: Vec::new(),
            section: None,
            in_failures: false,
        }
    }

    fn event(&self, id: &str, r: TestResult) -> TestEvent {
        if self.known.contains_key(id) {
            return TestEvent::Finished(id.to_string(), r);
        }
        // A parametrized case (`test_x[1-2]`), or a test the scan missed.
        let mut parts: Vec<&str> = id.split("::").collect();
        let label = parts.pop().unwrap_or(id).to_string();
        let base = id.split('[').next().unwrap_or(id);
        let known = self.known.get(base);
        let item = TestItem {
            id: id.to_string(),
            groups: parts.iter().map(|s| s.to_string()).collect(),
            label,
            filter: id.to_string(),
            file: known
                .and_then(|k| k.file.clone())
                .or_else(|| Some(self.root.join(parts.first().copied().unwrap_or("")))),
            line: known.map_or(0, |k| k.line),
            lens_line: known.map_or(0, |k| k.lens_line),
            target: parts.first().map(|s| s.to_string()).unwrap_or_default(),
            ..Default::default()
        };
        TestEvent::Discovered(item, r)
    }

    fn flush(&mut self) -> Vec<TestEvent> {
        self.section = None;
        let failed = std::mem::take(&mut self.failed);
        failed
            .into_iter()
            .map(|(id, mut r)| {
                r.output = r.output.trim_end().to_string();
                self.event(&id, r)
            })
            .collect()
    }
}

/// `tests/test_app.py:9: AssertionError`: the file and the 0-based line.
fn location(root: &Path, line: &str) -> Option<(PathBuf, usize)> {
    let t = line.trim();
    let py = t.find(".py:")?;
    let n: usize = t[py + 4..].split(':').next()?.trim().parse().ok()?;
    let p = crate::testing::absolute(root, &t[..py + 3]);
    p.is_file().then(|| (p, n.saturating_sub(1)))
}

impl TestOutputParser for PytestParser {
    fn line(&mut self, line: &str) -> Vec<TestEvent> {
        let t = line.trim_end();
        // `tests/test_app.py::test_x PASSED`
        if !self.in_failures
            && let Some((id, rest)) = t.split_once(' ')
            && id.contains("::")
        {
            let word = rest.split_whitespace().next().unwrap_or("");
            let status = match word {
                "PASSED" | "XFAIL" | "XPASS" => Some(TestStatus::Passed),
                "SKIPPED" => Some(TestStatus::Ignored),
                "FAILED" | "ERROR" => Some(TestStatus::Failed),
                _ => None,
            };
            match status {
                Some(TestStatus::Failed) => {
                    if !self.failed.iter().any(|(f, _)| f == id) {
                        self.failed.push((
                            id.to_string(),
                            TestResult {
                                status: TestStatus::Failed,
                                ..Default::default()
                            },
                        ));
                    }
                    return Vec::new();
                }
                Some(s) => {
                    return vec![self.event(
                        id,
                        TestResult {
                            status: s,
                            ..Default::default()
                        },
                    )];
                }
                None => {}
            }
        }
        let banner = t.starts_with("====") || t.starts_with("____");
        if t.starts_with('=') && (t.contains(" FAILURES ") || t.contains(" ERRORS ")) {
            self.in_failures = true;
            return Vec::new();
        }
        if t.starts_with('=') && t.contains("short test summary info") {
            self.in_failures = false;
            self.section = None;
            return Vec::new();
        }
        // `___ test_x ___`, `___ TestApp.test_x ___`: a failure's section.
        if self.in_failures && t.starts_with("___") && banner {
            let name = t.trim_matches('_').trim().replace('.', "::");
            let name = name
                .trim_start_matches("ERROR at setup of ")
                .trim_start_matches("ERROR at teardown of ")
                .to_string();
            self.section = self
                .failed
                .iter()
                .position(|(id, _)| id.ends_with(&format!("::{name}")));
            return Vec::new();
        }
        if self.in_failures {
            if let Some(i) = self.section {
                let r = &mut self.failed[i].1;
                if let Some(loc) = location(&self.root, t) {
                    r.location = Some(loc);
                }
                if let Some(e) = t.strip_prefix("E ")
                    && r.message.is_empty()
                {
                    r.message = e.trim().to_string();
                }
                r.output.push_str(t);
                r.output.push('\n');
            }
            return Vec::new();
        }
        // `FAILED tests/test_app.py::test_x - AssertionError: ...`
        if let Some(rest) = t
            .strip_prefix("FAILED ")
            .or_else(|| t.strip_prefix("ERROR "))
        {
            let (id, msg) = rest.split_once(" - ").unwrap_or((rest, ""));
            if let Some((_, r)) = self.failed.iter_mut().find(|(f, _)| f == id.trim())
                && !msg.is_empty()
            {
                r.message = msg.trim().to_string();
            }
            return Vec::new();
        }
        // `==== 1 failed, 2 passed in 0.12s ====`: the end.
        if banner
            && (t.contains(" passed") || t.contains(" failed") || t.contains(" error"))
            && t.contains(" in ")
        {
            return self.flush();
        }
        Vec::new()
    }

    fn finish(&mut self, _exit: Option<i32>) -> Vec<TestEvent> {
        self.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_functions_and_methods_are_found() {
        crate::register();
        let text = "import pytest\n\n\ndef helper():\n    pass\n\n\ndef test_one():\n    assert True\n\n\n@pytest.mark.skip(reason=\"x\")\ndef test_skipped():\n    pass\n\n\nclass TestGroup:\n    def test_two(self):\n        assert True\n\n    async def test_three(self):\n        pass\n\n\nclass Other:\n    def test_not(self):\n        pass\n";
        let found = scan_source(text);
        let names: Vec<(Option<&str>, &str)> = found
            .iter()
            .map(|(c, n, ..)| (c.as_deref(), n.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                (None, "test_one"),
                (None, "test_skipped"),
                (Some("TestGroup"), "test_two"),
                (Some("TestGroup"), "test_three")
            ]
        );
        assert!(found[1].4 && found[1].3 == 11 && found[1].2 == 12);
        let root = Path::new("proj");
        let items = scan_file_in(root, &root.join("tests").join("test_app.py"), text);
        assert_eq!(items[2].id, "tests/test_app.py::TestGroup::test_two");
        assert!(scan_file_in(root, &root.join("app.py"), text).is_empty());
    }

    #[test]
    fn pytest_output_is_read() {
        crate::register();
        let root = std::env::temp_dir().join(format!("rs-pytest-{}", std::process::id()));
        std::fs::create_dir_all(root.join("tests")).unwrap();
        std::fs::write(root.join("tests").join("test_app.py"), "").unwrap();
        let known = vec![
            TestItem {
                id: "tests/test_app.py::test_ok".into(),
                ..Default::default()
            },
            TestItem {
                id: "tests/test_app.py::TestG::test_bad".into(),
                ..Default::default()
            },
            TestItem {
                id: "tests/test_app.py::test_p".into(),
                ..Default::default()
            },
        ];
        let mut p = PytestParser::new(&root, &known);
        let out = "============================= test session starts =============================\n\
collecting ... collected 4 items\n\
\n\
tests/test_app.py::test_ok PASSED\n\
tests/test_app.py::TestG::test_bad FAILED\n\
tests/test_app.py::test_p[1] PASSED\n\
tests/test_app.py::test_s SKIPPED (no reason)\n\
\n\
================================== FAILURES ===================================\n\
_______________________________ TestG.test_bad ________________________________\n\
\n\
    def test_bad(self):\n\
>       assert 1 == 2\n\
E       assert 1 == 2\n\
\n\
tests/test_app.py:9: AssertionError\n\
=========================== short test summary info ===========================\n\
FAILED tests/test_app.py::TestG::test_bad - assert 1 == 2\n\
========================= 1 failed, 2 passed, 1 skipped in 0.05s ==============\n";
        let mut events = Vec::new();
        for l in out.lines() {
            events.extend(p.line(l));
        }
        events.extend(p.finish(Some(1)));
        let finished: Vec<(&str, TestStatus)> = events
            .iter()
            .map(|e| match e {
                TestEvent::Finished(id, r) => (id.as_str(), r.status),
                TestEvent::Discovered(i, r) => (i.id.as_str(), r.status),
                _ => ("", TestStatus::NotRun),
            })
            .collect();
        assert_eq!(
            finished,
            [
                ("tests/test_app.py::test_ok", TestStatus::Passed),
                ("tests/test_app.py::test_p[1]", TestStatus::Passed),
                ("tests/test_app.py::test_s", TestStatus::Ignored),
                ("tests/test_app.py::TestG::test_bad", TestStatus::Failed)
            ]
        );
        let TestEvent::Finished(_, bad) = &events[3] else {
            panic!("{events:?}")
        };
        assert_eq!(bad.message, "assert 1 == 2");
        assert_eq!(
            bad.location,
            Some((root.join("tests").join("test_app.py"), 8))
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
