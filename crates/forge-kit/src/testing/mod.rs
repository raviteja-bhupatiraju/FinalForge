//! Tests for the Test Explorer: what a test is ([`TestItem`]), what
//! happened to it ([`TestResult`]), the explorer's tree ([`TestTree`]),
//! and the per-language pieces behind [`crate::lang::testing::TestSupport`]:
//!
//! * [`rust`]: `cargo test` (tests found by tree-sitter in the sources,
//!   then listed exactly by `cargo test -- --list --format terse`, doc
//!   tests and integration tests included), libtest's text output
//!   ([`libtest`]);
//! * [`zig`]: `test "name"` blocks, `zig build test` and `zig test
//!   --test-filter` ([`zig::ZigParser`]);
//! * [`nim`]: `unittest` `suite`/`test` blocks under `tests/`, `nimble
//!   test` and one file's tests with `nim c -r file "suite::test"`
//!   ([`nim::NimParser`]).
//!
//! [`runner`] runs a test command on a worker thread (standard output
//! and error merged in order) and feeds its lines to a parser.

pub mod libtest;
pub mod runner;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub use crate::lang::testing::{TestCommand, TestEvent, TestOutputParser, TestSupport};
/// Splits a long list into runs that fit a command line (FEATB-08).
pub use crate::workflow::wincmd::chunk_by_len;

/// What kind of test an item is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TestKind {
    /// A test function (`#[test]`, Zig's `test "x"`, Nim's `test "x":`).
    #[default]
    Unit,
    /// A Rust documentation test.
    Doc,
    /// A Rust benchmark (`--list` says `benchmark`).
    Bench,
}

/// One test.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TestItem {
    /// Unique in the project: `<group path>/<name>` (`p/lib/tests::adds`).
    pub id: String,
    /// The tree's groups above it, outermost first: the crate, the target,
    /// then its modules (`["p", "lib", "tests"]`).
    pub groups: Vec<String>,
    /// Its name in the tree (`adds`).
    pub label: String,
    /// What the runner selects it by (`tests::adds`).
    pub filter: String,
    pub kind: TestKind,
    /// Where it is defined: the file, the line of the function (0-based)
    /// and the line its code lens goes above (its first attribute).
    pub file: Option<PathBuf>,
    pub line: usize,
    pub lens_line: usize,
    /// Marked to be skipped (`#[ignore]`).
    pub ignored: bool,
    /// Which run target it belongs to (`lib`, `test:it`, `doc`; a file for
    /// Nim and Zig): the runner groups selected tests by it.
    pub target: String,
}

impl TestItem {
    /// The groups and the label: `p › lib › tests › adds`.
    pub fn full_name(&self) -> String {
        let mut parts = self.groups.clone();
        parts.push(self.label.clone());
        parts.join(" \u{203a} ")
    }
}

/// Where a test stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, PartialOrd, Ord, Hash)]
pub enum TestStatus {
    #[default]
    NotRun,
    Queued,
    Running,
    Passed,
    Ignored,
    Failed,
}

impl TestStatus {
    pub fn label(self) -> &'static str {
        match self {
            TestStatus::NotRun => "not run",
            TestStatus::Queued => "queued",
            TestStatus::Running => "running",
            TestStatus::Passed => "passed",
            TestStatus::Ignored => "skipped",
            TestStatus::Failed => "failed",
        }
    }
}

/// The outcome of one test in a run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TestResult {
    pub status: TestStatus,
    /// Why it failed (the panic message, the failed check).
    pub message: String,
    /// What it printed.
    pub output: String,
    /// Where it failed: the file (absolute when it could be made so) and
    /// the 0-based line.
    pub location: Option<(PathBuf, usize)>,
    pub duration: Option<Duration>,
}

/// A run's summary (`2 passed, 1 failed, 1 skipped`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub passed: usize,
    pub failed: usize,
    pub ignored: usize,
    pub not_run: usize,
}

impl Counts {
    pub fn text(&self) -> String {
        let mut parts = vec![format!("{} passed", self.passed)];
        if self.failed > 0 {
            parts.push(format!("{} failed", self.failed));
        }
        if self.ignored > 0 {
            parts.push(format!("{} skipped", self.ignored));
        }
        if self.not_run > 0 {
            parts.push(format!("{} not run", self.not_run));
        }
        parts.join(", ")
    }
}

/// A node of the explorer's tree: a group (crate, target, module) or a
/// test.
#[derive(Clone, Debug, PartialEq)]
pub enum TreeNode {
    Group {
        name: String,
        children: Vec<TreeNode>,
    },
    Test(usize),
}

/// The tests of a project with their latest results.
#[derive(Clone, Debug, Default)]
pub struct TestTree {
    pub items: Vec<TestItem>,
    pub results: BTreeMap<String, TestResult>,
}

impl TestTree {
    /// Replaces the tests; results of tests still there are kept.
    pub fn set_items(&mut self, items: Vec<TestItem>) {
        let ids: std::collections::HashSet<&str> = items.iter().map(|i| i.id.as_str()).collect();
        self.results.retain(|k, _| ids.contains(k.as_str()));
        self.items = items;
    }

    pub fn index_of(&self, id: &str) -> Option<usize> {
        self.items.iter().position(|i| i.id == id)
    }

    pub fn status(&self, id: &str) -> TestStatus {
        self.results.get(id).map(|r| r.status).unwrap_or_default()
    }

    pub fn result(&self, id: &str) -> Option<&TestResult> {
        self.results.get(id)
    }

    pub fn set_result(&mut self, id: &str, r: TestResult) {
        self.results.insert(id.to_string(), r);
    }

    pub fn set_status(&mut self, id: &str, status: TestStatus) {
        self.results.entry(id.to_string()).or_default().status = status;
    }

    /// The tests that failed in their latest run.
    pub fn failed(&self) -> Vec<&TestItem> {
        self.items
            .iter()
            .filter(|i| self.status(&i.id) == TestStatus::Failed)
            .collect()
    }

    pub fn counts(&self) -> Counts {
        let mut c = Counts::default();
        for i in &self.items {
            match self.status(&i.id) {
                TestStatus::Passed => c.passed += 1,
                TestStatus::Failed => c.failed += 1,
                TestStatus::Ignored => c.ignored += 1,
                _ => c.not_run += 1,
            }
        }
        c
    }

    /// The tests defined in `file`.
    pub fn in_file<'a>(
        &'a self,
        file: &'a Path,
    ) -> impl Iterator<Item = (usize, &'a TestItem)> + 'a {
        self.items.iter().enumerate().filter(move |(_, i)| {
            i.file
                .as_deref()
                .is_some_and(|f| crate::workspace::same_path(f, file))
        })
    }

    /// The test whose function holds `line` of `file`: the last test
    /// starting at or above it (`None` above the first).
    pub fn at_line<'a>(&'a self, file: &'a Path, line: usize) -> Option<&'a TestItem> {
        self.in_file(file)
            .map(|(_, i)| i)
            .filter(|i| i.lens_line.min(i.line) <= line)
            .max_by_key(|i| i.line)
    }

    /// The tree: groups in order of first appearance, tests in their
    /// order; tests whose full name (or group) holds `filter` (any case;
    /// empty: all).  `status`: only tests in that state.
    pub fn tree(&self, filter: &str, status: Option<TestStatus>) -> Vec<TreeNode> {
        let f = filter.trim().to_lowercase();
        let mut roots: Vec<TreeNode> = Vec::new();
        for (k, item) in self.items.iter().enumerate() {
            if !f.is_empty() && !item.full_name().to_lowercase().contains(&f) {
                continue;
            }
            if let Some(s) = status
                && self.status(&item.id) != s
            {
                continue;
            }
            let mut level = &mut roots;
            for g in &item.groups {
                let at = match level
                    .iter()
                    .position(|n| matches!(n, TreeNode::Group { name, .. } if name == g))
                {
                    Some(at) => at,
                    None => {
                        level.push(TreeNode::Group {
                            name: g.clone(),
                            children: Vec::new(),
                        });
                        level.len() - 1
                    }
                };
                let TreeNode::Group { children, .. } = &mut level[at] else {
                    unreachable!()
                };
                level = children;
            }
            level.push(TreeNode::Test(k));
        }
        roots
    }

    /// The worst status under a node (failed beats running beats passed).
    pub fn node_status(&self, node: &TreeNode) -> TestStatus {
        match node {
            TreeNode::Test(k) => self.status(&self.items[*k].id),
            TreeNode::Group { children, .. } => {
                let all: Vec<TestStatus> = children.iter().map(|c| self.node_status(c)).collect();
                if all.contains(&TestStatus::Failed) {
                    TestStatus::Failed
                } else if all.contains(&TestStatus::Running) {
                    TestStatus::Running
                } else if all.contains(&TestStatus::Queued) {
                    TestStatus::Queued
                } else if all.contains(&TestStatus::NotRun) {
                    TestStatus::NotRun
                } else if all.iter().all(|s| *s == TestStatus::Ignored) && !all.is_empty() {
                    TestStatus::Ignored
                } else if all.is_empty() {
                    TestStatus::NotRun
                } else {
                    TestStatus::Passed
                }
            }
        }
    }

    /// The tests under a node.
    pub fn node_tests(node: &TreeNode, out: &mut Vec<usize>) {
        match node {
            TreeNode::Test(k) => out.push(*k),
            TreeNode::Group { children, .. } => {
                children.iter().for_each(|c| Self::node_tests(c, out))
            }
        }
    }
}

/// Merges tests found by scanning the sources (with their locations)
/// into tests listed by the test runner (exact, complete): a listed test
/// takes a scanned one's location when their ids match; scanned tests
/// the list lacks are kept when `keep_unlisted` (the list failed to
/// build, say).
pub fn merge_listed(
    listed: Vec<TestItem>,
    scanned: &[TestItem],
    keep_unlisted: bool,
) -> Vec<TestItem> {
    let mut out: Vec<TestItem> = listed
        .into_iter()
        .map(|mut l| {
            if l.file.is_none()
                && let Some(s) = scanned.iter().find(|s| s.id == l.id)
            {
                l.file = s.file.clone();
                l.line = s.line;
                l.lens_line = s.lens_line;
                l.ignored |= s.ignored;
            }
            l
        })
        .collect();
    if keep_unlisted {
        for s in scanned {
            if !out.iter().any(|l| l.id == s.id) {
                out.push(s.clone());
            }
        }
    }
    out
}

/// `path` made absolute against `root` (`src\lib.rs` → `root\src\lib.rs`).
pub fn absolute(root: &Path, path: &str) -> PathBuf {
    let p = Path::new(path.trim());
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        root.join(p)
    }
}

/// The source files under `root` with extension `ext` (honoring
/// `.gitignore`, skipping `target`, `zig-cache` and hidden folders).
pub fn source_files(root: &Path, ext: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut walker = ignore::WalkBuilder::new(root);
    walker.hidden(true).git_ignore(true).filter_entry(|e| {
        let n = e.file_name().to_string_lossy();
        !(n == "target"
            || n == "zig-cache"
            || n == ".zig-cache"
            || n == "zig-out"
            || n == "nimcache"
            || n == "node_modules")
    });
    for e in walker.build().flatten() {
        let p = e.path();
        if p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case(ext)) {
            out.push(p.to_path_buf());
        }
        if out.len() > 5000 {
            break;
        }
    }
    out.sort();
    out
}

/// Runs every test of `root` with `support` and the tool, and returns
/// the results by id.
#[allow(dead_code)]
pub fn run_all(
    support: &dyn TestSupport,
    root: &Path,
    tool: &Path,
    items: Option<&[TestItem]>,
) -> BTreeMap<String, TestStatus> {
    let known = support.scan(root);
    let mut out = BTreeMap::new();
    for c in support.run_commands(root, tool, items) {
        let (text, code) = runner::output(&c);
        let mut p = support.parser(root, &known);
        let mut ev: Vec<TestEvent> = text.lines().flat_map(|l| p.line(l)).collect();
        ev.extend(p.finish(code));
        for e in ev {
            match e {
                TestEvent::Finished(id, r) | TestEvent::Discovered(TestItem { id, .. }, r) => {
                    out.insert(id, r.status);
                }
                _ => {}
            }
        }
    }
    out
}

/// `s` without CSI / OSC escape sequences (FEATB-31); borrowed when it has none.
pub fn strip_ansi(s: &str) -> std::borrow::Cow<'_, str> {
    if !s.contains('\u{1b}') {
        return std::borrow::Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('[') => {
                for n in it.by_ref() {
                    if ('@'..='~').contains(&n) {
                        break;
                    }
                }
            }
            Some(']') => {
                while let Some(n) = it.next() {
                    if n == '\u{7}' {
                        break;
                    }
                    if n == '\u{1b}' {
                        it.next();
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    std::borrow::Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn ansi_is_stripped() {
        assert_eq!(
            super::strip_ansi("\x1b[32mtest a ... ok\x1b[0m"),
            "test a ... ok"
        );
        assert!(matches!(
            super::strip_ansi("plain"),
            std::borrow::Cow::Borrowed(_)
        ));
        assert_eq!(super::strip_ansi("\x1b]0;t\x07x"), "x");
    }

    use super::*;

    #[test]
    // Ticket: featb_08.
    fn chunk_by_len_splits_and_keeps_order() {
        let v: Vec<String> = (0..10).map(|i| format!("test{i}")).collect();
        let chunks = chunk_by_len(&v, |s| s.len(), 20);
        assert!(chunks.len() > 1);
        let joined: Vec<&String> = chunks.iter().flat_map(|c| c.iter()).collect();
        assert_eq!(joined, v.iter().collect::<Vec<_>>());
        for c in &chunks {
            assert!(c.len() == 1 || c.iter().map(|s| s.len() + 1).sum::<usize>() <= 20);
        }
        assert!(chunk_by_len::<String>(&[], |s| s.len(), 20).is_empty());
        let big = ["x".repeat(100)];
        let one = chunk_by_len(&big, |s| s.len(), 20);
        assert_eq!(one.len(), 1);
    }

    fn item(id: &str, groups: &[&str], label: &str) -> TestItem {
        TestItem {
            id: id.into(),
            groups: groups.iter().map(|s| s.to_string()).collect(),
            label: label.into(),
            filter: label.into(),
            ..Default::default()
        }
    }

    #[test]
    fn the_tree_groups_by_crate_target_and_module_and_filters() {
        let mut t = TestTree::default();
        t.set_items(vec![
            item("p/lib/tests::a", &["p", "lib", "tests"], "a"),
            item("p/lib/tests::b", &["p", "lib", "tests"], "b"),
            item("p/test:it/c", &["p", "tests/it"], "c"),
        ]);
        let tree = t.tree("", None);
        assert_eq!(tree.len(), 1);
        let TreeNode::Group { name, children } = &tree[0] else {
            panic!()
        };
        assert_eq!(name, "p");
        assert_eq!(children.len(), 2);
        t.set_status("p/lib/tests::b", TestStatus::Failed);
        t.set_status("p/lib/tests::a", TestStatus::Passed);
        assert_eq!(t.node_status(&tree[0]), TestStatus::Failed);
        assert_eq!(
            t.counts(),
            Counts {
                passed: 1,
                failed: 1,
                ignored: 0,
                not_run: 1
            }
        );
        assert_eq!(t.counts().text(), "1 passed, 1 failed, 1 not run");
        let only_failed = t.tree("", Some(TestStatus::Failed));
        let mut ks = Vec::new();
        TestTree::node_tests(&only_failed[0], &mut ks);
        assert_eq!(ks, [1]);
        let filtered = t.tree("IT", None);
        let mut ks = Vec::new();
        TestTree::node_tests(&filtered[0], &mut ks);
        assert_eq!(ks, [2]);
        // Results of tests that went away are dropped.
        t.set_items(vec![item("p/lib/tests::a", &["p"], "a")]);
        assert_eq!(t.results.len(), 1);
    }

    #[test]
    fn listed_tests_take_the_scanned_locations() {
        let mut s = item("p/lib/tests::a", &["p"], "a");
        s.file = Some(PathBuf::from("src/lib.rs"));
        s.line = 7;
        let only_scanned = item("p/lib/tests::gone", &["p"], "gone");
        let listed = vec![
            item("p/lib/tests::a", &["p"], "a"),
            item("p/doc/x", &["p"], "x"),
        ];
        let m = merge_listed(listed.clone(), &[s.clone(), only_scanned.clone()], false);
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].line, 7);
        assert_eq!(merge_listed(listed, &[s, only_scanned], true).len(), 3);
    }
}
