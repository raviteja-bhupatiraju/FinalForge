//! OCaml's tests for the Test Explorer, run by dune.
//!
//! * a test executable (`(test (name t))`, `(tests (names a b))`) is an item `<dir>/<name>`, run by its alias
//!   `@<dir>/runtest-<name>`;
//! * a library with `(inline_tests)` (ppx_inline_test, ppx_expect) is an item `<dir>/<library> (inline tests)`
//!   run by `@<dir>/runtest`;
//! * a cram test (`foo.t`, a file or a folder) is an item run by the alias `@<dir>/foo`;
//! * Alcotest cases are listed under their executable once the suite has run (`[OK] group 0 case.`), and from
//!   the `test_case "name"` calls in the source.
//!
//! One command runs a whole run: `dune build --force --display=short @alias ...` (`dune test --force
//! --display=short` for every test), whose short display prints `name alias dir/runtest-name` before a test's
//! output and `(exit N)` when it fails.  Expect and cram tests print `File "x.t", line 1` and a diff when they
//! differ: `dune promote` accepts it (Tools > OCaml > Promote Test Changes).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::ocaml_dune::{self as dune, Kind};
use super::testing::{TestCommand, TestEvent, TestOutputParser, TestSupport};
use crate::testing::{TestItem, TestKind, TestResult, TestStatus};

pub struct OcamlTests;

fn rel(dir: &Path) -> String {
    dir.to_string_lossy().replace('\\', "/")
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

/// The `test_case "name"` calls of an Alcotest source: `(group, case, 0-based line)`.  The group is the last
/// `( "group",` string before the case.
pub fn alcotest_cases(text: &str) -> Vec<(String, String, usize)> {
    let mut out = Vec::new();
    let mut group = String::new();
    for (n, line) in text.lines().enumerate() {
        // The last `"group",` before the first test_case of the line (`Alcotest.run "suite" [ ("group", [ ...`).
        let case_at = line.find("test_case \"").unwrap_or(line.len());
        let head: Vec<char> = line[..case_at].chars().collect();
        let mut i = 0;
        while i < head.len() {
            if head[i] == '"'
                && let Some(len) = head[i + 1..].iter().position(|c| *c == '"')
            {
                let after: String = head[i + 1 + len + 1..].iter().collect();
                if after.trim_start().starts_with(',') {
                    group = head[i + 1..i + 1 + len].iter().collect();
                }
                i += len + 2;
                continue;
            }
            i += 1;
        }
        let mut rest = line;
        while let Some(i) = rest.find("test_case \"") {
            let tail = &rest[i + 11..];
            if let Some((name, after)) = tail.split_once('"') {
                out.push((group.clone(), name.to_string(), n));
                rest = after;
            } else {
                break;
            }
        }
    }
    out
}

fn items_in(root: &Path) -> Vec<TestItem> {
    let mut out = Vec::new();
    for s in dune::project_stanzas(root) {
        let dir = rel(&s.dir);
        match s.kind {
            Kind::Test => {
                for name in &s.names {
                    let source = root.join(&s.dir).join(format!("{name}.ml"));
                    let id = join(&dir, name);
                    out.push(TestItem {
                        id: id.clone(),
                        groups: if dir.is_empty() {
                            Vec::new()
                        } else {
                            vec![dir.clone()]
                        },
                        label: name.clone(),
                        filter: name.clone(),
                        kind: TestKind::Unit,
                        file: Some(source.clone()),
                        line: 0,
                        lens_line: 0,
                        ignored: false,
                        target: format!("@{}", join(&dir, &format!("runtest-{name}"))),
                    });
                    if let Ok(text) = std::fs::read_to_string(&source) {
                        for (g, c, line) in alcotest_cases(&text) {
                            let mut groups: Vec<String> =
                                out.last().map(|i| i.groups.clone()).unwrap_or_default();
                            groups.push(name.clone());
                            if !g.is_empty() {
                                groups.push(g.clone());
                            }
                            out.push(TestItem {
                                id: format!("{id}::{g}/{c}"),
                                groups,
                                label: c.clone(),
                                filter: c,
                                kind: TestKind::Unit,
                                file: Some(source.clone()),
                                line,
                                lens_line: line,
                                ignored: false,
                                target: format!("@{}", join(&dir, &format!("runtest-{name}"))),
                            });
                        }
                    }
                }
            }
            Kind::Library if s.inline_tests => {
                let name = s.names.first().cloned().unwrap_or_default();
                out.push(TestItem {
                    id: format!("{} (inline tests)", join(&dir, &name)),
                    groups: if dir.is_empty() {
                        Vec::new()
                    } else {
                        vec![dir.clone()]
                    },
                    label: format!("{name} (inline tests)"),
                    filter: name.clone(),
                    kind: TestKind::Unit,
                    file: Some(root.join(&s.dir)),
                    line: 0,
                    lens_line: 0,
                    ignored: false,
                    target: format!("@{}", join(&dir, "runtest")),
                });
            }
            _ => {}
        }
    }
    // Cram tests: `x.t` files and folders anywhere (a few levels deep).
    fn crams(root: &Path, relp: &Path, depth: usize, out: &mut Vec<TestItem>) {
        let Ok(rd) = std::fs::read_dir(root.join(relp)) else {
            return;
        };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || matches!(name.as_str(), "_build" | "_opam" | "node_modules")
            {
                continue;
            }
            let p = relp.join(&name);
            if let Some(stem) = name.strip_suffix(".t") {
                let dir = rel(relp);
                out.push(TestItem {
                    id: join(&dir, &name),
                    groups: if dir.is_empty() {
                        Vec::new()
                    } else {
                        vec![dir.clone()]
                    },
                    label: name.clone(),
                    filter: stem.to_string(),
                    kind: TestKind::Unit,
                    file: Some(e.path()),
                    line: 0,
                    lens_line: 0,
                    ignored: false,
                    target: format!("@{}", join(&dir, stem)),
                });
            } else if e.path().is_dir() && depth > 0 {
                crams(root, &p, depth - 1, out);
            }
        }
    }
    crams(root, Path::new(""), 4, &mut out);
    out
}

impl TestSupport for OcamlTests {
    fn runner_name(&self) -> &'static str {
        "dune test"
    }

    fn scan(&self, root: &Path) -> Vec<TestItem> {
        items_in(root)
    }

    fn scan_file(&self, root: &Path, file: &Path, _text: &str) -> Vec<TestItem> {
        items_in(root)
            .into_iter()
            .filter(|i| i.file.as_deref() == Some(file))
            .collect()
    }

    /// One command: every test, or the aliases of the selected ones (a case selects its executable).
    fn run_commands(
        &self,
        root: &Path,
        tool: &Path,
        items: Option<&[TestItem]>,
    ) -> Vec<TestCommand> {
        let mut args: Vec<String> = vec!["--force".into(), "--display=short".into()];
        let selected: Option<Vec<String>> =
            items.map(|its| its.iter().map(|i| i.id.clone()).collect());
        *SELECTION.lock().unwrap_or_else(|e| e.into_inner()) = selected.clone();
        match items {
            None => {
                args.insert(0, "test".into());
            }
            Some(its) => {
                args.insert(0, "build".into());
                let mut aliases: Vec<String> = Vec::new();
                for i in its {
                    if !aliases.contains(&i.target) && !i.target.is_empty() {
                        aliases.push(i.target.clone());
                    }
                }
                if aliases.is_empty() {
                    args[0] = "test".into();
                }
                args.extend(aliases);
            }
        }
        vec![TestCommand {
            program: tool.to_path_buf(),
            args,
            dir: root.to_path_buf(),
        }]
    }

    fn parser(&self, root: &Path, known: &[TestItem]) -> Box<dyn TestOutputParser> {
        let selected = SELECTION.lock().unwrap_or_else(|e| e.into_inner()).clone();
        Box::new(DuneParser::new(root, known, selected))
    }

    fn empty_hint(&self) -> &'static str {
        "No tests found. Add a test executable to a dune file:\n\n(test\n (name test_x))\n\nwith test_x.ml beside it (assert, Alcotest, ppx_expect), or a (library ... (inline_tests)) with let%expect_test."
    }
}

/// The items the command being run was asked for (`None`: every test); set by `run_commands` and read by the
/// parser of the run, which has no other way to know which tests passed silently.
static SELECTION: Mutex<Option<Vec<String>>> = Mutex::new(None);

/// Reads `dune build --display=short` output.
pub struct DuneParser {
    root: PathBuf,
    known: Vec<TestItem>,
    selected: Option<Vec<String>>,
    started: Vec<String>,
    failed: HashSet<String>,
    /// The item the following lines are the output of.
    current: Option<String>,
    /// Lines of a `File "..."` block that has no owner yet.
    pre: Vec<String>,
    /// The exe whose Alcotest cases are being read.
    exe: Option<String>,
}

/// `   name alias dir/runtest-name (exit 1)` -> (name, alias path, exit).
pub fn parse_alias_line(line: &str) -> Option<(String, String, Option<i32>)> {
    let t = line.trim();
    let (name, rest) = t.split_once(" alias ")?;
    if name.contains(' ') || name.is_empty() {
        return None;
    }
    let (alias, exit) = match rest.split_once(" (exit ") {
        Some((a, e)) => (a.trim(), e.trim_end_matches(')').trim().parse().ok()),
        None => (rest.trim(), None),
    };
    Some((name.to_string(), alias.to_string(), exit))
}

/// `[OK]   group   0   case.` -> (ok, group, case)
pub fn parse_alcotest_line(line: &str) -> Option<(&'static str, String, String)> {
    let t = line.trim_start();
    let (status, rest) = [("[OK]", "ok"), ("[FAIL]", "fail"), ("[SKIP]", "skip")]
        .into_iter()
        .find_map(|(tag, status)| t.strip_prefix(tag).map(|r| (status, r)))?;
    let mut words = rest.split_whitespace();
    let group = words.next()?.to_string();
    let _index = words.next()?.parse::<usize>().ok()?;
    let case = words.collect::<Vec<_>>().join(" ");
    Some((status, group, case.trim_end_matches('.').to_string()))
}

impl DuneParser {
    pub fn new(root: &Path, known: &[TestItem], selected: Option<Vec<String>>) -> Self {
        DuneParser {
            root: root.to_path_buf(),
            known: known.to_vec(),
            selected,
            started: Vec::new(),
            failed: HashSet::new(),
            current: None,
            pre: Vec::new(),
            exe: None,
        }
    }

    fn resolve(&self, name: &str, alias: &str) -> Option<String> {
        let (dir, last) = alias.rsplit_once('/').unwrap_or(("", alias));
        let by_alias = |a: &str| {
            self.known
                .iter()
                .find(|i| i.target == format!("@{a}") && !i.id.contains("::"))
                .map(|i| i.id.clone())
        };
        by_alias(alias)
            .filter(|_| last != "runtest")
            .or_else(|| {
                self.known
                    .iter()
                    .find(|i| i.id == join(dir, name))
                    .map(|i| i.id.clone())
            })
            .or_else(|| by_alias(alias))
    }

    fn fail(&mut self, id: &str, message: String) -> Vec<TestEvent> {
        self.failed.insert(id.to_string());
        vec![TestEvent::Finished(
            id.to_string(),
            TestResult {
                status: TestStatus::Failed,
                message,
                ..Default::default()
            },
        )]
    }
}

impl TestOutputParser for DuneParser {
    fn line(&mut self, raw: &str) -> Vec<TestEvent> {
        let line = raw.trim_end();
        if let Some((name, alias, exit)) = parse_alias_line(line) {
            let Some(id) = self.resolve(&name, &alias) else {
                return Vec::new();
            };
            self.exe = Some(id.clone());
            self.current = Some(id.clone());
            let mut ev = vec![TestEvent::Started(id.clone())];
            if !self.started.contains(&id) {
                self.started.push(id.clone());
            }
            if let Some(code) = exit.filter(|c| *c != 0) {
                let message = self
                    .pre
                    .iter()
                    .find(|l| {
                        !l.starts_with("File ")
                            && !l.trim().is_empty()
                            && !l.starts_with(char::is_numeric)
                            && !l.trim_start().starts_with('^')
                    })
                    .cloned()
                    .unwrap_or_else(|| format!("exit {code}"));
                for p in std::mem::take(&mut self.pre) {
                    ev.push(TestEvent::Output(id.clone(), p));
                }
                ev.extend(self.fail(&id, message));
            } else {
                self.pre.clear();
            }
            return ev;
        }
        if let Some(rest) = line.strip_prefix("File \"") {
            // `File "test/bar.t", line 1, ...` (cram, expect tests): the owner is the item of that file.
            let file = rest.split('"').next().unwrap_or("");
            let abs = self.root.join(file);
            self.pre.clear();
            self.pre.push(line.to_string());
            let owner = self
                .known
                .iter()
                .find(|i| i.file.as_deref() == Some(abs.as_path()) && !i.id.contains("::"))
                .or_else(|| {
                    // An expect test inside a library: the item of the library folder.
                    self.known.iter().find(|i| {
                        i.id.ends_with("(inline tests)")
                            && i.file.as_deref().is_some_and(|d| abs.starts_with(d))
                    })
                });
            if let Some(i) = owner.map(|i| i.id.clone()) {
                self.current = Some(i.clone());
                if !self.started.contains(&i) {
                    self.started.push(i.clone());
                }
                let mut ev = vec![TestEvent::Started(i.clone())];
                ev.extend(self.fail(&i, format!("{file} differs from what the test printed (dune promote accepts the new output)")));
                ev.push(TestEvent::Output(i, line.to_string()));
                return ev;
            }
            self.current = None;
            return Vec::new();
        }
        if let Some((status, group, case)) = parse_alcotest_line(line) {
            let exe = self.exe.clone().unwrap_or_default();
            let known = self
                .known
                .iter()
                .find(|i| {
                    i.id.starts_with(&format!("{exe}::"))
                        && i.label == case
                        && i.groups.last().is_some_and(|g| *g == group)
                })
                .map(|i| i.id.clone());
            let result = match status {
                "ok" => TestResult {
                    status: TestStatus::Passed,
                    ..Default::default()
                },
                "skip" => TestResult {
                    status: TestStatus::Ignored,
                    ..Default::default()
                },
                _ => TestResult {
                    status: TestStatus::Failed,
                    message: format!("{group} / {case} failed"),
                    ..Default::default()
                },
            };
            return match known {
                Some(id) => vec![TestEvent::Finished(id, result)],
                None => {
                    let id = format!("{exe}::{group}/{case}");
                    let item = TestItem {
                        id,
                        groups: vec![exe.clone(), group],
                        label: case.clone(),
                        filter: case,
                        target: String::new(),
                        ..Default::default()
                    };
                    vec![TestEvent::Discovered(item, result)]
                }
            };
        }
        match &self.current {
            Some(id) if !line.trim().is_empty() => {
                vec![TestEvent::Output(id.clone(), line.to_string())]
            }
            _ => {
                if !line.trim().is_empty() {
                    self.pre.push(line.to_string());
                }
                Vec::new()
            }
        }
    }

    fn finish(&mut self, exit: Option<i32>) -> Vec<TestEvent> {
        let mut ev = Vec::new();
        if exit.is_none() {
            return ev;
        }
        // What was asked for and did not fail passed (cram and expect tests print nothing when they pass), when dune got to run them.
        let asked: Vec<String> = match &self.selected {
            Some(s) => s.clone(),
            None => self.known.iter().map(|i| i.id.clone()).collect(),
        };
        let built = !self.started.is_empty() || exit == Some(0);
        if built {
            for id in asked {
                if !self.failed.contains(&id)
                    && !id.contains("::")
                    && self.known.iter().any(|i| i.id == id)
                {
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

    fn project() -> PathBuf {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let d = std::env::temp_dir().join(format!(
            "rs-ocaml-tests-{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("test")).unwrap();
        std::fs::create_dir_all(d.join("lib")).unwrap();
        std::fs::create_dir_all(d.join("test/ok.t")).unwrap();
        std::fs::write(d.join("test/dune"), "(tests (names test_a test_b))").unwrap();
        std::fs::write(d.join("test/test_a.ml"), "let () = Alcotest.run \"s\" [ (\"math\", [ Alcotest.test_case \"adds\" `Quick f; Alcotest.test_case \"subs\" `Quick g ]) ]").unwrap();
        std::fs::write(d.join("test/test_b.ml"), "").unwrap();
        std::fs::write(d.join("test/bar.t"), "  $ echo hi\n  hi\n").unwrap();
        std::fs::write(d.join("lib/dune"), "(library (name mylib) (inline_tests))").unwrap();
        d
    }

    #[test]
    fn tests_are_found_in_dune_files_and_sources() {
        crate::register();
        let d = project();
        let items = OcamlTests.scan(&d);
        let ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "lib/mylib (inline tests)",
                "test/test_a",
                "test/test_a::math/adds",
                "test/test_a::math/subs",
                "test/test_b",
                "test/bar.t",
                "test/ok.t"
            ]
        );
        let adds = items.iter().find(|i| i.label == "adds").unwrap();
        assert_eq!(
            (adds.groups.clone(), adds.target.as_str()),
            (
                vec!["test".to_string(), "test_a".into(), "math".into()],
                "@test/runtest-test_a"
            )
        );
        assert_eq!(
            items.iter().find(|i| i.id == "test/bar.t").unwrap().target,
            "@test/bar"
        );
    }

    #[test]
    fn a_selection_is_one_dune_command() {
        crate::register();
        let d = project();
        let items = OcamlTests.scan(&d);
        let all = OcamlTests.run_commands(&d, Path::new("dune"), None);
        assert_eq!(all[0].args, ["test", "--force", "--display=short"]);
        let some = OcamlTests.run_commands(
            &d,
            Path::new("dune"),
            Some(&[items[3].clone(), items[2].clone(), items[4].clone()]),
        );
        assert_eq!(some.len(), 1);
        assert_eq!(
            some[0].args,
            [
                "build",
                "--force",
                "--display=short",
                "@test/runtest-test_a",
                "@test/runtest-test_b"
            ]
        );
    }

    #[test]
    fn the_short_display_is_read() {
        crate::register();
        assert_eq!(
            parse_alias_line("      test_b alias test/runtest-test_b (exit 1)"),
            Some(("test_b".into(), "test/runtest-test_b".into(), Some(1)))
        );
        assert_eq!(
            parse_alias_line("   test_calc alias test/runtest-test_calc"),
            Some(("test_calc".into(), "test/runtest-test_calc".into(), None))
        );
        assert_eq!(parse_alias_line("    ocamlopt test/test_calc.exe"), None);
        assert_eq!(
            parse_alcotest_line("  [OK]          clamp          0   inside."),
            Some(("ok", "clamp".into(), "inside".into()))
        );
        assert_eq!(
            parse_alcotest_line("  [FAIL]        clamp          3   bad range."),
            Some(("fail", "clamp".into(), "bad range".into()))
        );
        assert_eq!(parse_alcotest_line("Testing `x'."), None);
    }

    #[test]
    fn a_run_marks_passes_and_failures_and_alcotest_cases() {
        crate::register();
        let d = project();
        let items = OcamlTests.scan(&d);
        let mut p = DuneParser::new(&d, &items, None);
        let mut ev = Vec::new();
        for l in [
            "      test_a alias test/runtest-test_a",
            "Testing `s'.",
            "  [OK]          math          0   adds.",
            "  [FAIL]        math          1   subs.",
            "File \"test/dune\", line 1, characters 21-27:",
            "1 | (tests (names test_a test_b))",
            "                         ^^^^^^",
            "      test_b alias test/runtest-test_b (exit 1)",
            "boom",
            "File \"test/bar.t\", line 1, characters 0-0:",
            "-  hi",
            "+  ho",
        ] {
            ev.extend(p.line(l));
        }
        ev.extend(p.finish(Some(1)));
        let finished = |id: &str| {
            ev.iter().rev().find_map(|e| match e {
                TestEvent::Finished(i, r) if i == id => Some(r.status),
                _ => None,
            })
        };
        assert_eq!(finished("test/test_a::math/adds"), Some(TestStatus::Passed));
        assert_eq!(finished("test/test_a::math/subs"), Some(TestStatus::Failed));
        assert_eq!(finished("test/test_b"), Some(TestStatus::Failed));
        assert_eq!(finished("test/bar.t"), Some(TestStatus::Failed));
        assert_eq!(finished("test/test_a"), Some(TestStatus::Passed));
        assert_eq!(
            finished("test/ok.t"),
            Some(TestStatus::Passed),
            "a cram test that prints nothing passed"
        );
        assert!(
            ev.iter()
                .any(|e| matches!(e, TestEvent::Output(i, l) if i == "test/test_b" && l == "boom"))
        );
    }

    #[test]
    fn alcotest_sources_are_scanned() {
        crate::register();
        let c = alcotest_cases(
            "[ (\"a\", [ test_case \"x\" `Quick f ]);\n  (\"b\", [ Alcotest.test_case \"y z\" `Slow g; Alcotest.test_case \"w\" `Quick h ]) ]",
        );
        assert_eq!(
            c,
            [
                ("a".into(), "x".into(), 0),
                ("b".into(), "y z".into(), 1),
                ("b".into(), "w".into(), 1)
            ]
        );
    }
}
