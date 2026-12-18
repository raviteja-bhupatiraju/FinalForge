//! Craw's tests, for the Test Explorer.  A test is a top-level
//! `def test_name()` of a Craw file, or a `def test_name(self)` method of a
//! `class TestX` (the convention `craw lsp` reports in `craw/project` and
//! shows "Run Test | Debug" lenses for).
//!
//! Craw has no test runner of its own, so each test runs as its own
//! program: a small driver file beside the test file imports it, prints a
//! `CRAW-TEST <id>` marker and calls the test.  The interpreter's exit
//! status is the verdict (a failed `assert`, or any runtime error, ends it
//! with an error report whose first line says where and why); the driver
//! is deleted when the run ends.

use std::path::{Path, PathBuf};

use crate::lang::craw as craw_lang;
use crate::lang::testing::{TestCommand, TestEvent, TestOutputParser, TestSupport};
use crate::testing::{TestItem, TestKind, TestResult, TestStatus};

pub struct CrawTests;

/// A test module by Craw's convention (`test_*.craw`, `*_test.craw`).
fn is_test_file(file: &Path) -> bool {
    let stem = file
        .file_stem()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    file.extension().is_some_and(|e| e == "craw")
        && (stem.starts_with("test_") || stem.ends_with("_test"))
}

/// The tests of a source text: `(class, function, line)`, lines 0-based.
pub fn scan_source(text: &str) -> Vec<(Option<String>, String, usize)> {
    let mut out = Vec::new();
    let mut class: Option<String> = None;
    for (n, line) in text.lines().enumerate() {
        let t = line.trim_start();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let top = t.len() == line.len();
        if top {
            class = t
                .strip_prefix("class ")
                .map(|r| {
                    r.chars()
                        .take_while(|c| c.is_alphanumeric() || *c == '_')
                        .collect::<String>()
                })
                .filter(|c| c.starts_with("Test") || c.ends_with("Test") || c.ends_with("Tests"));
        }
        if let Some(rest) = t.strip_prefix("def ") {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if name.starts_with("test_") && (top || class.is_some()) {
                out.push((if top { None } else { class.clone() }, name, n));
            }
        }
    }
    out
}

fn relative(root: &Path, file: &Path) -> String {
    file.strip_prefix(root)
        .unwrap_or(file)
        .to_string_lossy()
        .replace('\\', "/")
}

fn items_of(root: &Path, file: &Path, text: &str) -> Vec<TestItem> {
    let rel = relative(root, file);
    scan_source(text)
        .into_iter()
        .map(|(class, name, line)| {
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
                kind: TestKind::Unit,
                file: Some(file.to_path_buf()),
                line,
                lens_line: line,
                ignored: false,
                target: rel.clone(),
            }
        })
        .collect()
}

/// The driver's name: a dotfile beside the test module.
fn driver_path(file: &Path, name: &str) -> PathBuf {
    let stem = file
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    file.with_file_name(format!(".craw_test_{stem}_{name}.craw"))
}

/// The driver program for test `id` (`rel/path.craw::Class::name`).
fn driver_source(module: &str, id: &str, class: Option<&str>, name: &str) -> String {
    let call = match class {
        Some(c) => format!("{module}.{c}().{name}()"),
        None => format!("{module}.{name}()"),
    };
    format!("import {module}\nprint(\"CRAW-TEST {id}\")\n{call}\nprint(\"CRAW-TEST-OK {id}\")\n")
}

impl TestSupport for CrawTests {
    fn runner_name(&self) -> &'static str {
        "craw repl"
    }

    fn scan(&self, root: &Path) -> Vec<TestItem> {
        let mut out = Vec::new();
        for file in crate::testing::source_files(root, "craw")
            .into_iter()
            .filter(|f| is_test_file(f))
        {
            if let Ok(text) = std::fs::read_to_string(&file) {
                out.extend(items_of(root, &file, &text));
            }
        }
        out
    }

    fn scan_file(&self, root: &Path, file: &Path, text: &str) -> Vec<TestItem> {
        if is_test_file(file) {
            items_of(root, file, text)
        } else {
            Vec::new()
        }
    }

    /// One `craw repl <driver>` per test (all of them when `items` is `None`).
    fn run_commands(
        &self,
        root: &Path,
        tool: &Path,
        items: Option<&[TestItem]>,
    ) -> Vec<TestCommand> {
        let all;
        let items = match items {
            Some(i) => i,
            None => {
                all = self.scan(root);
                &all
            }
        };
        let (crawler, lead) = craw_lang::find_interpreter("").unwrap_or_else(|| {
            let lead =
                crate::lang::craw_tools::mode_args(tool, crate::lang::craw_tools::Mode::Repl);
            (tool.to_path_buf(), lead)
        });
        let mut out = Vec::new();
        for item in items {
            let Some(file) = &item.file else { continue };
            let module = file
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let mut parts = item.filter.rsplit("::");
            let name = parts.next().unwrap_or_default().to_string();
            let class = parts
                .next()
                .filter(|c| !c.contains('/') && !c.ends_with(".craw"))
                .map(str::to_string);
            let driver = driver_path(file, &name);
            if std::fs::write(
                &driver,
                driver_source(&module, &item.filter, class.as_deref(), &name),
            )
            .is_err()
            {
                continue;
            }
            out.push(TestCommand {
                program: crawler.clone(),
                args: lead
                    .iter()
                    .cloned()
                    .chain([driver.to_string_lossy().into_owned()])
                    .collect(),
                dir: file.parent().unwrap_or(root).to_path_buf(),
            });
        }
        out
    }

    fn parser(&self, root: &Path, known: &[TestItem]) -> Box<dyn TestOutputParser> {
        Box::new(CrawParser {
            root: root.to_path_buf(),
            known: known.to_vec(),
            current: None,
            output: String::new(),
            report: Vec::new(),
            passed: false,
        })
    }

    fn empty_hint(&self) -> &'static str {
        "No tests found. A test is a top-level `def test_name():` in a file named test_*.craw (or *_test.craw), or a `def test_name(self):` of a `class TestName`:\n\nfrom util import double\ndef test_double():\n    assert double(2) == 4"
    }
}

/// Reads one driver run: the marker names the test, the exit status is the
/// verdict, the first `file:line:col: error: message` line is the failure.
pub struct CrawParser {
    root: PathBuf,
    known: Vec<TestItem>,
    current: Option<String>,
    output: String,
    report: Vec<String>,
    passed: bool,
}

impl TestOutputParser for CrawParser {
    fn line(&mut self, line: &str) -> Vec<TestEvent> {
        if let Some(id) = line.strip_prefix("CRAW-TEST-OK ") {
            self.passed = true;
            self.current.get_or_insert_with(|| id.to_string());
            return Vec::new();
        }
        if let Some(id) = line.strip_prefix("CRAW-TEST ") {
            self.current = Some(id.to_string());
            return vec![TestEvent::Started(id.to_string())];
        }
        if line.contains(": error:") || !self.report.is_empty() {
            self.report.push(line.to_string());
        } else {
            self.output.push_str(line);
            self.output.push('\n');
        }
        Vec::new()
    }

    fn finish(&mut self, exit: Option<i32>) -> Vec<TestEvent> {
        let Some(id) = self.current.take() else {
            // The driver never started: the module did not even load.
            return match self.known.first() {
                Some(t) if exit != Some(0) => vec![TestEvent::Finished(
                    t.id.clone(),
                    TestResult {
                        status: TestStatus::Failed,
                        message: self
                            .report
                            .first()
                            .cloned()
                            .unwrap_or_else(|| "the test module did not load".into()),
                        output: self.report.join("\n"),
                        location: None,
                        duration: None,
                    },
                )],
                _ => Vec::new(),
            };
        };
        if let Some(t) = self.known.iter().find(|t| t.id == id)
            && let Some(f) = &t.file
        {
            let _ = std::fs::remove_file(driver_path(f, &t.label));
        }
        let ok = exit == Some(0) && self.passed;
        let (message, location) = match self.report.first() {
            Some(first) if !ok => {
                // `path:line:col: error: message`
                let mut it = first.splitn(4, ':');
                let (file, line, _col, rest) = (it.next(), it.next(), it.next(), it.next());
                let location = file
                    .zip(line.and_then(|l| l.trim().parse::<usize>().ok()))
                    .map(|(f, l)| {
                        let p = Path::new(f);
                        (
                            if p.is_absolute() {
                                p.to_path_buf()
                            } else {
                                self.root.join(p)
                            },
                            l.saturating_sub(1),
                        )
                    });
                (
                    rest.map(|r| r.trim().trim_start_matches("error:").trim().to_string())
                        .unwrap_or_else(|| first.clone()),
                    location,
                )
            }
            _ if !ok => (
                format!(
                    "the test ended with exit status {}",
                    exit.map_or("(killed)".into(), |c| c.to_string())
                ),
                None,
            ),
            _ => (String::new(), None),
        };
        let result = TestResult {
            status: if ok {
                TestStatus::Passed
            } else {
                TestStatus::Failed
            },
            message,
            output: format!("{}{}", self.output, self.report.join("\n")),
            location,
            duration: None,
        };
        vec![TestEvent::Finished(id, result)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_functions_and_test_class_methods() {
        crate::register();
        let t = scan_source(
            "def helper():\n    return 1\n\ndef test_a():\n    assert 1\nclass TestBox:\n    def test_b(self):\n        assert 1\n    def helper(self):\n        return 2\nclass Plain:\n    def test_c(self):\n        assert 1\n",
        );
        assert_eq!(
            t,
            vec![
                (None, "test_a".to_string(), 3),
                (Some("TestBox".to_string()), "test_b".to_string(), 6)
            ]
        );
    }

    #[test]
    fn only_test_modules_are_scanned() {
        crate::register();
        assert!(is_test_file(Path::new("src/test_util.craw")));
        assert!(is_test_file(Path::new("util_test.craw")));
        assert!(!is_test_file(Path::new("util.craw")));
        assert!(!is_test_file(Path::new("test_util.py")));
    }

    #[test]
    fn the_driver_calls_the_test() {
        crate::register();
        assert_eq!(
            driver_source("test_u", "t.craw::test_a", None, "test_a"),
            "import test_u\nprint(\"CRAW-TEST t.craw::test_a\")\ntest_u.test_a()\nprint(\"CRAW-TEST-OK t.craw::test_a\")\n"
        );
        assert!(
            driver_source("m", "m.craw::TestBox::test_b", Some("TestBox"), "test_b")
                .contains("m.TestBox().test_b()")
        );
    }

    #[test]
    fn exit_status_and_the_error_line_give_the_verdict() {
        crate::register();
        let mut p = CrawParser {
            root: PathBuf::from("/p"),
            known: vec![],
            current: None,
            output: String::new(),
            report: vec![],
            passed: false,
        };
        assert_eq!(p.line("CRAW-TEST m.craw::test_a").len(), 1);
        p.line("m.craw:3:12: error: AssertionError: assertion failed");
        let ev = p.finish(Some(1));
        let TestEvent::Finished(id, r) = &ev[0] else {
            panic!("{ev:?}")
        };
        assert_eq!(id, "m.craw::test_a");
        assert_eq!(r.status, TestStatus::Failed);
        assert_eq!(r.location, Some((PathBuf::from("/p/m.craw"), 2)));
        assert!(r.message.contains("assertion failed"));
        let mut p = CrawParser {
            root: PathBuf::from("/p"),
            known: vec![],
            current: None,
            output: String::new(),
            report: vec![],
            passed: false,
        };
        p.line("CRAW-TEST m.craw::test_a");
        p.line("CRAW-TEST-OK m.craw::test_a");
        let TestEvent::Finished(_, r) = &p.finish(Some(0))[0] else {
            panic!()
        };
        assert_eq!(r.status, TestStatus::Passed);
    }
}
