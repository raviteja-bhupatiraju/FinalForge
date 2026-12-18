//! Haskell's tests for the Test Explorer: the test suites of the cabal packages (hspec, tasty, and
//! plain `exitcode-stdio` programs that print `name: OK`), run by `cabal test
//! --test-show-details=direct` and read from the frameworks' own output.
//!
//! Tests are found in the sources by their calls: hspec's `describe "x"` / `it "y"` (nested by
//! indentation), tasty's `testGroup` / `testCase` / `testProperty`, and the templates' `check "name"`.
//! The tree is `<suite> > groups > test`; a test the output names that the scan did not see
//! (generated, from a list) is added by the run.  Selected tests run with hspec's `--match` or
//! tasty's `-p`, per suite; a suite of another kind runs whole.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::haskell::{self, BuildTool, Component, ComponentKind};
use super::testing::{TestCommand, TestEvent, TestOutputParser, TestSupport};
use crate::testing::{TestItem, TestKind, TestResult, TestStatus};

pub struct HaskellTests;

/// A test call found in a source: `(indent, kind, name, 0-based line)`; kind is `group` or `test`.
pub fn scan_source(text: &str) -> Vec<(usize, &'static str, String, usize)> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("--") {
            continue;
        }
        let indent = line.len() - trimmed.len();
        for (word, kind) in [
            ("describe", "group"),
            ("context", "group"),
            ("testGroup", "group"),
            ("it", "test"),
            ("specify", "test"),
            ("prop", "test"),
            ("testCase", "test"),
            ("testProperty", "test"),
            ("check", "test"),
        ] {
            // The call may follow `[`, `,` or `$`: look for the word before a string.
            let mut search = 0;
            while let Some(i) = trimmed[search..].find(word) {
                let at = search + i;
                search = at + word.len();
                let before_ok = at == 0
                    || trimmed[..at]
                        .chars()
                        .next_back()
                        .is_some_and(|c| !c.is_alphanumeric() && c != '_' && c != '.' && c != '\'');
                let after = &trimmed[at + word.len()..];
                if !before_ok || !after.starts_with(' ') {
                    continue;
                }
                let after = after.trim_start();
                if let Some(rest) = after.strip_prefix('"')
                    && let Some(end) = string_end(rest)
                {
                    out.push((indent + at, kind, unescape(&rest[..end]), n));
                    break;
                }
            }
        }
    }
    out
}

fn string_end(s: &str) -> Option<usize> {
    let mut esc = false;
    for (i, c) in s.char_indices() {
        match (esc, c) {
            (true, _) => esc = false,
            (false, '\\') => esc = true,
            (false, '"') => return Some(i),
            _ => {}
        }
    }
    None
}

fn unescape(s: &str) -> String {
    s.replace("\\\"", "\"").replace("\\\\", "\\")
}

/// The test suite (package folder, component) that holds `file`: the one whose `main-is` it is, else whose source folder contains it.
fn suite_of(root: &Path, file: &Path) -> Option<(PathBuf, Component)> {
    let mut best: Option<(PathBuf, Component)> = None;
    for (dir, pkg) in haskell::packages(root) {
        for c in pkg
            .components
            .iter()
            .filter(|c| c.kind == ComponentKind::Test)
        {
            let in_dirs = if c.source_dirs.is_empty() {
                file.starts_with(&dir)
            } else {
                c.source_dirs.iter().any(|d| file.starts_with(dir.join(d)))
            };
            let is_main = !c.main_is.is_empty()
                && c.source_dirs
                    .iter()
                    .any(|d| dir.join(d).join(&c.main_is) == file);
            if is_main {
                return Some((dir, c.clone()));
            }
            if in_dirs && best.is_none() {
                best = Some((dir.clone(), c.clone()));
            }
        }
    }
    best
}

fn items_of(root: &Path, file: &Path, text: &str) -> Vec<TestItem> {
    let Some((_, suite)) = suite_of(root, file) else {
        return Vec::new();
    };
    let framework = suite.framework();
    let target = format!("test:{}", suite.name);
    let mut stack: Vec<(usize, String)> = Vec::new();
    let mut out = Vec::new();
    for (indent, kind, name, line) in scan_source(text) {
        while stack.last().is_some_and(|(i, _)| *i >= indent) {
            stack.pop();
        }
        if kind == "group" {
            stack.push((indent, name));
            continue;
        }
        let groups: Vec<String> = std::iter::once(suite.name.clone())
            .chain(stack.iter().map(|(_, g)| g.clone()))
            .collect();
        let id = format!("{}/{}", groups.join("/"), name);
        let path: Vec<&str> = groups
            .iter()
            .skip(1)
            .map(String::as_str)
            .chain(std::iter::once(name.as_str()))
            .collect();
        let filter = match framework {
            Some("hspec") => format!("/{}/", path.join("/")),
            Some("tasty") => path.join("."),
            _ => name.clone(),
        };
        out.push(TestItem {
            id,
            groups,
            label: name,
            filter,
            kind: TestKind::Unit,
            file: Some(file.to_path_buf()),
            line,
            lens_line: line,
            ignored: false,
            target: target.clone(),
        });
    }
    out
}

fn is_test_source(file: &Path) -> bool {
    file.extension().is_some_and(|e| e == "hs" || e == "lhs")
}

impl TestSupport for HaskellTests {
    fn runner_name(&self) -> &'static str {
        "cabal test"
    }

    fn scan(&self, root: &Path) -> Vec<TestItem> {
        let mut out = Vec::new();
        for (dir, pkg) in haskell::packages(root) {
            for c in pkg
                .components
                .iter()
                .filter(|c| c.kind == ComponentKind::Test)
            {
                let dirs: Vec<String> = if c.source_dirs.is_empty() {
                    vec![".".into()]
                } else {
                    c.source_dirs.clone()
                };
                for d in dirs {
                    for file in crate::testing::source_files(&dir.join(&d), "hs") {
                        if file.components().any(|c| {
                            matches!(
                                c.as_os_str().to_str(),
                                Some("dist-newstyle" | ".stack-work")
                            )
                        }) {
                            continue;
                        }
                        if let Ok(text) = std::fs::read_to_string(&file) {
                            for i in items_of(root, &file, &text) {
                                if !out.iter().any(|o: &TestItem| o.id == i.id) {
                                    out.push(i);
                                }
                            }
                        }
                    }
                }
            }
        }
        out
    }

    fn scan_file(&self, root: &Path, file: &Path, text: &str) -> Vec<TestItem> {
        if is_test_source(file) {
            items_of(root, file, text)
        } else {
            Vec::new()
        }
    }

    fn run_commands(
        &self,
        root: &Path,
        _tool: &Path,
        items: Option<&[TestItem]>,
    ) -> Vec<TestCommand> {
        let extra = haskell::split_words(&haskell::settings().test_args);
        let tool = haskell::build_tool(root);
        let program = |n: &str| haskell::find_tool(n, "").unwrap_or_else(|| PathBuf::from(n));
        let packages = haskell::packages(root);
        let framework_of = |suite: &str| {
            packages
                .iter()
                .flat_map(|(_, p)| p.components.iter())
                .find(|c| c.kind == ComponentKind::Test && c.name == suite)
                .and_then(|c| c.framework())
        };
        let mut cmds = Vec::new();
        // The IDE may not have ghcup's folder on its PATH (a program started from a launcher): cabal gets the compiler.
        let compiler: Vec<String> =
            if tool == BuildTool::Cabal && super::find_on_path("ghc").is_none() {
                haskell::find_ghc("")
                    .map(|g| vec![format!("--with-compiler={}", g.display())])
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
        let Some(items) = items else {
            let mut args: Vec<String> = match tool {
                BuildTool::Stack => vec!["test".into()],
                _ => [
                    "test".to_string(),
                    "all".into(),
                    "--test-show-details=direct".into(),
                ]
                .into_iter()
                .chain(compiler.clone())
                .collect(),
            };
            args.extend(extra);
            let prog = if tool == BuildTool::Stack {
                program("stack")
            } else {
                program("cabal")
            };
            return vec![TestCommand {
                program: prog,
                args,
                dir: root.to_path_buf(),
            }];
        };
        let mut suites: Vec<String> = Vec::new();
        for i in items {
            if !suites.contains(&i.target) {
                suites.push(i.target.clone());
            }
        }
        for target in suites {
            let suite = target.trim_start_matches("test:").to_string();
            let mine: Vec<&TestItem> = items.iter().filter(|i| i.target == target).collect();
            let mut args: Vec<String> = vec![
                "test".into(),
                target.clone(),
                "--test-show-details=direct".into(),
            ];
            match framework_of(&suite) {
                Some("hspec") => {
                    for i in &mine {
                        args.push("--test-option=--match".into());
                        args.push(format!("--test-option={}", i.filter));
                    }
                }
                Some("tasty") => {
                    let expr = mine
                        .iter()
                        .map(|i| format!("$0 == \"{}\"", i.filter.replace('"', "\\\"")))
                        .collect::<Vec<_>>()
                        .join(" || ");
                    args.push("--test-option=-p".into());
                    args.push(format!("--test-option={expr}"));
                }
                _ => {}
            }
            args.extend(compiler.clone());
            args.extend(extra.clone());
            cmds.push(TestCommand {
                program: program("cabal"),
                args,
                dir: root.to_path_buf(),
            });
        }
        cmds
    }

    fn parser(&self, root: &Path, known: &[TestItem]) -> Box<dyn TestOutputParser> {
        Box::new(HaskellParser::new(root, known))
    }

    fn empty_hint(&self) -> &'static str {
        "No tests found. Add a test-suite to the .cabal file and a Spec.hs, for example with hspec:\n\ntest-suite spec\n    type: exitcode-stdio-1.0\n    main-is: Spec.hs\n    hs-source-dirs: test\n    build-depends: base, hspec\n\nmain :: IO ()\nmain = hspec $ describe \"add\" $ it \"adds\" $ (1 + 1) `shouldBe` (2 :: Int)\n\ntasty (testCase, testProperty) works the same way."
    }
}

/// Reads the output of `cabal test --test-show-details=direct` (hspec's and tasty's trees).
pub struct HaskellParser {
    known: HashMap<String, TestItem>,
    suite: Option<String>,
    /// The groups above the current line: `(indent, name)`.
    groups: Vec<(usize, String)>,
    in_failures: bool,
    /// The failing test whose detail lines follow: its id, indent and the text so far.
    detail: Option<(String, usize, String)>,
    ran: Vec<String>,
}

impl HaskellParser {
    pub fn new(_root: &Path, known: &[TestItem]) -> Self {
        HaskellParser {
            known: known.iter().map(|i| (i.id.clone(), i.clone())).collect(),
            suite: None,
            groups: Vec::new(),
            in_failures: false,
            detail: None,
            ran: Vec::new(),
        }
    }

    fn result(status: TestStatus, message: String) -> TestResult {
        TestResult {
            status,
            message,
            ..TestResult::default()
        }
    }

    fn finish_detail(&mut self, ev: &mut Vec<TestEvent>) {
        if let Some((id, _, text)) = self.detail.take() {
            let text = text.trim().to_string();
            if !text.is_empty() {
                ev.push(TestEvent::Output(id, text));
            }
        }
    }

    fn record(&mut self, indent: usize, name: &str, status: TestStatus, ev: &mut Vec<TestEvent>) {
        let suite = self.suite.clone().unwrap_or_default();
        while self.groups.last().is_some_and(|(i, _)| *i >= indent) {
            self.groups.pop();
        }
        let mut groups = vec![suite.clone()];
        groups.extend(self.groups.iter().map(|(_, g)| g.clone()));
        let id = format!("{}/{}", groups.join("/"), name);
        // The scan may have seen it under other groups (nesting by calls differs from the output's): match by label.
        let id = if self.known.contains_key(&id) {
            id
        } else {
            let same: Vec<&TestItem> = self
                .known
                .values()
                .filter(|k| {
                    k.label == name && k.groups.first() == Some(&suite) && !self.ran.contains(&k.id)
                })
                .collect();
            match same.as_slice() {
                [one] => one.id.clone(),
                _ => id,
            }
        };
        if !self.known.contains_key(&id) {
            let item = TestItem {
                id: id.clone(),
                groups,
                label: name.to_string(),
                filter: name.to_string(),
                target: format!("test:{suite}"),
                ..TestItem::default()
            };
            self.known.insert(id.clone(), item.clone());
            ev.push(TestEvent::Discovered(
                item,
                Self::result(status, String::new()),
            ));
        } else {
            ev.push(TestEvent::Started(id.clone()));
            ev.push(TestEvent::Finished(
                id.clone(),
                Self::result(status, String::new()),
            ));
        }
        self.ran.push(id.clone());
        if status == TestStatus::Failed {
            self.detail = Some((id, indent, String::new()));
        }
    }
}

/// A tasty / plain line `name: OK` or `name: FAIL` (with `(0.00s)` after): (indent, name, passed).
fn tasty_line(line: &str) -> Option<(usize, String, bool)> {
    let trimmed = line.trim_start();
    let indent = line.len() - trimmed.len();
    let t = trimmed.trim_end();
    for (word, ok) in [("OK", true), ("FAIL", false)] {
        let body = t
            .strip_suffix(')')
            .and_then(|b| b.rfind(" (").map(|i| b[..i].trim_end()))
            .unwrap_or(t);
        if let Some(head) = body.strip_suffix(word)
            && let Some(name) = head.trim_end().strip_suffix(':')
            && !name.is_empty()
            && head.ends_with(' ')
        {
            return Some((indent, name.trim_end().to_string(), ok));
        }
    }
    None
}

/// An hspec line `name [✔]`, `name [✘]`, `name FAILED [1]`, `name [‐]` / `# PENDING`: (indent, name, status).
fn hspec_line(line: &str) -> Option<(usize, String, TestStatus)> {
    let trimmed = line.trim_start();
    let indent = line.len() - trimmed.len();
    let t = trimmed.trim_end();
    for (mark, st) in [
        ("[✔]", TestStatus::Passed),
        ("[✘]", TestStatus::Failed),
        ("[‐]", TestStatus::Ignored),
        ("[-]", TestStatus::Ignored),
    ] {
        if let Some(head) = t.strip_suffix(mark) {
            return Some((indent, head.trim_end().to_string(), st));
        }
    }
    if let Some(i) = t.rfind(" FAILED [")
        && t.ends_with(']')
    {
        return Some((indent, t[..i].to_string(), TestStatus::Failed));
    }
    if let Some(i) = t.find(" PENDING") {
        return Some((indent, t[..i].to_string(), TestStatus::Ignored));
    }
    // Older hspec without marks: a leaf is a line followed by nothing; handled as a group.
    None
}

impl TestOutputParser for HaskellParser {
    fn line(&mut self, line: &str) -> Vec<TestEvent> {
        let mut ev = Vec::new();
        let t = line.trim_end();
        if let Some(rest) = t.strip_prefix("Test suite ") {
            if let Some(name) = rest.strip_suffix(": RUNNING...") {
                self.finish_detail(&mut ev);
                self.suite = Some(name.to_string());
                self.groups.clear();
                self.in_failures = false;
                return ev;
            }
            if rest.ends_with(": PASS") || rest.ends_with(": FAIL") {
                self.finish_detail(&mut ev);
                self.suite = None;
                return ev;
            }
        }
        if self.suite.is_none() {
            return ev;
        }
        if t.trim().is_empty() {
            return ev;
        }
        if t.trim() == "Failures:" {
            self.finish_detail(&mut ev);
            self.in_failures = true;
            return ev;
        }
        if self.in_failures {
            if t.starts_with("Finished in") || t.contains(" examples, ") || t.contains(" example, ")
            {
                self.in_failures = false;
            }
            return ev;
        }
        if t.starts_with("Randomized with seed")
            || t.starts_with("Finished in")
            || t.contains(" examples, ")
            || t.contains(" example, ")
            || t.starts_with("All ") && t.contains("tests passed")
            || t.contains("tests failed")
            || t.starts_with("Running ")
        {
            self.finish_detail(&mut ev);
            return ev;
        }
        let indent = t.len() - t.trim_start().len();
        if let Some((i, name, ok)) = tasty_line(t) {
            self.finish_detail(&mut ev);
            self.record(
                i,
                &name,
                if ok {
                    TestStatus::Passed
                } else {
                    TestStatus::Failed
                },
                &mut ev,
            );
            return ev;
        }
        if let Some((i, name, st)) = hspec_line(t) {
            self.finish_detail(&mut ev);
            self.record(i, &name, st, &mut ev);
            return ev;
        }
        // Lines under a failed test (deeper than it) are its details.
        if let Some((_, at, text)) = self.detail.as_mut()
            && indent > *at
        {
            text.push_str(t.trim());
            text.push('\n');
            return ev;
        }
        self.finish_detail(&mut ev);
        // A group line.
        if !t.starts_with("Preprocessing")
            && !t.starts_with("Building")
            && !t.starts_with("Configuring")
        {
            while self.groups.last().is_some_and(|(i, _)| *i >= indent) {
                self.groups.pop();
            }
            self.groups.push((indent, t.trim().to_string()));
        }
        ev
    }

    fn finish(&mut self, _exit: Option<i32>) -> Vec<TestEvent> {
        let mut ev = Vec::new();
        self.finish_detail(&mut ev);
        ev
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HSPEC: &str = "Test suite spec: RUNNING...\n\nCalc.add\n  adds two numbers [✔]\n  is commutative [✔]\n    +++ OK, passed 100 tests.\nCalc.safeDiv\n  divides [✔]\n  refuses to divide by zero [✘]\n\nFailures:\n\n  test/Spec.hs:16:7: \n  1) Calc.safeDiv refuses to divide by zero\n       expected: Nothing\n        but got: Just 0\n\n  To rerun use: --match \"/Calc.safeDiv/refuses to divide by zero/\"\n\nRandomized with seed 1\n\nFinished in 0.0012 seconds\n4 examples, 1 failure\nTest suite spec: FAIL\n";

    const TASTY: &str = "Test suite t: RUNNING...\nCalc\n  unit tests\n    adds:                        OK\n    divides:                     OK\n    refuses to divide by zero:   FAIL\n      test/Spec.hs:14:\n      expected: Nothing\n       but got: Just 0\n  properties\n    addition is commutative:     OK (0.01s)\n      +++ OK, passed 100 tests.\n\n1 out of 4 tests failed (0.01s)\nTest suite t: FAIL\n";

    fn run(text: &str, known: &[TestItem]) -> Vec<TestEvent> {
        let mut p = HaskellParser::new(Path::new("."), known);
        let mut ev: Vec<TestEvent> = text.lines().flat_map(|l| p.line(l)).collect();
        ev.extend(p.finish(Some(1)));
        ev
    }

    fn finished(ev: &[TestEvent]) -> Vec<(String, TestStatus)> {
        ev.iter()
            .filter_map(|e| match e {
                TestEvent::Finished(id, r) | TestEvent::Discovered(TestItem { id, .. }, r) => {
                    Some((id.clone(), r.status))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn hspec_output_is_read() {
        crate::register();
        let r = finished(&run(HSPEC, &[]));
        assert_eq!(r.len(), 4, "{r:?}");
        assert_eq!(
            r[0],
            ("spec/Calc.add/adds two numbers".into(), TestStatus::Passed)
        );
        assert_eq!(
            r[3],
            (
                "spec/Calc.safeDiv/refuses to divide by zero".into(),
                TestStatus::Failed
            )
        );
    }

    #[test]
    fn tasty_output_is_read_with_failure_details() {
        crate::register();
        let ev = run(TASTY, &[]);
        let r = finished(&ev);
        assert_eq!(r.len(), 4, "{r:?}");
        assert_eq!(
            r[2],
            (
                "t/Calc/unit tests/refuses to divide by zero".into(),
                TestStatus::Failed
            )
        );
        assert_eq!(r[3].1, TestStatus::Passed);
        assert!(ev.iter().any(|e| matches!(e, TestEvent::Output(id, t) if id.ends_with("zero") && t.contains("but got: Just 0"))));
    }

    #[test]
    fn the_scan_finds_hspec_and_tasty_calls() {
        crate::register();
        let spec = "main = hspec $ do\n  describe \"Calc.add\" $ do\n    it \"adds\" $ pure ()\n    prop \"commutes\" $ \\a -> a == a\n  describe \"other\" $\n    it \"works\" $ pure ()\n";
        let found = scan_source(spec);
        let names: Vec<(&str, &str)> = found.iter().map(|(_, k, n, _)| (*k, n.as_str())).collect();
        assert_eq!(
            names,
            [
                ("group", "Calc.add"),
                ("test", "adds"),
                ("test", "commutes"),
                ("group", "other"),
                ("test", "works")
            ]
        );
        let tasty = "tests = testGroup \"All\" [ testCase \"a\" $ pure (), testProperty \"b\" p ]";
        assert_eq!(scan_source(tasty).len(), 3);
        assert!(scan_source("-- it \"commented\"\nsubmit \"x\"").is_empty());
    }

    #[test]
    fn selected_tests_run_by_framework() {
        crate::register();
        let dir = std::env::temp_dir().join(format!("rs-hs-testscan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        crate::lang::haskell_templates::create("haskell_tests", &dir, "demo").unwrap();
        let items = HaskellTests.scan(&dir);
        assert_eq!(items.len(), 4, "{items:?}");
        assert_eq!(items[0].id, "demo-test/Calc.add/adds two numbers");
        assert_eq!(items[0].filter, "/Calc.add/adds two numbers/");
        let cmds = HaskellTests.run_commands(&dir, Path::new("ghc"), Some(&items[..1]));
        assert_eq!(cmds.len(), 1);
        assert!(
            cmds[0].args.contains(&"test:demo-test".to_string())
                && cmds[0].args.contains(&"--test-option=--match".to_string())
        );
        let all = HaskellTests.run_commands(&dir, Path::new("ghc"), None);
        assert_eq!(all[0].args[..2], ["test", "all"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plain_checks_read_like_tasty() {
        crate::register();
        let out = "Test suite d-test: RUNNING...\nGreeting\n  greets a name: OK\n  greets each name: FAIL\nTest suite d-test: FAIL\n";
        let r = finished(&run(out, &[]));
        assert_eq!(
            r,
            [
                (
                    "d-test/Greeting/greets a name".to_string(),
                    TestStatus::Passed
                ),
                (
                    "d-test/Greeting/greets each name".to_string(),
                    TestStatus::Failed
                )
            ]
        );
    }
}
