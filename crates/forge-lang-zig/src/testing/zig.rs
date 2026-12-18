//! Zig's tests: `test "name" { ... }` (and `test name { ... }`, a
//! decltest) blocks, run all by `zig build test --summary all`, one file's
//! by `zig test file.zig --test-filter name`.
//!
//! A test's id is `<file stem>.test.<name>` (`extra.test.fails here`),
//! Zig's own name for it (`<module>.decltest.<name>` for a decltest).
//!
//! `zig test` prints each test (`2/4 extra.test.fails here...FAIL
//! (TestExpectedEqual)`); the build runner prints only the failures
//! (`error: 'extra.test.fails here' failed:`) and counts (`run test 4
//! pass, 1 skip, 1 fail (6 total)`), so after it the tests not named
//! failed are taken as passed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::{
    TestCommand, TestEvent, TestItem, TestOutputParser, TestResult, TestStatus, TestSupport,
};

pub struct ZigTests;

/// The `test` blocks of `text`: `(zig name part, label, line)`
/// (`test.passes`, `passes`).
pub fn scan_source(text: &str) -> Vec<(String, String, usize)> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let t = line.trim_start();
        let Some(rest) = t.strip_prefix("test ") else {
            continue;
        };
        let rest = rest.trim_start();
        if let Some(q) = rest.strip_prefix('"') {
            if let Some(end) = q.find('"') {
                let name = &q[..end];
                out.push((format!("test.{name}"), name.to_string(), n));
            }
        } else if let Some(end) = rest.find(|c: char| !(c.is_alphanumeric() || c == '_')) {
            let name = &rest[..end];
            if !name.is_empty() && rest[end..].trim_start().starts_with('{') {
                out.push((format!("decltest.{name}"), name.to_string(), n));
            }
        }
    }
    out
}

fn module_of(file: &Path) -> String {
    file.file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default()
}

fn scan_file_in(root: &Path, file: &Path, text: &str) -> Vec<TestItem> {
    let module = module_of(file);
    let rel = file
        .strip_prefix(root)
        .unwrap_or(file)
        .to_string_lossy()
        .replace('\\', "/");
    scan_source(text)
        .into_iter()
        .map(|(part, label, line)| TestItem {
            id: format!("{module}.{part}"),
            groups: vec![rel.clone()],
            label,
            filter: part
                .split_once('.')
                .map(|(_, n)| n.to_string())
                .unwrap_or_default(),
            kind: super::TestKind::Unit,
            file: Some(file.to_path_buf()),
            line,
            lens_line: line,
            ignored: false,
            target: file.to_string_lossy().to_string(),
        })
        .collect()
}

impl TestSupport for ZigTests {
    fn runner_name(&self) -> &'static str {
        "zig build test"
    }

    fn scan(&self, root: &Path) -> Vec<TestItem> {
        let mut out = Vec::new();
        for file in super::source_files(root, "zig") {
            if file.file_name().is_some_and(|n| n == "build.zig") {
                continue;
            }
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
        let Some(items) = items else {
            if root.join("build.zig").is_file() {
                return vec![TestCommand::new(
                    tool,
                    &["build", "test", "--summary", "all"],
                    root,
                )];
            }
            // No build.zig: every file with tests on its own.
            let mut files: Vec<PathBuf> = Vec::new();
            for f in super::source_files(root, "zig") {
                if std::fs::read_to_string(&f).is_ok_and(|t| !scan_source(&t).is_empty()) {
                    files.push(f);
                }
            }
            return files
                .iter()
                .map(|f| TestCommand::new(tool, &["test", &f.to_string_lossy()], root))
                .collect();
        };
        let mut files: Vec<&str> = Vec::new();
        for i in items {
            if !files.contains(&i.target.as_str()) {
                files.push(&i.target);
            }
        }
        files
            .into_iter()
            .map(|f| {
                let mut args: Vec<String> = vec!["test".into(), f.to_string()];
                for i in items.iter().filter(|i| i.target == f) {
                    args.push("--test-filter".into());
                    args.push(i.filter.clone());
                }
                TestCommand {
                    program: tool.to_path_buf(),
                    args,
                    dir: root.to_path_buf(),
                }
            })
            .collect()
    }

    fn parser(&self, root: &Path, known: &[TestItem]) -> Box<dyn TestOutputParser> {
        Box::new(ZigParser::new(root, known))
    }

    fn empty_hint(&self) -> &'static str {
        "No tests found. Add one to any .zig file:\n\nconst std = @import(\"std\");\n\ntest \"addition works\" {\n    try std.testing.expectEqual(4, 2 + 2);\n}\n\nand make sure build.zig has a test step (zig init makes one)."
    }
}

/// Reads `zig test` and `zig build test` output.
pub struct ZigParser {
    root: PathBuf,
    known: HashMap<String, TestItem>,
    /// The failing test whose details are being read, and the details.
    reading: Option<(String, TestResult)>,
    /// Tests reported by name (`zig test`), and failed ones (`zig build`).
    named: Vec<String>,
    build_runner: bool,
    expected: Vec<String>,
}

impl ZigParser {
    pub fn new(root: &Path, known: &[TestItem]) -> Self {
        ZigParser {
            root: root.to_path_buf(),
            known: known.iter().map(|i| (i.id.clone(), i.clone())).collect(),
            reading: None,
            named: Vec::new(),
            build_runner: false,
            expected: known.iter().map(|i| i.id.clone()).collect(),
        }
    }

    fn event(&self, id: &str, r: TestResult) -> TestEvent {
        match self.known.get(id) {
            Some(_) => TestEvent::Finished(id.to_string(), r),
            None => {
                let (module, rest) = id.split_once('.').unwrap_or(("", id));
                let label = rest
                    .split_once('.')
                    .map(|(_, n)| n)
                    .unwrap_or(rest)
                    .to_string();
                let item = TestItem {
                    id: id.to_string(),
                    groups: vec![format!("{module}.zig")],
                    label,
                    filter: String::new(),
                    target: String::new(),
                    ..Default::default()
                };
                TestEvent::Discovered(item, r)
            }
        }
    }

    fn close(&mut self) -> Vec<TestEvent> {
        match self.reading.take() {
            Some((id, mut r)) => {
                r.output = r.output.trim_end().to_string();
                // The deepest frame in the project's own files: the test's line.
                if r.location.is_none() {
                    r.location = r
                        .output
                        .lines()
                        .filter_map(|l| location(&self.root, l))
                        .find(|(p, _)| p.starts_with(&self.root) || p.is_relative());
                }
                vec![self.event(&id, r)]
            }
            None => Vec::new(),
        }
    }
}

/// `/tmp/p/src/extra.zig:6:5: 0x12547fb in test.fails here (root.zig)`:
/// the file and the 0-based line.
pub fn location(root: &Path, line: &str) -> Option<(PathBuf, usize)> {
    let t = line.trim();
    let zig = t.find(".zig:")?;
    let file = &t[..zig + 4];
    let rest = &t[zig + 5..];
    let n: usize = rest.split(':').next()?.parse().ok()?;
    let p = super::absolute(root, file);
    p.is_file().then(|| (p, n.saturating_sub(1)))
}

impl TestOutputParser for ZigParser {
    fn line(&mut self, line: &str) -> Vec<TestEvent> {
        let t = line.trim_end();
        // `zig test`: `2/4 extra.test.fails here...FAIL (TestExpectedEqual)`
        // or `...OK`, `...SKIP`; a failure's message may come between the
        // name and FAIL, on lines of its own.
        if let Some((counter, rest)) = t.split_once(' ')
            && counter.contains('/')
            && counter.split('/').all(|n| n.parse::<usize>().is_ok())
            && let Some(dots) = rest.find("...")
        {
            let mut ev = self.close();
            let id = rest[..dots].to_string();
            let verdict = rest[dots + 3..].trim();
            self.named.push(id.clone());
            let status = if verdict.starts_with("OK") {
                Some(TestStatus::Passed)
            } else if verdict.starts_with("SKIP") {
                Some(TestStatus::Ignored)
            } else if verdict.starts_with("FAIL") {
                Some(TestStatus::Failed)
            } else {
                None
            };
            match status {
                Some(TestStatus::Failed) => {
                    self.reading = Some((
                        id,
                        TestResult {
                            status: TestStatus::Failed,
                            message: verdict
                                .trim_start_matches("FAIL")
                                .trim()
                                .trim_matches(['(', ')'])
                                .to_string(),
                            ..Default::default()
                        },
                    ))
                }
                Some(s) => ev.push(self.event(
                    &id,
                    TestResult {
                        status: s,
                        ..Default::default()
                    },
                )),
                // The message first, FAIL on a later line.
                None => {
                    self.reading = Some((
                        id,
                        TestResult {
                            status: TestStatus::Failed,
                            message: verdict.to_string(),
                            ..Default::default()
                        },
                    ))
                }
            }
            return ev;
        }
        if let Some((_, r)) = &mut self.reading
            && t.starts_with("FAIL (")
        {
            let code = t.trim_start_matches("FAIL").trim().trim_matches(['(', ')']);
            r.message = if r.message.is_empty() {
                code.to_string()
            } else {
                format!("{} ({code})", r.message)
            };
            return Vec::new();
        }
        // `zig build test`: `error: 'extra.test.fails here' failed:`.
        if let Some(rest) = t.strip_prefix("error: '")
            && let Some(end) = rest.find("' failed")
        {
            let ev = self.close();
            self.build_runner = true;
            let id = rest[..end].to_string();
            self.named.push(id.clone());
            self.reading = Some((
                id,
                TestResult {
                    status: TestStatus::Failed,
                    ..Default::default()
                },
            ));
            return ev;
        }
        if t.contains("run test ") && (t.contains(" pass") || t.contains(" fail")) {
            self.build_runner = true;
        }
        let ends = t.starts_with("All ") && t.ends_with(" passed.")
            || t.ends_with(" failed.")
            || t.starts_with("failed command:")
            || t.starts_with("Build Summary:")
            || t.starts_with("error: the following test command failed");
        if ends {
            return self.close();
        }
        if let Some((_, r)) = &mut self.reading {
            let body = line.strip_prefix("       ").unwrap_or(line);
            if r.message.is_empty() && !body.trim().is_empty() && !body.contains(".zig:") {
                r.message = body.trim().to_string();
            }
            r.output.push_str(body);
            r.output.push('\n');
        }
        Vec::new()
    }

    fn finish(&mut self, exit: Option<i32>) -> Vec<TestEvent> {
        let mut ev = self.close();
        // The build runner names only failures: the others passed when it
        // ran at all.  A single `zig test` that named nothing ran nothing
        // the explorer knows.
        if exit.is_some() && (self.build_runner || (self.named.is_empty() && exit == Some(0))) {
            for id in self.expected.clone() {
                if !self.named.contains(&id) {
                    ev.push(TestEvent::Finished(
                        id,
                        TestResult {
                            status: TestStatus::Passed,
                            ..Default::default()
                        },
                    ));
                }
            }
        }
        ev
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ZIG_TEST: &str = "1/4 extra.test.passes...OK
2/4 extra.test.fails here...expected 4, found 5
FAIL (TestExpectedEqual)
/usr/lib/zig/std/testing.zig:93:17: 0x12545e4 in expectEqualInner__func_958 (std.zig)
                return error.TestExpectedEqual;
                ^
3/4 extra.test.skipped...SKIP
4/4 extra.test_0...OK
2 passed; 1 skipped; 1 failed.
error: the following test command failed with exit code 1:";

    const ZIG_BUILD: &str = "test
+- run test 4 pass, 1 skip, 1 fail (6 total)
error: 'extra.test.fails here' failed:
       expected 4, found 5
       /usr/lib/zig/std/testing.zig:93:17: 0x1254744 in expectEqualInner__func_958 (std.zig)
                       return error.TestExpectedEqual;
                       ^
failed command: ./.zig-cache/o/2b4d/test --cache-dir=./.zig-cache --seed=0x4ab097e7 --listen=-

Build Summary: 3/5 steps succeeded (1 failed); 6/8 tests passed (1 skipped, 1 failed)";

    fn items() -> Vec<TestItem> {
        let text = "const std = @import(\"std\");\ntest \"passes\" {\n}\ntest \"fails here\" {\n}\ntest \"skipped\" {\n}\ntest {\n}\ntest add {\n}\n";
        scan_file_in(Path::new("/p"), Path::new("/p/src/extra.zig"), text)
    }

    fn run(text: &str, exit: i32) -> Vec<TestEvent> {
        let mut p = ZigParser::new(Path::new("/p"), &items());
        let mut ev: Vec<TestEvent> = text.lines().flat_map(|l| p.line(l)).collect();
        ev.extend(p.finish(Some(exit)));
        ev
    }

    fn status_of(ev: &[TestEvent], id: &str) -> Option<TestStatus> {
        ev.iter().find_map(|e| match e {
            TestEvent::Finished(i, r) if i == id => Some(r.status),
            _ => None,
        })
    }

    #[test]
    fn test_blocks_are_found() {
        let it = items();
        let ids: Vec<&str> = it.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "extra.test.passes",
                "extra.test.fails here",
                "extra.test.skipped",
                "extra.decltest.add"
            ]
        );
        assert_eq!(it[1].line, 3);
        assert_eq!(it[1].filter, "fails here");
        assert_eq!(it[0].groups, ["src/extra.zig"]);
    }

    #[test]
    fn zig_test_output_names_every_test() {
        let ev = run(ZIG_TEST, 1);
        assert_eq!(
            status_of(&ev, "extra.test.passes"),
            Some(TestStatus::Passed)
        );
        assert_eq!(
            status_of(&ev, "extra.test.skipped"),
            Some(TestStatus::Ignored)
        );
        let failed = ev.iter().find_map(|e| match e {
            TestEvent::Finished(i, r) if i == "extra.test.fails here" => Some(r.clone()),
            _ => None,
        });
        let failed = failed.unwrap();
        assert_eq!(failed.status, TestStatus::Failed);
        assert_eq!(failed.message, "expected 4, found 5 (TestExpectedEqual)");
        assert!(failed.output.contains("testing.zig:93"));
        assert!(
            ev.iter()
                .any(|e| matches!(e, TestEvent::Discovered(i, _) if i.id == "extra.test_0"))
        );
        // Not named: not run.
        assert_eq!(status_of(&ev, "extra.decltest.add"), None);
    }

    #[test]
    fn the_build_runner_names_only_failures() {
        let ev = run(ZIG_BUILD, 1);
        let failed = ev.iter().find_map(|e| match e {
            TestEvent::Finished(i, r) if i == "extra.test.fails here" => Some(r.clone()),
            _ => None,
        });
        let failed = failed.unwrap();
        assert_eq!(failed.status, TestStatus::Failed);
        assert_eq!(failed.message, "expected 4, found 5");
        assert_eq!(
            status_of(&ev, "extra.test.passes"),
            Some(TestStatus::Passed)
        );
        assert_eq!(
            status_of(&ev, "extra.decltest.add"),
            Some(TestStatus::Passed)
        );
    }

    #[test]
    fn single_file_runs_filter_by_name() {
        let it = items();
        let cmds = ZigTests.run_commands(Path::new("/p"), Path::new("zig"), Some(&it[..2]));
        assert_eq!(cmds.len(), 1);
        assert_eq!(
            cmds[0].args[2..],
            ["--test-filter", "passes", "--test-filter", "fails here"]
        );
    }
}

#[cfg(test)]
mod run_tests {
    use super::*;
    use crate::testing::run_all;
    use crate::testing::*;

    /// A Zig project run for real (needs zig on PATH).
    #[test]
    #[ignore = "external: zig"]
    fn a_zig_project_runs_when_zig_is_installed() {
        let zig = crate::lang::find_on_path("zig").expect("zig is not on PATH");
        let dir = std::env::temp_dir().join(format!("rs_zig_tests_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/extra.zig"), "const std = @import(\"std\");\ntest \"passes\" {\n    try std.testing.expect(true);\n}\ntest \"fails here\" {\n    try std.testing.expectEqual(@as(i32, 4), 5);\n}\ntest \"skipped\" {\n    return error.SkipZigTest;\n}\n").unwrap();
        let s = &ZigTests;
        let items = s.scan(&dir);
        assert_eq!(items.len(), 3);
        // No build.zig: the file runs with `zig test`, every test named.
        let r = run_all(s, &dir, &zig, None);
        assert_eq!(
            r.get("extra.test.passes"),
            Some(&TestStatus::Passed),
            "{r:?}"
        );
        assert_eq!(
            r.get("extra.test.fails here"),
            Some(&TestStatus::Failed),
            "{r:?}"
        );
        assert_eq!(
            r.get("extra.test.skipped"),
            Some(&TestStatus::Ignored),
            "{r:?}"
        );
        // One test.
        let r = run_all(s, &dir, &zig, Some(&items[..1]));
        assert_eq!(
            r.get("extra.test.passes"),
            Some(&TestStatus::Passed),
            "{r:?}"
        );
        assert!(!r.contains_key("extra.test.fails here"), "{r:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
