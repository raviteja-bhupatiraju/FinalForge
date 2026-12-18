//! Go's tests for the Test Explorer: `func TestXxx(t *testing.T)`,
//! `BenchmarkXxx(b *testing.B)`, `FuzzXxx(f *testing.F)` and
//! `ExampleXxx()` in `*_test.go` files, run by `go test -json` (test2json
//! events: packages, tests and subtests, benchmarks).
//!
//! A test's id is `<import path>::<Name>` (`example.com/m/sub::TestAdd`;
//! a subtest `...::TestAdd/negative`), the tree's group is the package's
//! import path, and subtests appear below their test when they have run.
//! A package that does not compile fails all of its tests with the
//! compiler's first message.
//!
//! Debug Test builds the package's test binary with `go test -c
//! -gcflags=all=-N -l` and runs only that test under Delve
//! (`-test.run ^Name$`) in the package's folder.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use super::testing::{DebugLaunch, TestCommand, TestEvent, TestOutputParser, TestSupport};
use crate::testing::{TestItem, TestKind, TestResult, TestStatus};

pub struct GoTests;

/// The test functions of a `_test.go` text: `(name, kind prefix, 0-based line)`.
pub fn scan_source(text: &str) -> Vec<(String, &'static str, usize)> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let Some(rest) = line.strip_prefix("func ") else {
            continue;
        };
        let Some(open) = rest.find('(') else { continue };
        let name = rest[..open].trim();
        if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
            continue; // a method (`func (r T) TestX`) has its receiver first: no name before `(`
        }
        let params = rest[open + 1..].split(')').next().unwrap_or("");
        for (prefix, arg) in [
            ("Test", "testing.T"),
            ("Benchmark", "testing.B"),
            ("Fuzz", "testing.F"),
        ] {
            if let Some(tail) = name.strip_prefix(prefix)
                && !tail.starts_with(|c: char| c.is_lowercase())
                && params.contains(arg)
            {
                out.push((name.to_string(), prefix, n));
            }
        }
        if let Some(tail) = name.strip_prefix("Example")
            && !tail.starts_with(|c: char| c.is_lowercase())
            && params.trim().is_empty()
        {
            out.push((name.to_string(), "Example", n));
        }
    }
    out
}

/// The folder of the module (`go.mod`) above `file`, and its module path.
fn module_of(file: &Path) -> Option<(PathBuf, String)> {
    let mut dir = file.parent()?;
    loop {
        if dir.join("go.mod").is_file() {
            return super::go::module_path(dir).map(|m| (dir.to_path_buf(), m));
        }
        dir = dir.parent()?;
    }
}

/// The import path of the package in folder `pkg_dir`.
fn import_path(pkg_dir: &Path) -> String {
    match module_of(&pkg_dir.join("x")) {
        Some((root, module)) => match pkg_dir.strip_prefix(&root) {
            Ok(rel) if rel.as_os_str().is_empty() => module,
            Ok(rel) => format!("{module}/{}", rel.to_string_lossy().replace('\\', "/")),
            Err(_) => module,
        },
        None => pkg_dir.to_string_lossy().to_string(),
    }
}

fn scan_file_in(file: &Path, text: &str) -> Vec<TestItem> {
    if !file
        .file_name()
        .is_some_and(|n| n.to_string_lossy().ends_with("_test.go"))
    {
        return Vec::new();
    }
    let pkg = import_path(file.parent().unwrap_or(Path::new(".")));
    scan_source(text)
        .into_iter()
        .map(|(name, prefix, line)| TestItem {
            id: format!("{pkg}::{name}"),
            groups: vec![pkg.clone()],
            label: name.clone(),
            filter: name,
            kind: if prefix == "Benchmark" {
                TestKind::Bench
            } else {
                TestKind::Unit
            },
            file: Some(file.to_path_buf()),
            line,
            lens_line: line,
            ignored: false,
            target: pkg.clone(),
        })
        .collect()
}

/// A `-run` / `-bench` regular expression for the (sub)test path `name`:
/// `TestA/b c` is `^TestA$/^b_c$` (Go writes spaces in subtests' names as
/// underscores).
pub fn run_pattern(name: &str) -> String {
    name.split('/')
        .map(|el| format!("^{}$", regex_quote(el)))
        .collect::<Vec<_>>()
        .join("/")
}

fn regex_quote(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if "\\.+*?()|[]{}^$".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The package argument for `go test` run in the module folder: `./sub`.
fn package_arg(item: &TestItem) -> Option<(PathBuf, String)> {
    let file = item.file.as_ref()?;
    let (root, _) = module_of(file)?;
    let dir = file.parent()?;
    let rel = dir.strip_prefix(&root).ok()?;
    let arg = if rel.as_os_str().is_empty() {
        ".".to_string()
    } else {
        format!("./{}", rel.to_string_lossy().replace('\\', "/"))
    };
    Some((root, arg))
}

/// The flags every `go test` of the IDE gets: `-json`, no cache, the
/// settings' tags and extra arguments.
fn base_args() -> Vec<String> {
    let s = super::go::settings();
    let mut args: Vec<String> = vec!["test".into(), "-json".into(), "-count=1".into()];
    let tags: Vec<&str> = s
        .tags
        .split([',', ' '])
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .collect();
    if !tags.is_empty() {
        args.push(format!("-tags={}", tags.join(",")));
    }
    args
}

impl TestSupport for GoTests {
    fn runner_name(&self) -> &'static str {
        "go test"
    }

    fn scan(&self, root: &Path) -> Vec<TestItem> {
        let mut out = Vec::new();
        for file in crate::testing::source_files(root, "go") {
            if file
                .components()
                .any(|c| matches!(c.as_os_str().to_str(), Some("vendor" | "testdata")))
            {
                continue;
            }
            if let Ok(text) = std::fs::read_to_string(&file) {
                out.extend(scan_file_in(&file, &text));
            }
        }
        out
    }

    fn scan_file(&self, _root: &Path, file: &Path, text: &str) -> Vec<TestItem> {
        scan_file_in(file, text)
    }

    /// `go test -list`: the tests the compiler sees (build tags, generated code).
    fn list_command(&self, root: &Path, tool: &Path) -> Option<TestCommand> {
        let mut args: Vec<String> = vec![
            "test".into(),
            "-list".into(),
            "^(Test|Benchmark|Example|Fuzz)".into(),
        ];
        args.extend(base_args().into_iter().filter(|a| a.starts_with("-tags")));
        args.push("./...".into());
        Some(TestCommand {
            program: tool.to_path_buf(),
            args,
            dir: root.to_path_buf(),
        })
    }

    fn parse_list(&self, root: &Path, output: &str, scanned: &[TestItem]) -> Vec<TestItem> {
        let mut items = scanned.to_vec();
        let known: HashSet<String> = items.iter().map(|i| i.id.clone()).collect();
        let mut names: Vec<String> = Vec::new();
        for line in output.lines() {
            let t = line.trim_end();
            if let Some(rest) = t.strip_prefix("ok ").or_else(|| t.strip_prefix("ok\t")) {
                let pkg = rest.split_whitespace().next().unwrap_or("").to_string();
                for n in names.drain(..) {
                    let id = format!("{pkg}::{n}");
                    if !known.contains(&id) && !items.iter().any(|i| i.id == id) {
                        let kind = if n.starts_with("Benchmark") {
                            TestKind::Bench
                        } else {
                            TestKind::Unit
                        };
                        items.push(TestItem {
                            id,
                            groups: vec![pkg.clone()],
                            label: n.clone(),
                            filter: n,
                            kind,
                            file: None,
                            target: pkg.clone(),
                            ..Default::default()
                        });
                    }
                }
            } else if t.starts_with("FAIL")
                || t.starts_with('#')
                || t.contains(".go:")
                || t.starts_with("?")
            {
                names.clear();
            } else if !t.is_empty() && !t.contains(char::is_whitespace) {
                names.push(t.to_string());
            }
        }
        let _ = root;
        items
    }

    fn run_commands(
        &self,
        root: &Path,
        tool: &Path,
        items: Option<&[TestItem]>,
    ) -> Vec<TestCommand> {
        let s = super::go::settings();
        let extra = super::split_words(&s.test_args);
        let Some(items) = items else {
            let mut args = base_args();
            args.push("./...".into());
            args.extend(extra);
            return vec![TestCommand {
                program: tool.to_path_buf(),
                args,
                dir: root.to_path_buf(),
            }];
        };
        // Per module folder and package: the tests as one `-run`, each
        // subtest and benchmark on its own.
        let mut order: Vec<(PathBuf, String)> = Vec::new();
        let mut tests: HashMap<(PathBuf, String), Vec<String>> = HashMap::new();
        let mut subs: Vec<((PathBuf, String), String)> = Vec::new();
        let mut benches: HashMap<(PathBuf, String), Vec<String>> = HashMap::new();
        for i in items {
            let Some(key) =
                package_arg(i).or_else(|| Some((root.to_path_buf(), "./...".to_string())))
            else {
                continue;
            };
            if !order.contains(&key) {
                order.push(key.clone());
            }
            let name = i.filter.clone();
            if i.kind == TestKind::Bench {
                benches.entry(key).or_default().push(name);
            } else if name.contains('/') {
                subs.push((key, name));
            } else {
                tests.entry(key).or_default().push(name);
            }
        }
        let mut cmds = Vec::new();
        for key in &order {
            let mut with = |run: Option<String>, bench: Option<String>| {
                let mut args = base_args();
                args.push(key.1.clone());
                match (run, bench) {
                    (Some(r), _) => {
                        args.push("-run".into());
                        args.push(r);
                    }
                    (None, Some(b)) => {
                        args.extend([
                            "-run".into(),
                            "^$".into(),
                            "-bench".into(),
                            b,
                            "-benchtime=200ms".into(),
                        ]);
                    }
                    _ => {}
                }
                args.extend(extra.clone());
                cmds.push(TestCommand {
                    program: tool.to_path_buf(),
                    args,
                    dir: key.0.clone(),
                });
            };
            if let Some(names) = tests.get(key) {
                let alt = names
                    .iter()
                    .map(|n| regex_quote(n))
                    .collect::<Vec<_>>()
                    .join("|");
                with(Some(format!("^({alt})$")), None);
            }
            for (k, name) in subs.iter().filter(|(k, _)| k == key) {
                let _ = k;
                with(Some(run_pattern(name)), None);
            }
            if let Some(names) = benches.get(key) {
                let alt = names
                    .iter()
                    .map(|n| regex_quote(n))
                    .collect::<Vec<_>>()
                    .join("|");
                with(None, Some(format!("^({alt})$")));
            }
        }
        cmds
    }

    fn parser(&self, root: &Path, known: &[TestItem]) -> Box<dyn TestOutputParser> {
        Box::new(GoParser::new(root, known))
    }

    /// The package's test binary, built with the debug flags, and only
    /// this test to run.
    fn debug_target(
        &self,
        root: &Path,
        tool: &Path,
        item: &TestItem,
    ) -> Result<DebugLaunch, String> {
        let file = item
            .file
            .clone()
            .ok_or("This test has no source file the IDE knows (build it with go test -c).")?;
        let dir = file.parent().unwrap_or(root).to_path_buf();
        let out_dir = std::env::temp_dir().join("final-forge-go-test");
        std::fs::create_dir_all(&out_dir)
            .map_err(|e| format!("Could not create {}: {e}", out_dir.display()))?;
        let stem: String = item
            .target
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '_' })
            .collect();
        let out = out_dir.join(format!(
            "{stem}{}.test{}",
            std::process::id(),
            if cfg!(windows) { ".exe" } else { "" }
        ));
        let mut cmd = std::process::Command::new(tool);
        cmd.args(["test", "-c", "-gcflags=all=-N -l", "-o"])
            .arg(&out);
        for a in base_args().into_iter().filter(|a| a.starts_with("-tags")) {
            cmd.arg(a);
        }
        cmd.arg(".")
            .current_dir(&dir)
            .stdin(std::process::Stdio::null());
        cmd.envs(super::go::go_env(tool));
        crate::workflow::hide_console(&mut cmd);
        let o = cmd.output().map_err(|e| format!("Could not run go: {e}"))?;
        if !o.status.success() {
            return Err(format!(
                "go test -c failed:\n{}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            ));
        }
        let name = if item.kind == TestKind::Bench {
            vec![
                "-test.run".to_string(),
                "^$".into(),
                "-test.bench".into(),
                run_pattern(&item.filter),
                "-test.benchtime=1x".into(),
            ]
        } else {
            vec!["-test.run".to_string(), run_pattern(&item.filter)]
        };
        let mut args = name;
        args.extend(["-test.v".to_string(), "-test.timeout=0".into()]);
        Ok(DebugLaunch {
            name: format!("Debug test {}", item.label),
            program: out,
            args,
            cwd: dir,
            language: "go".into(),
        })
    }

    fn empty_hint(&self) -> &'static str {
        "No tests found. Add a file ending in _test.go next to the code:\n\npackage mypkg\n\nimport \"testing\"\n\nfunc TestAdd(t *testing.T) {\n\tif got := Add(2, 2); got != 4 {\n\t\tt.Errorf(\"Add(2, 2) = %d, want 4\", got)\n\t}\n}\n\nBenchmarkXxx, FuzzXxx and ExampleXxx functions are listed too."
    }
}

/// Reads `go test -json` output (test2json events, and the compiler's
/// plain lines when a package does not build).
pub struct GoParser {
    root: PathBuf,
    known: HashMap<String, TestItem>,
    /// The folder of each package, from the tests the explorer knows.
    dirs: HashMap<String, PathBuf>,
    output: HashMap<String, String>,
    /// Packages in which a test finished.
    ran: HashSet<String>,
    /// The compiler's lines (not JSON).
    plain: Vec<String>,
    /// Tests that started and have not ended (benchmarks never end by themselves: the package's verdict ends them).
    open: Vec<String>,
}

impl GoParser {
    pub fn new(root: &Path, known: &[TestItem]) -> Self {
        let mut dirs = HashMap::new();
        for i in known {
            if let Some(d) = i.file.as_ref().and_then(|f| f.parent()) {
                dirs.insert(i.target.clone(), d.to_path_buf());
            }
        }
        GoParser {
            root: root.to_path_buf(),
            known: known.iter().map(|i| (i.id.clone(), i.clone())).collect(),
            dirs,
            output: HashMap::new(),
            ran: HashSet::new(),
            plain: Vec::new(),
            open: Vec::new(),
        }
    }

    fn dir_of(&self, pkg: &str) -> PathBuf {
        self.dirs
            .get(pkg)
            .cloned()
            .unwrap_or_else(|| self.root.clone())
    }

    /// The message and place of a failure from its output: the first
    /// `file.go:12: text` line, else the first non-empty line.
    fn failure(&self, pkg: &str, output: &str) -> (String, Option<(PathBuf, usize)>) {
        let dir = self.dir_of(pkg);
        for line in output.lines() {
            let t = line.trim();
            if let Some(at) = t.find(".go:") {
                let file = &t[..at + 3];
                let rest = &t[at + 4..];
                let mut parts = rest.splitn(3, ':');
                if let Some(Ok(n)) = parts.next().map(|n| n.trim().parse::<usize>())
                    && !file.contains(' ')
                {
                    let text = match parts.next() {
                        Some(a) if a.trim().parse::<usize>().is_ok() => {
                            parts.next().unwrap_or("").trim().to_string()
                        }
                        Some(a) => format!(
                            "{}{}",
                            a.trim(),
                            parts.next().map(|r| format!(":{r}")).unwrap_or_default()
                        )
                        .trim()
                        .to_string(),
                        None => String::new(),
                    };
                    let p = Path::new(file);
                    let abs = if p.is_absolute() {
                        p.to_path_buf()
                    } else {
                        dir.join(p)
                    };
                    return (text, Some((abs, n.saturating_sub(1))));
                }
            }
        }
        let first = output
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("")
            .to_string();
        (first, None)
    }

    fn subtest_item(&self, pkg: &str, test: &str) -> TestItem {
        let parts: Vec<&str> = test.split('/').collect();
        let mut groups = vec![pkg.to_string()];
        groups.extend(parts[..parts.len() - 1].iter().map(|s| s.to_string()));
        let parent = self.known.get(&format!("{pkg}::{}", parts[0]));
        TestItem {
            id: format!("{pkg}::{test}"),
            groups,
            label: parts[parts.len() - 1].to_string(),
            filter: test.to_string(),
            kind: TestKind::Unit,
            file: parent.and_then(|p| p.file.clone()),
            line: parent.map_or(0, |p| p.line),
            lens_line: parent.map_or(0, |p| p.lens_line),
            ignored: false,
            target: pkg.to_string(),
        }
    }
}

impl TestOutputParser for GoParser {
    fn line(&mut self, line: &str) -> Vec<TestEvent> {
        let t = line.trim();
        let Some(v) = t
            .starts_with('{')
            .then(|| serde_json::from_str::<Value>(t).ok())
            .flatten()
        else {
            if !t.is_empty() {
                self.plain.push(t.to_string());
            }
            return Vec::new();
        };
        let action = v["Action"].as_str().unwrap_or("");
        // Go 1.24 and later report the compiler's output as events of their own.
        if action == "build-output" || action == "build-fail" {
            for l in v["Output"].as_str().unwrap_or("").lines() {
                if !l.trim().is_empty() && !l.starts_with('#') {
                    self.plain.push(l.trim().to_string());
                }
            }
            return Vec::new();
        }
        let pkg = v["Package"].as_str().unwrap_or("").to_string();
        let test = v["Test"].as_str().unwrap_or("");
        if test.is_empty() {
            // Package level: output (the compiler's, `FAIL pkg [build failed]`) and the verdict.
            match action {
                "output" => {
                    if let Some(o) = v["Output"].as_str() {
                        for l in o.lines() {
                            let l = l.trim();
                            if !l.is_empty()
                                && !l.starts_with("FAIL")
                                && !l.starts_with("ok")
                                && !l.starts_with("PASS")
                                && !l.starts_with("coverage:")
                                && !l.starts_with("exit status")
                            {
                                self.plain.push(l.to_string());
                            }
                        }
                    }
                }
                "pass" | "fail"
                    if self
                        .open
                        .iter()
                        .any(|id| id.starts_with(&format!("{pkg}::Benchmark"))) =>
                {
                    // A benchmark has no verdict of its own: the package's is its.
                    let status = if action == "pass" {
                        TestStatus::Passed
                    } else {
                        TestStatus::Failed
                    };
                    let prefix = format!("{pkg}::");
                    let mut events = Vec::new();
                    for id in std::mem::take(&mut self.open) {
                        if !id.starts_with(&prefix) || !id[prefix.len()..].starts_with("Benchmark")
                        {
                            continue;
                        }
                        let output = self
                            .output
                            .remove(&id)
                            .unwrap_or_default()
                            .trim_end()
                            .to_string();
                        let message = output
                            .lines()
                            .rev()
                            .find(|l| l.contains("ns/op"))
                            .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
                            .unwrap_or_default();
                        let r = TestResult {
                            status,
                            message,
                            output,
                            location: None,
                            duration: v["Elapsed"].as_f64().map(Duration::from_secs_f64),
                        };
                        if self.known.contains_key(&id) {
                            events.push(TestEvent::Finished(id, r));
                        } else {
                            let item =
                                self.subtest_item(&pkg, id.strip_prefix(&prefix).unwrap_or(&id));
                            events.push(TestEvent::Discovered(item, r));
                        }
                    }
                    self.plain.clear();
                    return events;
                }
                "fail" if !self.ran.contains(&pkg) => {
                    // Nothing ran: the package did not build (or crashed): its tests fail with why.
                    let text = self.plain.join("\n");
                    let (message, location) = self.failure(&pkg, &text);
                    let message = if message.is_empty() {
                        "the package failed before running its tests".to_string()
                    } else {
                        message
                    };
                    let mut events = Vec::new();
                    let mut ids: Vec<&String> = self
                        .known
                        .iter()
                        .filter(|(_, i)| i.target == pkg)
                        .map(|(id, _)| id)
                        .collect();
                    ids.sort();
                    for id in ids {
                        events.push(TestEvent::Finished(
                            id.clone(),
                            TestResult {
                                status: TestStatus::Failed,
                                message: message.clone(),
                                output: text.clone(),
                                location: location.clone(),
                                duration: None,
                            },
                        ));
                    }
                    self.plain.clear();
                    return events;
                }
                "pass" | "fail" | "skip" => self.plain.clear(),
                _ => {}
            }
            return Vec::new();
        }
        let id = format!("{pkg}::{test}");
        match action {
            "run" => {
                self.ran.insert(pkg.clone());
                self.open.push(id.clone());
                vec![TestEvent::Started(id)]
            }
            "output" => {
                let o = v["Output"].as_str().unwrap_or("");
                let keep = !(o.starts_with("=== ")
                    || o.trim_start().starts_with("--- ")
                    || o.starts_with("PASS\n")
                    || o == "PASS"
                    || o.starts_with("FAIL\n")
                    || o.starts_with("goos:")
                    || o.starts_with("goarch:")
                    || o.starts_with("pkg:")
                    || o.starts_with("cpu:"));
                if keep {
                    self.output.entry(id).or_default().push_str(o);
                }
                Vec::new()
            }
            "pass" | "fail" | "skip" => {
                self.ran.insert(pkg.clone());
                self.open.retain(|o| *o != id);
                let status = match action {
                    "pass" => TestStatus::Passed,
                    "fail" => TestStatus::Failed,
                    _ => TestStatus::Ignored,
                };
                let output = self
                    .output
                    .remove(&id)
                    .unwrap_or_default()
                    .trim_end()
                    .to_string();
                let (message, location) = if status == TestStatus::Failed {
                    self.failure(&pkg, &output)
                } else {
                    (String::new(), None)
                };
                let duration = v["Elapsed"]
                    .as_f64()
                    .filter(|e| *e >= 0.0)
                    .map(Duration::from_secs_f64);
                let r = TestResult {
                    status,
                    message,
                    output,
                    location,
                    duration,
                };
                if self.known.contains_key(&id) {
                    vec![TestEvent::Finished(id, r)]
                } else {
                    let item = self.subtest_item(&pkg, test);
                    self.known.insert(id, item.clone());
                    vec![TestEvent::Discovered(item, r)]
                }
            }
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = "package calc\n\nimport \"testing\"\n\nfunc TestAdd(t *testing.T) {}\nfunc Testing(t *testing.T) {}\nfunc TestlowerNot(t *testing.T) {}\nfunc (s *S) TestMethod(t *testing.T) {}\nfunc BenchmarkAdd(b *testing.B) {}\nfunc FuzzAdd(f *testing.F) {}\nfunc ExampleAdd() {}\nfunc Test_x(t *testing.T) {}\nfunc TestHelper(x int) {}\n";

    #[test]
    fn test_functions_are_found() {
        crate::register();
        let found = scan_source(SOURCE);
        let names: Vec<&str> = found.iter().map(|(n, _, _)| n.as_str()).collect();
        // `Testing` and `TestlowerNot` are not tests (a lower-case letter follows `Test`); methods and wrong signatures are not either.
        assert_eq!(
            names,
            ["TestAdd", "BenchmarkAdd", "FuzzAdd", "ExampleAdd", "Test_x"]
        );
        assert_eq!(found[0].2, 4);
    }

    #[test]
    fn subtest_patterns_are_quoted() {
        crate::register();
        assert_eq!(run_pattern("TestA/b_c"), "^TestA$/^b_c$");
        assert_eq!(run_pattern("TestA/a.b(1)"), "^TestA$/^a\\.b\\(1\\)$");
    }

    fn known() -> Vec<TestItem> {
        vec![
            TestItem {
                id: "ex.com/m::TestAdd".into(),
                groups: vec!["ex.com/m".into()],
                label: "TestAdd".into(),
                filter: "TestAdd".into(),
                target: "ex.com/m".into(),
                file: Some(PathBuf::from("/p/calc_test.go")),
                ..Default::default()
            },
            TestItem {
                id: "ex.com/m::TestDiv".into(),
                groups: vec!["ex.com/m".into()],
                label: "TestDiv".into(),
                filter: "TestDiv".into(),
                target: "ex.com/m".into(),
                file: Some(PathBuf::from("/p/calc_test.go")),
                ..Default::default()
            },
        ]
    }

    fn feed(p: &mut GoParser, lines: &[&str]) -> Vec<TestEvent> {
        lines.iter().flat_map(|l| p.line(l)).collect()
    }

    #[test]
    fn test2json_events_become_results() {
        crate::register();
        let mut p = GoParser::new(Path::new("/p"), &known());
        let ev = feed(
            &mut p,
            &[
                r#"{"Action":"start","Package":"ex.com/m"}"#,
                r#"{"Action":"run","Package":"ex.com/m","Test":"TestAdd"}"#,
                r#"{"Action":"output","Package":"ex.com/m","Test":"TestAdd","Output":"=== RUN   TestAdd\n"}"#,
                r#"{"Action":"run","Package":"ex.com/m","Test":"TestAdd/neg"}"#,
                r#"{"Action":"output","Package":"ex.com/m","Test":"TestAdd/neg","Output":"    calc_test.go:12: Add(-1, -2) = 0, want -3\n"}"#,
                r#"{"Action":"fail","Package":"ex.com/m","Test":"TestAdd/neg","Elapsed":0}"#,
                r#"{"Action":"fail","Package":"ex.com/m","Test":"TestAdd","Elapsed":0.01}"#,
                r#"{"Action":"pass","Package":"ex.com/m","Test":"TestDiv","Elapsed":0}"#,
                r#"{"Action":"fail","Package":"ex.com/m","Elapsed":0.02}"#,
            ],
        );
        let finished: Vec<(&str, TestStatus)> = ev
            .iter()
            .filter_map(|e| match e {
                TestEvent::Finished(id, r) => Some((id.as_str(), r.status)),
                TestEvent::Discovered(i, r) => Some((i.id.as_str(), r.status)),
                _ => None,
            })
            .collect();
        assert_eq!(
            finished,
            [
                ("ex.com/m::TestAdd/neg", TestStatus::Failed),
                ("ex.com/m::TestAdd", TestStatus::Failed),
                ("ex.com/m::TestDiv", TestStatus::Passed)
            ]
        );
        let TestEvent::Discovered(sub, r) = &ev[2] else {
            panic!("{ev:?}")
        };
        assert_eq!(
            (sub.groups.clone(), sub.label.as_str()),
            (vec!["ex.com/m".to_string(), "TestAdd".to_string()], "neg")
        );
        assert_eq!(r.message, "Add(-1, -2) = 0, want -3");
        assert_eq!(r.location, Some((PathBuf::from("/p/calc_test.go"), 11)));
    }

    #[test]
    fn a_package_that_does_not_build_fails_its_tests() {
        crate::register();
        let mut p = GoParser::new(Path::new("/p"), &known());
        let ev = feed(
            &mut p,
            &[
                r#"# ex.com/m [ex.com/m.test]"#,
                r#"./calc.go:7:2: undefined: x"#,
                r#"{"Action":"output","Package":"ex.com/m","Output":"FAIL\tex.com/m [build failed]\n"}"#,
                r#"{"Action":"fail","Package":"ex.com/m","Elapsed":0}"#,
            ],
        );
        assert_eq!(ev.len(), 2);
        let TestEvent::Finished(id, r) = &ev[0] else {
            panic!()
        };
        assert_eq!(id, "ex.com/m::TestAdd");
        assert_eq!(
            (r.status, r.message.as_str()),
            (TestStatus::Failed, "undefined: x")
        );
        assert_eq!(r.location, Some((PathBuf::from("/p/calc.go"), 6)));
    }

    #[test]
    fn go_1_24_reports_build_output_as_events() {
        crate::register();
        let mut p = GoParser::new(Path::new("/p"), &known());
        let ev = feed(
            &mut p,
            &[
                r##"{"ImportPath":"ex.com/m [ex.com/m.test]","Action":"build-output","Output":"# ex.com/m [ex.com/m.test]\n"}"##,
                r##"{"ImportPath":"ex.com/m [ex.com/m.test]","Action":"build-output","Output":"./calc.go:2:37: undefined: c\n"}"##,
                r##"{"ImportPath":"ex.com/m [ex.com/m.test]","Action":"build-fail"}"##,
                r##"{"Action":"start","Package":"ex.com/m"}"##,
                r##"{"Action":"output","Package":"ex.com/m","Output":"FAIL\tex.com/m [build failed]\n","OutputType":"frame"}"##,
                r##"{"Action":"fail","Package":"ex.com/m","Elapsed":0,"FailedBuild":"ex.com/m [ex.com/m.test]"}"##,
            ],
        );
        let TestEvent::Finished(_, r) = &ev[0] else {
            panic!("{ev:?}")
        };
        assert_eq!(
            (r.status, r.message.as_str(), r.location.clone()),
            (
                TestStatus::Failed,
                "undefined: c",
                Some((PathBuf::from("/p/calc.go"), 1))
            )
        );
    }

    #[test]
    fn a_benchmark_ends_with_its_package() {
        crate::register();
        // As `go test -json -run ^$ -bench` prints it (go 1.27): no verdict for the benchmark itself.
        let items = vec![TestItem {
            id: "ex.com/b::BenchmarkFib".into(),
            groups: vec!["ex.com/b".into()],
            label: "BenchmarkFib".into(),
            filter: "BenchmarkFib".into(),
            target: "ex.com/b".into(),
            kind: TestKind::Bench,
            ..Default::default()
        }];
        let mut p = GoParser::new(Path::new("/p"), &items);
        let ev = feed(
            &mut p,
            &[
                r#"{"Action":"start","Package":"ex.com/b"}"#,
                r#"{"Action":"run","Package":"ex.com/b","Test":"BenchmarkFib"}"#,
                r#"{"Action":"output","Package":"ex.com/b","Test":"BenchmarkFib","Output":"=== RUN   BenchmarkFib\n","OutputType":"frame"}"#,
                r#"{"Action":"output","Package":"ex.com/b","Test":"BenchmarkFib","Output":"BenchmarkFib-56    \t   52477\t      4780 ns/op\n"}"#,
                r#"{"Action":"output","Package":"ex.com/b","Output":"PASS\n","OutputType":"frame"}"#,
                r#"{"Action":"pass","Package":"ex.com/b","Elapsed":0.308}"#,
            ],
        );
        let TestEvent::Finished(id, r) = ev.last().unwrap() else {
            panic!("{ev:?}")
        };
        assert_eq!(
            (id.as_str(), r.status, r.message.as_str()),
            (
                "ex.com/b::BenchmarkFib",
                TestStatus::Passed,
                "BenchmarkFib-56 52477 4780 ns/op"
            )
        );
    }

    #[test]
    fn selections_become_go_test_commands() {
        crate::register();
        let items = known();
        let cmds = GoTests.run_commands(Path::new("/p"), Path::new("go"), Some(&items));
        assert_eq!(cmds.len(), 1);
        assert!(cmds[0].args.contains(&"-json".to_string()));
        assert!(
            cmds[0]
                .args
                .windows(2)
                .any(|w| w[0] == "-run" && w[1] == "^(TestAdd|TestDiv)$")
        );
        let all = GoTests.run_commands(Path::new("/p"), Path::new("go"), None);
        assert_eq!(all[0].args.last().map(String::as_str), Some("./..."));
    }

    #[test]
    fn listed_tests_complete_the_scan() {
        crate::register();
        let out = "TestAdd\nTestGenerated\nBenchmarkAdd\nok  \tex.com/m\t0.003s\n";
        let items = GoTests.parse_list(Path::new("/p"), out, &known());
        let ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
        assert!(
            ids.contains(&"ex.com/m::TestGenerated") && ids.contains(&"ex.com/m::BenchmarkAdd"),
            "{ids:?}"
        );
        assert_eq!(
            items
                .iter()
                .find(|i| i.label == "BenchmarkAdd")
                .map(|i| i.kind),
            Some(TestKind::Bench)
        );
    }
}
