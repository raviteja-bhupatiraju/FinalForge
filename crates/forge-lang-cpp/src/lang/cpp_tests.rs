//! C and C++ tests for the Test Explorer.
//!
//! * **CTest**: the tests are listed by `ctest --show-only=json-v1` in the build folder
//!   ([`find_ctest_dir`]): name, command, working folder, labels, `DISABLED`, and where
//!   `add_test` was called.  They are grouped by label, else by the folder of the
//!   `CMakeLists.txt` that defines them; `Suite.Case` names (GoogleTest's
//!   `gtest_discover_tests`, Catch2's and doctest's `catch_discover_tests`) are split into the
//!   suite and the case, and found in the sources (`TEST(Suite, Case)`, `TEST_CASE("name")`)
//!   so that a click opens the test and the editor shows Run and Debug above it.
//! * Run: `ctest -R ^(a|b)$ --output-on-failure` in the build folder, read line by line
//!   ([`CtestParser`]): `Passed`, `Failed`, `Timeout`, `Exception: ...`, `Not Run` (disabled),
//!   `Skipped` (`SKIP_RETURN_CODE`); a failed test's output is kept on its node.
//! * Debug one: the test's own command and working folder under the C++ debugger.
//! * No CTest in the project: every test program in the build folders (a file with `test` in
//!   its name) is one test, passed when it exits with 0.
//!
//! A test's id is `ctest::<name>` (`bin::<file>` for a program); its filter is the CTest name.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde_json::Value;

use super::testing::{DebugLaunch, TestCommand, TestEvent, TestOutputParser, TestSupport};
use crate::testing::{TestItem, TestKind, TestResult, TestStatus};

pub struct CppTests;

/// A test CTest knows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CtestTest {
    pub name: String,
    /// The program and its arguments.
    pub command: Vec<String>,
    pub working_dir: Option<PathBuf>,
    pub labels: Vec<String>,
    pub disabled: bool,
    /// Where `add_test` was called (0-based line).
    pub defined: Option<(PathBuf, usize)>,
}

/// The tests in the output of `ctest --show-only=json-v1`.
pub fn parse_ctest_json(text: &str) -> Vec<CtestTest> {
    let Some(start) = text.find('{') else {
        return Vec::new();
    };
    let Ok(v) = serde_json::from_str::<Value>(&text[start..]) else {
        return Vec::new();
    };
    let files: Vec<&str> = v["backtraceGraph"]["files"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let nodes = v["backtraceGraph"]["nodes"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let place = |bt: Option<u64>| -> Option<(PathBuf, usize)> {
        let node = nodes.get(bt? as usize)?;
        let file = files.get(node["file"].as_u64()? as usize)?;
        Some((
            PathBuf::from(file),
            (node["line"].as_u64().unwrap_or(1).max(1) - 1) as usize,
        ))
    };
    v["tests"]
        .as_array()
        .map(|tests| {
            tests
                .iter()
                .filter_map(|t| {
                    let name = t["name"].as_str()?.to_string();
                    let mut test = CtestTest {
                        name,
                        defined: place(t["backtrace"].as_u64()),
                        ..Default::default()
                    };
                    test.command = t["command"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(Value::as_str)
                                .map(str::to_string)
                                .collect()
                        })
                        .unwrap_or_default();
                    for p in t["properties"].as_array().into_iter().flatten() {
                        match p["name"].as_str() {
                            Some("WORKING_DIRECTORY") => {
                                test.working_dir = p["value"].as_str().map(PathBuf::from)
                            }
                            Some("LABELS") => {
                                test.labels = p["value"]
                                    .as_array()
                                    .map(|a| {
                                        a.iter()
                                            .filter_map(Value::as_str)
                                            .map(str::to_string)
                                            .collect()
                                    })
                                    .unwrap_or_else(|| {
                                        p["value"]
                                            .as_str()
                                            .map(|s| vec![s.to_string()])
                                            .unwrap_or_default()
                                    })
                            }
                            Some("DISABLED") => {
                                test.disabled = p["value"].as_bool().unwrap_or(false)
                                    || p["value"].as_str().is_some_and(|s| {
                                        matches!(
                                            s.to_ascii_uppercase().as_str(),
                                            "1" | "ON" | "TRUE" | "YES"
                                        )
                                    })
                            }
                            _ => {}
                        }
                    }
                    Some(test)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The build folder with CTest's files (`CTestTestfile.cmake`): the newest of the usual ones.
pub fn find_ctest_dir(root: &Path) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = [
        "build",
        "build-release",
        "builddir",
        "builddir-release",
        "out",
        "_build",
        "cmake-build-debug",
        "cmake-build-release",
        "build/debug",
        "build/release",
    ]
    .iter()
    .map(|s| root.join(s))
    .collect();
    dirs.push(root.to_path_buf());
    for parent in ["build", "out/build", "out", "."] {
        for e in std::fs::read_dir(root.join(parent))
            .into_iter()
            .flatten()
            .flatten()
            .take(60)
        {
            let n = e.file_name().to_string_lossy().to_string();
            if e.path().is_dir()
                && n != "build-clangd"
                && (parent != "." || n.starts_with("cmake-build") || n.starts_with("build"))
            {
                dirs.push(e.path());
            }
        }
    }
    dirs.into_iter()
        .map(|d| d.join("CTestTestfile.cmake"))
        .filter(|f| f.is_file())
        .max_by_key(|f| std::fs::metadata(f).and_then(|m| m.modified()).ok())
        .and_then(|f| f.parent().map(Path::to_path_buf))
}

fn config_of(dir: &Path) -> &'static str {
    if dir
        .to_string_lossy()
        .to_ascii_lowercase()
        .contains("release")
    {
        "Release"
    } else {
        "Debug"
    }
}

/// The tests of the build folder `dir` (CTest asked).
pub fn list_ctest(dir: &Path) -> Vec<CtestTest> {
    let Some(ctest) = super::cpp::find_tool("ctest", "") else {
        return Vec::new();
    };
    let mut cmd = std::process::Command::new(ctest);
    cmd.args(["--show-only=json-v1", "-C", config_of(dir)])
        .current_dir(dir)
        .stdin(std::process::Stdio::null());
    crate::workflow::hide_console(&mut cmd);
    cmd.output()
        .map(|o| parse_ctest_json(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default()
}

// ---- finding the tests in the sources --------------------------------------------------------

/// The tests the sources declare: GoogleTest's `TEST(Suite, Case)` (also `TEST_F`, `TYPED_TEST`) as
/// `Suite.Case`, Catch2's and doctest's `TEST_CASE("name")` as `name`, Catch2's `SCENARIO` as
/// `Scenario: name`; with their 0-based line.
pub fn scan_text(text: &str) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let t = line.trim_start();
        for mac in ["TEST_F", "TEST", "TYPED_TEST", "TEST_CASE", "SCENARIO"] {
            let Some(rest) = t.strip_prefix(mac) else {
                continue;
            };
            let Some(args) = rest.trim_start().strip_prefix('(') else {
                continue;
            };
            match mac {
                "TEST_CASE" | "SCENARIO" => {
                    let Some(q) = args.trim_start().strip_prefix('"') else {
                        continue;
                    };
                    let mut name = String::new();
                    let mut chars = q.chars();
                    while let Some(c) = chars.next() {
                        match c {
                            '\\' => {
                                if let Some(e) = chars.next() {
                                    name.push(e);
                                }
                            }
                            '"' => break,
                            c => name.push(c),
                        }
                    }
                    if !name.is_empty() {
                        out.push((
                            if mac == "SCENARIO" {
                                format!("Scenario: {name}")
                            } else {
                                name
                            },
                            n,
                        ));
                    }
                }
                _ => {
                    let inner = args.split(')').next().unwrap_or("");
                    let mut parts = inner.split(',').map(str::trim);
                    if let (Some(a), Some(b)) = (parts.next(), parts.next())
                        && !a.is_empty()
                        && !b.is_empty()
                        && a.chars().all(|c| c.is_alphanumeric() || c == '_')
                        && b.chars().all(|c| c.is_alphanumeric() || c == '_')
                    {
                        out.push((format!("{a}.{b}"), n));
                    }
                }
            }
            break;
        }
    }
    out
}

/// Test sources (`.cpp`, `.cc`, `.cxx`, `.c`) of the project: name to place.
fn source_places(root: &Path, over: Option<(&Path, &str)>) -> HashMap<String, (PathBuf, usize)> {
    let mut map = HashMap::new();
    let mut files: Vec<PathBuf> = Vec::new();
    fn walk(d: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(d)
            .into_iter()
            .flatten()
            .flatten()
            .take(2000)
        {
            let p = e.path();
            let n = e.file_name().to_string_lossy().to_string();
            if p.is_dir() {
                if depth < 6
                    && !n.starts_with('.')
                    && !n.starts_with("build")
                    && !n.starts_with("cmake-build")
                    && !matches!(
                        n.as_str(),
                        "out" | "node_modules" | "third_party" | "vendor" | "_deps" | "CMakeFiles"
                    )
                {
                    walk(&p, depth + 1, out);
                }
            } else if p.extension().is_some_and(|x| {
                matches!(
                    x.to_string_lossy().to_ascii_lowercase().as_str(),
                    "cpp" | "cc" | "cxx" | "c++" | "c" | "cu"
                )
            }) {
                out.push(p);
            }
        }
    }
    walk(root, 0, &mut files);
    for f in files {
        let text = match over {
            Some((p, t)) if crate::lsp::same_path(p, &f) => t.to_string(),
            _ => match std::fs::read_to_string(&f) {
                Ok(t) => t,
                Err(_) => continue,
            },
        };
        for (name, line) in scan_text(&text) {
            map.entry(name).or_insert((f.clone(), line));
        }
    }
    map
}

// ---- items ---------------------------------------------------------------------------------

fn make_item(
    root: &Path,
    dir: &Path,
    t: &CtestTest,
    places: &HashMap<String, (PathBuf, usize)>,
) -> TestItem {
    let defined_rel = t
        .defined
        .as_ref()
        .filter(|(f, _)| !f.starts_with(dir) || dir == root)
        .and_then(|(f, _)| {
            f.parent()
                .and_then(|p| p.strip_prefix(root).ok())
                .map(|p| p.to_string_lossy().replace('\\', "/"))
        });
    let mut groups: Vec<String> = match t.labels.first() {
        Some(l) => vec![l.clone()],
        None => vec![
            defined_rel
                .filter(|d| !d.is_empty())
                .unwrap_or_else(|| "tests".to_string()),
        ],
    };
    // `Suite.Case` (GoogleTest) and `Suite/Case`: the suite is a group.
    let (label, suite) = match t.name.split_once('.').or_else(|| t.name.split_once('/')) {
        Some((s, c)) if !s.is_empty() && !c.is_empty() && !t.name.contains(' ') => {
            (c.to_string(), Some(s.to_string()))
        }
        _ => (t.name.clone(), None),
    };
    groups.extend(suite);
    let place = places.get(&t.name).cloned().or_else(|| {
        t.defined
            .clone()
            .filter(|(f, _)| !f.starts_with(dir) && f.is_file())
    });
    let (file, line) = match place {
        Some((f, l)) => (Some(f), l),
        None => (None, 0),
    };
    TestItem {
        id: format!("ctest::{}", t.name),
        groups,
        label,
        filter: t.name.clone(),
        kind: TestKind::Unit,
        file,
        line,
        lens_line: line,
        ignored: t.disabled,
        target: dir.to_string_lossy().to_string(),
    }
}

/// Test programs of the build folders (no CTest): files with `test` in their name.
pub fn find_test_programs(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for sub in [
        "build",
        "build/bin",
        "build/tests",
        "build/test",
        "bin",
        "out",
        "builddir",
        "build-release",
        "tests",
        "test",
    ] {
        for e in std::fs::read_dir(root.join(sub))
            .into_iter()
            .flatten()
            .flatten()
        {
            let p = e.path();
            let n = e.file_name().to_string_lossy().to_ascii_lowercase();
            if n.contains("test") && is_program(&p) && !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

fn is_program(p: &Path) -> bool {
    if !p.is_file() {
        return false;
    }
    if cfg!(windows) {
        return p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let ext = p
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        return std::fs::metadata(p).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
            && !matches!(
                ext.as_str(),
                "sh" | "py"
                    | "so"
                    | "a"
                    | "o"
                    | "cmake"
                    | "txt"
                    | "json"
                    | "c"
                    | "cpp"
                    | "h"
                    | "hpp"
            );
    }
    #[allow(unreachable_code)]
    false
}

fn collect(root: &Path, over: Option<(&Path, &str)>) -> Vec<TestItem> {
    let places = source_places(root, over);
    if let Some(dir) = find_ctest_dir(root) {
        let tests = list_ctest(&dir);
        if !tests.is_empty() {
            return tests
                .iter()
                .map(|t| make_item(root, &dir, t, &places))
                .collect();
        }
    }
    // No CTest tests (yet): the test programs, else the tests the sources declare.
    let programs = find_test_programs(root);
    if !programs.is_empty() {
        return programs
            .iter()
            .map(|p| {
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                TestItem {
                    id: format!("bin::{name}"),
                    groups: vec!["test programs".into()],
                    label: name.clone(),
                    filter: name,
                    kind: TestKind::Unit,
                    target: p.to_string_lossy().to_string(),
                    ..Default::default()
                }
            })
            .collect();
    }
    let mut names: Vec<(&String, &(PathBuf, usize))> = places.iter().collect();
    names.sort();
    names
        .into_iter()
        .map(|(name, (f, l))| {
            let t = CtestTest {
                name: name.clone(),
                ..Default::default()
            };
            let mut item = make_item(root, root, &t, &places);
            item.groups = std::iter::once("sources (build to run)".to_string())
                .chain(item.groups.into_iter().skip(1))
                .collect();
            item.file = Some(f.clone());
            item.line = *l;
            item.lens_line = *l;
            item.target = String::new();
            item
        })
        .collect()
}

/// A regular expression that matches exactly CTest test `name`.
pub fn exact_regex(name: &str) -> String {
    let mut s = String::from("^");
    for c in name.chars() {
        if "\\.+*?()[]{}^$|".contains(c) {
            s.push('\\');
        }
        s.push(c);
    }
    s.push('$');
    s
}

static QUEUE: Mutex<Vec<String>> = Mutex::new(Vec::new());

impl TestSupport for CppTests {
    fn runner_name(&self) -> &'static str {
        "CTest"
    }

    fn scan(&self, root: &Path) -> Vec<TestItem> {
        collect(root, None)
    }

    fn scan_file(&self, root: &Path, file: &Path, text: &str) -> Vec<TestItem> {
        collect(root, Some((file, text)))
            .into_iter()
            .filter(|i| {
                i.file
                    .as_deref()
                    .is_some_and(|f| crate::lsp::same_path(f, file))
            })
            .collect()
    }

    fn run_commands(
        &self,
        root: &Path,
        _tool: &Path,
        items: Option<&[TestItem]>,
    ) -> Vec<TestCommand> {
        // Test programs run one by one, in the order the parsers are made.
        if items.map_or_else(
            || {
                !self.scan(root).is_empty()
                    && self.scan(root).iter().all(|i| i.id.starts_with("bin::"))
            },
            |v| v.iter().all(|i| i.id.starts_with("bin::")) && !v.is_empty(),
        ) {
            let all = self.scan(root);
            let chosen: Vec<&TestItem> = match items {
                Some(v) => v.iter().collect(),
                None => all.iter().collect(),
            };
            let mut q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
            q.clear();
            q.extend(chosen.iter().map(|i| i.id.clone()));
            return chosen
                .iter()
                .map(|i| TestCommand {
                    program: PathBuf::from(&i.target),
                    args: Vec::new(),
                    dir: Path::new(&i.target).parent().unwrap_or(root).to_path_buf(),
                })
                .collect();
        }
        let ctest = super::cpp::find_tool("ctest", "").unwrap_or_else(|| PathBuf::from("ctest"));
        let dir = find_ctest_dir(root).unwrap_or_else(|| root.join("build"));
        let mut args: Vec<String> = vec![
            "--output-on-failure".into(),
            "-C".into(),
            config_of(&dir).into(),
        ];
        if let Some(items) = items {
            let alt = items
                .iter()
                .map(|i| exact_regex(&i.filter))
                .map(|r| r[1..r.len() - 1].to_string())
                .collect::<Vec<_>>()
                .join("|");
            args.push("-R".into());
            args.push(format!("^({alt})$"));
        }
        vec![TestCommand {
            program: ctest,
            args,
            dir,
        }]
    }

    fn parser(&self, _root: &Path, known: &[TestItem]) -> Box<dyn TestOutputParser> {
        if known.iter().any(|i| i.id.starts_with("bin::")) {
            let id = {
                let mut q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
                if q.is_empty() {
                    None
                } else {
                    Some(q.remove(0))
                }
            };
            return Box::new(ProgramParser {
                id,
                output: String::new(),
            });
        }
        Box::new(CtestParser::new(known))
    }

    /// The test's own command and working folder under the debugger.
    fn debug_target(
        &self,
        root: &Path,
        _tool: &Path,
        item: &TestItem,
    ) -> Result<DebugLaunch, String> {
        if item.id.starts_with("bin::") {
            let p = PathBuf::from(&item.target);
            if !p.is_file() {
                return Err(format!(
                    "{} does not exist: build the project first (F9).",
                    p.display()
                ));
            }
            return Ok(DebugLaunch {
                name: format!("Debug test {}", item.label),
                cwd: p.parent().unwrap_or(root).to_path_buf(),
                program: p,
                args: Vec::new(),
                language: "cpp".into(),
            });
        }
        let dir = find_ctest_dir(root)
            .ok_or("There is no CTest build folder: build the project (F9) first.")?;
        let t = list_ctest(&dir).into_iter().find(|t| t.name == item.filter).ok_or_else(|| format!("CTest does not know {} any more: build the project (F9) and refresh the tests.", item.filter))?;
        let (program, args) = t.command.split_first().ok_or("The test has no command.")?;
        if !Path::new(program).is_file() && super::find_on_path(program).is_none() {
            return Err(format!(
                "{program} does not exist: build the project first (F9)."
            ));
        }
        let cwd = t.working_dir.clone().unwrap_or(dir);
        Ok(DebugLaunch {
            name: format!("Debug test {}", item.label),
            program: PathBuf::from(program),
            args: args.to_vec(),
            cwd,
            language: "cpp".into(),
        })
    }

    fn empty_hint(&self) -> &'static str {
        "No tests found. Register them with CTest in CMakeLists.txt, then configure and build:\n\nenable_testing()\nadd_executable(my_tests tests/my_tests.cpp)\nadd_test(NAME my_tests COMMAND my_tests)\n\nGoogleTest (include(GoogleTest), gtest_discover_tests(my_tests)), Catch2 (catch_discover_tests) and doctest tests are listed one by one. Without CTest, programs with \"test\" in their name in build/ run as one test each."
    }
}

// ---- reading ctest's output ---------------------------------------------------------------

/// What one result line of `ctest` says: `(name, status text, seconds)` from
/// `2/3 Test #2: fail_test ...........***Failed    0.00 sec`.
pub fn parse_result_line(line: &str) -> Option<(String, String, f64)> {
    let t = line.trim_start();
    let after = t.split_once(" Test")?.1.trim_start();
    let after = after.strip_prefix('#')?.split_once(':')?.1.trim_start();
    // The dots between the name and the status.
    let dots = after.find(" ...")?;
    let name = after[..dots].trim().to_string();
    let rest = after[dots..].trim_start_matches([' ', '.']);
    let sec_at = rest.rfind(" sec")?;
    let before = &rest[..sec_at];
    let (status, secs) = match before.rfind(char::is_whitespace) {
        Some(i) => (before[..i].trim(), before[i..].trim()),
        None => ("", before.trim()),
    };
    let seconds: f64 = secs.parse().ok()?;
    let status = status.trim_start_matches('*').trim().to_string();
    Some((
        name,
        if status.is_empty() {
            "Passed".into()
        } else {
            status
        },
        seconds,
    ))
}

/// The state of a CTest status text: passed, skipped (`Skipped`, `Not Run (Disabled)`), or failed
/// (`Failed`, `Timeout`, `Exception: SegFault`, ...).
pub fn status_of(status: &str) -> TestStatus {
    let s = status.to_ascii_lowercase();
    if s.starts_with("passed") {
        TestStatus::Passed
    } else if s.starts_with("skipped") || s.starts_with("not run") || s.contains("disabled") {
        TestStatus::Ignored
    } else {
        TestStatus::Failed
    }
}

/// The place a failure's output names: `file:12: Failure` (GoogleTest), `file:12: FAILED:`
/// (Catch2), `file:12: ERROR:` (doctest); `None` when no existing file is named.
pub fn failure_place(root: &Path, output: &str) -> Option<(PathBuf, usize)> {
    for line in output.lines() {
        let l = line.trim();
        // Also `file(12): error:` from MSVC's GoogleTest.
        let mut parts = l.splitn(3, ':');
        let (Some(file), Some(n), Some(rest)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        if !(rest.contains("Failure")
            || rest.contains("FAILED")
            || rest.contains("ERROR")
            || rest.contains("error"))
        {
            continue;
        }
        let Ok(n) = n.trim().parse::<usize>() else {
            continue;
        };
        let p = Path::new(file.trim());
        let full = if p.is_absolute() {
            p.to_path_buf()
        } else {
            root.join(p)
        };
        if full.is_file() {
            return Some((full, n.saturating_sub(1)));
        }
    }
    None
}

/// Reads `ctest --output-on-failure` output.
pub struct CtestParser {
    root: PathBuf,
    ids: HashMap<String, String>,
    /// A failed test whose output is being collected: (id, status text, seconds, output).
    open: Option<(String, String, f64, String)>,
}

impl CtestParser {
    pub fn new(known: &[TestItem]) -> Self {
        let root = known
            .iter()
            .find_map(|i| {
                i.file
                    .as_ref()
                    .and_then(|f| f.parent().map(Path::to_path_buf))
            })
            .unwrap_or_default();
        CtestParser {
            root,
            ids: known
                .iter()
                .map(|i| (i.filter.clone(), i.id.clone()))
                .collect(),
            open: None,
        }
    }

    fn close(&mut self) -> Vec<TestEvent> {
        let Some((id, status, secs, output)) = self.open.take() else {
            return Vec::new();
        };
        let output = output.trim_end().to_string();
        let location = failure_place(&self.root, &output);
        let message = output
            .lines()
            .find(|l| {
                !l.trim().is_empty()
                    && !l.trim_start().starts_with("Test command:")
                    && !l.trim_start().starts_with("Working Directory:")
                    && !l.trim_start().starts_with("Test timeout")
            })
            .map_or_else(|| status.clone(), |l| format!("{status}: {}", l.trim()));
        vec![TestEvent::Finished(
            id,
            TestResult {
                status: TestStatus::Failed,
                message,
                output,
                location,
                duration: Some(Duration::from_secs_f64(secs)),
            },
        )]
    }
}

impl TestOutputParser for CtestParser {
    fn line(&mut self, line: &str) -> Vec<TestEvent> {
        let t = line.trim_end();
        let starts = t.trim_start().strip_prefix("Start").map(|r| r.trim_start());
        if let Some(rest) = starts.filter(|r| r.starts_with(|c: char| c.is_ascii_digit())) {
            let mut ev = self.close();
            let name = rest.split_once(':').map(|(_, n)| n.trim()).unwrap_or("");
            if let Some(id) = self.ids.get(name) {
                ev.push(TestEvent::Started(id.clone()));
            }
            return ev;
        }
        if let Some((name, status, secs)) = parse_result_line(t) {
            let mut ev = self.close();
            let id = self
                .ids
                .get(&name)
                .cloned()
                .unwrap_or_else(|| format!("ctest::{name}"));
            let known = self.ids.contains_key(&name);
            let st = status_of(&status);
            let duration = Some(Duration::from_secs_f64(secs));
            if st == TestStatus::Failed {
                if !known {
                    ev.push(TestEvent::Discovered(
                        TestItem {
                            id: id.clone(),
                            groups: vec!["tests".into()],
                            label: name.clone(),
                            filter: name.clone(),
                            ..Default::default()
                        },
                        TestResult {
                            status: TestStatus::Running,
                            ..Default::default()
                        },
                    ));
                }
                self.open = Some((id, status, secs, String::new()));
            } else {
                let res = TestResult {
                    status: st,
                    message: if st == TestStatus::Ignored {
                        status
                    } else {
                        String::new()
                    },
                    duration,
                    ..Default::default()
                };
                ev.push(if known {
                    TestEvent::Finished(id, res)
                } else {
                    TestEvent::Discovered(
                        TestItem {
                            id,
                            groups: vec!["tests".into()],
                            label: name.clone(),
                            filter: name,
                            ..Default::default()
                        },
                        res,
                    )
                });
            }
            return ev;
        }
        // The summary ends the output of the last failed test.
        if t.contains("% tests passed") || t.starts_with("The following tests FAILED") {
            return self.close();
        }
        if let Some((_, _, _, out)) = self.open.as_mut() {
            out.push_str(t);
            out.push('\n');
        }
        Vec::new()
    }

    fn finish(&mut self, _exit: Option<i32>) -> Vec<TestEvent> {
        self.close()
    }
}

/// A test program run by itself: its exit code is the verdict.
pub struct ProgramParser {
    id: Option<String>,
    output: String,
}

impl TestOutputParser for ProgramParser {
    fn line(&mut self, line: &str) -> Vec<TestEvent> {
        self.output.push_str(line);
        self.output.push('\n');
        Vec::new()
    }

    fn finish(&mut self, exit: Option<i32>) -> Vec<TestEvent> {
        let Some(id) = self.id.take() else {
            return Vec::new();
        };
        let output = std::mem::take(&mut self.output).trim_end().to_string();
        let (status, message) = match exit {
            Some(0) => (TestStatus::Passed, String::new()),
            Some(c) => (TestStatus::Failed, format!("exited with code {c}")),
            None => (TestStatus::Failed, "was stopped or crashed".to_string()),
        };
        let location = failure_place(Path::new(""), &output);
        vec![TestEvent::Finished(
            id,
            TestResult {
                status,
                message,
                output,
                location,
                duration: None,
            },
        )]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = r#"{
      "kind": "ctestInfo", "version": {"major": 1, "minor": 0},
      "backtraceGraph": {
        "commands": ["add_test"], "files": ["/p/CMakeLists.txt", "/p/sub/CMakeLists.txt"],
        "nodes": [{"file": 0}, {"command": 0, "file": 0, "line": 12, "parent": 0}, {"command": 0, "file": 1, "line": 5, "parent": 0}]
      },
      "tests": [
        {"name": "pass", "command": ["/p/build/pass_test"], "backtrace": 1, "properties": [{"name": "WORKING_DIRECTORY", "value": "/p/build"}]},
        {"name": "Suite.Case", "command": ["/p/build/g", "--gtest_filter=Suite.Case"], "backtrace": 2, "properties": [{"name": "LABELS", "value": ["fast", "unit"]}, {"name": "DISABLED", "value": true}]}
      ]
    }"#;

    #[test]
    fn ctests_are_read_from_the_json() {
        crate::register();
        let t = parse_ctest_json(JSON);
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].name, "pass");
        assert_eq!(t[0].command, ["/p/build/pass_test"]);
        assert_eq!(t[0].working_dir, Some(PathBuf::from("/p/build")));
        assert_eq!(t[0].defined, Some((PathBuf::from("/p/CMakeLists.txt"), 11)));
        assert!(!t[0].disabled && t[0].labels.is_empty());
        assert_eq!(t[1].labels, ["fast", "unit"]);
        assert!(t[1].disabled);
        assert_eq!(t[1].command[1], "--gtest_filter=Suite.Case");
        assert_eq!(
            t[1].defined,
            Some((PathBuf::from("/p/sub/CMakeLists.txt"), 4))
        );
        // Text before the JSON (a warning) and garbage are tolerated.
        assert_eq!(parse_ctest_json(&format!("warning\n{JSON}")).len(), 2);
        assert!(parse_ctest_json("no json").is_empty());
    }

    #[test]
    fn items_are_grouped_by_label_folder_and_suite() {
        crate::register();
        let root = Path::new("/p");
        let t = parse_ctest_json(JSON);
        let none = HashMap::new();
        let a = make_item(root, Path::new("/p/build"), &t[0], &none);
        assert_eq!(
            (
                a.id.as_str(),
                a.groups.clone(),
                a.label.as_str(),
                a.filter.as_str()
            ),
            ("ctest::pass", vec!["tests".to_string()], "pass", "pass")
        );
        let b = make_item(root, Path::new("/p/build"), &t[1], &none);
        assert_eq!(b.groups, ["fast", "Suite"]);
        assert_eq!((b.label.as_str(), b.ignored), ("Case", true));
        let mut c = t[0].clone();
        c.defined = Some((PathBuf::from("/p/sub/CMakeLists.txt"), 5));
        assert_eq!(
            make_item(root, Path::new("/p/build"), &c, &none).groups,
            ["sub"]
        );
        // A place found in the sources wins.
        let mut places = HashMap::new();
        places.insert("Suite.Case".to_string(), (PathBuf::from("/p/t.cpp"), 9));
        let b = make_item(root, Path::new("/p/build"), &t[1], &places);
        assert_eq!(
            (b.file, b.line, b.lens_line),
            (Some(PathBuf::from("/p/t.cpp")), 9, 9)
        );
    }

    #[test]
    fn test_macros_are_found_in_sources() {
        crate::register();
        let text = "TEST(Math, Adds) {\n}\n  TEST_F(Fixture, Works) {}\nTEST_CASE(\"vectors grow\", \"[v]\") {\n}\nSCENARIO(\"a stack\") {}\nTEST_CASE(\"quote \\\" inside\") {}\nTESTING(x)\nTEST(Bad)\n";
        let found = scan_text(text);
        assert_eq!(
            found,
            [
                ("Math.Adds".to_string(), 0),
                ("Fixture.Works".to_string(), 2),
                ("vectors grow".to_string(), 3),
                ("Scenario: a stack".to_string(), 5),
                ("quote \" inside".to_string(), 6)
            ]
        );
    }

    #[test]
    fn result_lines_are_read() {
        crate::register();
        let r = parse_result_line(
            "1/3 Test #1: pass_test ........................   Passed    0.01 sec",
        )
        .unwrap();
        assert_eq!(
            (r.0.as_str(), r.1.as_str(), r.2),
            ("pass_test", "Passed", 0.01)
        );
        let r = parse_result_line(
            "2/3 Test #2: fail test ........................***Failed    1.50 sec",
        )
        .unwrap();
        assert_eq!((r.0.as_str(), r.1.as_str()), ("fail test", "Failed"));
        let r = parse_result_line(
            "3/3 Test #3: skipper ..........................***Skipped   0.00 sec",
        )
        .unwrap();
        assert_eq!(r.1, "Skipped");
        let r = parse_result_line(
            "4/5 Test #4: slow ............................***Timeout   1.00 sec",
        )
        .unwrap();
        assert_eq!(r.1, "Timeout");
        let r = parse_result_line(
            "5/5 Test #5: crash ...........................***Exception: SegFault  0.02 sec",
        )
        .unwrap();
        assert_eq!(r.1, "Exception: SegFault");
        let r = parse_result_line(
            "6/6 Test #6: off ..............................***Not Run (Disabled)   0.00 sec",
        )
        .unwrap();
        assert_eq!(r.1, "Not Run (Disabled)");
        assert!(parse_result_line("      Start 2: fail_test").is_none());
        assert!(parse_result_line("100% tests passed, 0 tests failed out of 3").is_none());
        for (s, st) in [
            ("Passed", TestStatus::Passed),
            ("Failed", TestStatus::Failed),
            ("Timeout", TestStatus::Failed),
            ("Exception: SegFault", TestStatus::Failed),
            ("Skipped", TestStatus::Ignored),
            ("Not Run (Disabled)", TestStatus::Ignored),
            (
                "Failed  Required regular expression not found",
                TestStatus::Failed,
            ),
        ] {
            assert_eq!(status_of(s), st, "{s}");
        }
    }

    #[test]
    fn a_run_becomes_results_with_the_failures_output() {
        crate::register();
        let known: Vec<TestItem> = ["pass", "fail", "skip"]
            .iter()
            .map(|n| TestItem {
                id: format!("ctest::{n}"),
                filter: n.to_string(),
                label: n.to_string(),
                ..Default::default()
            })
            .collect();
        let mut p = CtestParser::new(&known);
        let out = "Test project /p/build\n    Start 1: pass\n1/3 Test #1: pass ...........   Passed    0.00 sec\n    Start 2: fail\n2/3 Test #2: fail ...........***Failed    0.00 sec\nexpected 4 got 5\nsecond line\n    Start 3: skip\n3/3 Test #3: skip ...........***Skipped   0.00 sec\n\n67% tests passed, 1 tests failed out of 3\n\nThe following tests FAILED:\n\t  2 - fail (Failed)\n";
        let mut ev: Vec<TestEvent> = out.lines().flat_map(|l| p.line(l)).collect();
        ev.extend(p.finish(Some(8)));
        let fin: Vec<(String, TestStatus)> = ev
            .iter()
            .filter_map(|e| {
                if let TestEvent::Finished(id, r) = e {
                    Some((id.clone(), r.status))
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(
            fin,
            [
                ("ctest::pass".to_string(), TestStatus::Passed),
                ("ctest::fail".to_string(), TestStatus::Failed),
                ("ctest::skip".to_string(), TestStatus::Ignored)
            ]
        );
        let fail = ev
            .iter()
            .find_map(|e| {
                if let TestEvent::Finished(id, r) = e
                    && id == "ctest::fail"
                {
                    Some(r)
                } else {
                    None
                }
            })
            .unwrap();
        assert!(
            fail.output.contains("expected 4 got 5") && fail.output.contains("second line"),
            "{fail:?}"
        );
        assert!(
            fail.message.starts_with("Failed: expected 4 got 5"),
            "{}",
            fail.message
        );
        assert!(
            ev.iter()
                .any(|e| matches!(e, TestEvent::Started(id) if id == "ctest::fail"))
        );
        // A test the explorer did not know is discovered.
        let mut p = CtestParser::new(&[]);
        let ev = p.line("1/1 Test #1: new_one ...........   Passed    0.00 sec");
        assert!(
            matches!(&ev[0], TestEvent::Discovered(i, r) if i.id == "ctest::new_one" && r.status == TestStatus::Passed)
        );
    }

    #[test]
    fn failures_name_their_place() {
        crate::register();
        let d = std::env::temp_dir().join(format!("rs-cpptests-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("t.cpp"), "x").unwrap();
        let out = format!(
            "Running\n{}:7: Failure\nExpected equality\n",
            d.join("t.cpp").display()
        );
        assert_eq!(failure_place(&d, &out), Some((d.join("t.cpp"), 6)));
        assert_eq!(
            failure_place(&d, "t.cpp:3: FAILED:\n  REQUIRE( a == b )"),
            Some((d.join("t.cpp"), 2)),
            "relative paths"
        );
        assert_eq!(failure_place(&d, "nothing.cpp:3: Failure"), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn names_make_exact_regexes() {
        crate::register();
        assert_eq!(exact_regex("Suite.Case/0"), "^Suite\\.Case/0$");
        assert_eq!(exact_regex("a (b) [c]"), "^a \\(b\\) \\[c\\]$");
    }

    #[test]
    fn programs_exit_codes_are_verdicts() {
        crate::register();
        let mut p = ProgramParser {
            id: Some("bin::x_test".into()),
            output: String::new(),
        };
        p.line("hello");
        let ev = p.finish(Some(3));
        assert!(
            matches!(&ev[0], TestEvent::Finished(id, r) if id == "bin::x_test" && r.status == TestStatus::Failed && r.message == "exited with code 3" && r.output == "hello")
        );
        let mut p = ProgramParser {
            id: Some("bin::x_test".into()),
            output: String::new(),
        };
        assert!(
            matches!(&p.finish(Some(0))[0], TestEvent::Finished(_, r) if r.status == TestStatus::Passed)
        );
    }
}
