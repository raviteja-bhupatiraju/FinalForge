//! Rust's tests: `#[test]` functions found with tree-sitter, listed and
//! run by `cargo test`, read from libtest's output ([`super::libtest`]),
//! built for the debugger with `cargo test --no-run`.
//!
//! A test's id is `<package>/<target>/<libtest name>`: the package from
//! the nearest `Cargo.toml`, the target from the file (`lib`, `bin`,
//! `bin:x`, `test:x`, `bench:x`, `example:x`, `doc`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::libtest::{self, Line};
use super::{
    TestCommand, TestEvent, TestItem, TestKind, TestOutputParser, TestResult, TestStatus,
    TestSupport,
};
use crate::lang::testing::DebugLaunch;

pub struct RustTests;

/// The most bytes of test filters one command line carries (Windows stops at
/// about 32,000 characters in all).
const FILTER_BYTES: usize = 8000;

/// The package folder and name of `file` (the nearest `Cargo.toml` with
/// a `[package]` at or below `root`).
pub fn package_of(root: &Path, file: &Path) -> Option<(PathBuf, String)> {
    let mut dir = if file.is_dir() { file } else { file.parent()? };
    loop {
        let manifest = dir.join("Cargo.toml");
        if manifest.is_file()
            && let Some(name) = package_name(&manifest)
        {
            return Some((dir.to_path_buf(), name));
        }
        if crate::designer::workspace::same_path(dir, root) {
            return None;
        }
        dir = dir.parent()?;
    }
}

/// `[package] name` of a manifest.
pub fn package_name(manifest: &Path) -> Option<String> {
    let text = std::fs::read_to_string(manifest).ok()?;
    let doc: toml_edit::DocumentMut = text.parse().ok()?;
    doc.get("package")?
        .get("name")?
        .as_str()
        .map(str::to_string)
}

fn is_workspace(root: &Path) -> bool {
    std::fs::read_to_string(root.join("Cargo.toml"))
        .ok()
        .and_then(|t| t.parse::<toml_edit::DocumentMut>().ok())
        .is_some_and(|d| d.get("workspace").is_some())
}

/// The target and module path of a source file of the package in
/// `pkg_dir` (see the module docs; `#[path]` and the like are left to
/// the list).
pub fn target_and_modules(pkg_dir: &Path, file: &Path) -> (String, Vec<String>) {
    let rel = file.strip_prefix(pkg_dir).unwrap_or(file);
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .collect();
    let stem = |p: &str| p.trim_end_matches(".rs").to_string();
    let modules = |rest: &[String]| -> Vec<String> {
        let mut m: Vec<String> = rest.iter().map(|p| stem(p)).collect();
        if m.last()
            .is_some_and(|l| l == "mod" || l == "main" || l == "lib")
        {
            m.pop();
        }
        m
    };
    match parts.first().map(String::as_str) {
        Some("src") if parts.get(1).is_some_and(|p| p == "bin") && parts.len() >= 3 => {
            let name = stem(&parts[2]);
            (
                format!("bin:{name}"),
                if parts.len() > 3 {
                    modules(&parts[3..])
                } else {
                    Vec::new()
                },
            )
        }
        Some("src") => {
            let target = if pkg_dir.join("src").join("lib.rs").is_file() {
                "lib"
            } else {
                "bin"
            };
            (target.into(), modules(&parts[1..]))
        }
        Some(dir @ ("tests" | "benches" | "examples")) if parts.len() >= 2 => {
            let kind = match dir {
                "tests" => "test",
                "benches" => "bench",
                _ => "example",
            };
            let name = stem(&parts[1]);
            (
                format!("{kind}:{name}"),
                if parts.len() > 2 {
                    modules(&parts[2..])
                } else {
                    Vec::new()
                },
            )
        }
        _ => ("lib".into(), modules(&parts)),
    }
}

/// The `#[test]` functions of `text` (Rust source): `(module path inside
/// the file, name, fn line, first attribute line, ignored)`.
pub fn scan_source(text: &str) -> Vec<(Vec<String>, String, usize, usize, bool)> {
    let mut parser = tree_sitter::Parser::new();
    if parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .is_err()
    {
        return Vec::new();
    }
    let Some(tree) = parser.parse(text, None) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    walk(tree.root_node(), text.as_bytes(), &mut Vec::new(), &mut out);
    out
}

fn walk(
    node: tree_sitter::Node,
    src: &[u8],
    mods: &mut Vec<String>,
    out: &mut Vec<(Vec<String>, String, usize, usize, bool)>,
) {
    let mut cursor = node.walk();
    let children: Vec<tree_sitter::Node> = node.children(&mut cursor).collect();
    let mut attrs: Vec<tree_sitter::Node> = Vec::new();
    for child in children {
        match child.kind() {
            "attribute_item" => {
                attrs.push(child);
                continue;
            }
            "line_comment" | "block_comment" => continue,
            "function_item" => {
                let texts: Vec<String> = attrs
                    .iter()
                    .map(|a| a.utf8_text(src).unwrap_or("").to_string())
                    .collect();
                if texts.iter().any(|t| is_test_attribute(t))
                    && let Some(name) = child
                        .child_by_field_name("name")
                        .and_then(|n| n.utf8_text(src).ok())
                {
                    let ignored = texts.iter().any(|t| {
                        let t = t.trim_start_matches("#[").trim_start();
                        t.starts_with("ignore")
                    });
                    let lens = attrs
                        .first()
                        .map_or(child.start_position().row, |a| a.start_position().row);
                    out.push((
                        mods.clone(),
                        name.to_string(),
                        child.start_position().row,
                        lens,
                        ignored,
                    ));
                }
            }
            "mod_item" => {
                if let (Some(name), Some(body)) = (
                    child
                        .child_by_field_name("name")
                        .and_then(|n| n.utf8_text(src).ok()),
                    child.child_by_field_name("body"),
                ) {
                    mods.push(name.to_string());
                    walk(body, src, mods, out);
                    mods.pop();
                }
            }
            _ => {}
        }
        attrs.clear();
    }
}

/// `#[test]`, `#[tokio::test]`, `#[async_std::test(...)]`, `#[rstest]`.
fn is_test_attribute(attr: &str) -> bool {
    let inner = attr
        .trim()
        .trim_start_matches("#[")
        .trim_end_matches(']')
        .trim();
    let path = inner.split(['(', ' ', '=']).next().unwrap_or("");
    path == "test" || path.ends_with("::test") || path == "rstest" || path == "wasm_bindgen_test"
}

/// The tests of one file of a package.
fn scan_file_in(pkg_dir: &Path, pkg: &str, file: &Path, text: &str) -> Vec<TestItem> {
    let (target, file_mods) = target_and_modules(pkg_dir, file);
    scan_source(text)
        .into_iter()
        .map(|(mods, name, line, lens, ignored)| {
            let mut path = file_mods.clone();
            path.extend(mods);
            let filter = if path.is_empty() {
                name.clone()
            } else {
                format!("{}::{name}", path.join("::"))
            };
            let mut groups = vec![pkg.to_string(), libtest::target_label(&target)];
            groups.extend(path.iter().cloned());
            TestItem {
                id: format!("{pkg}/{target}/{filter}"),
                groups,
                label: name,
                filter,
                kind: TestKind::Unit,
                file: Some(file.to_path_buf()),
                line,
                lens_line: lens,
                ignored,
                target: target.clone(),
            }
        })
        .collect()
}

/// A test the runner names: its item (without a location unless it is a
/// doc test).
fn listed_item(
    root: &Path,
    pkg_dir: Option<&Path>,
    pkg: &str,
    target: &str,
    name: &str,
    bench: bool,
) -> TestItem {
    if target == "doc"
        && let Some((file, what, line)) = libtest::doc_test_parts(name)
    {
        let rel = file.replace('\\', "/");
        let path = [
            root.join(&rel),
            pkg_dir.map(|d| d.join(&rel)).unwrap_or_default(),
        ]
        .into_iter()
        .find(|p| p.is_file());
        let line0 = line.saturating_sub(1);
        return TestItem {
            id: format!("{pkg}/doc/{name}"),
            groups: vec![pkg.to_string(), libtest::target_label("doc"), rel.clone()],
            label: format!("{what} (line {line})"),
            filter: name.to_string(),
            kind: TestKind::Doc,
            file: path,
            // The doc comment's code block: a few lines above the item.
            line: line0,
            lens_line: line0,
            ignored: false,
            target: "doc".into(),
        };
    }
    let parts: Vec<&str> = name.split("::").collect();
    let mut groups = vec![pkg.to_string(), libtest::target_label(target)];
    groups.extend(parts[..parts.len() - 1].iter().map(|s| s.to_string()));
    TestItem {
        id: format!("{pkg}/{target}/{name}"),
        groups,
        label: parts.last().unwrap_or(&name).to_string(),
        filter: name.to_string(),
        kind: if bench {
            TestKind::Bench
        } else {
            TestKind::Unit
        },
        file: None,
        line: 0,
        lens_line: 0,
        ignored: false,
        target: target.to_string(),
    }
}

/// Which package and target the output is in, from cargo's `Running` and
/// `Doc-tests` lines.
#[derive(Default)]
struct Context {
    pkg: String,
    pkg_dir: Option<PathBuf>,
    target: String,
    /// Crate names (`my_crate`) to package names (`my-crate`).
    crates: HashMap<String, (String, Option<PathBuf>)>,
}

impl Context {
    fn new(root: &Path, known: &[TestItem]) -> Self {
        let mut c = Context::default();
        for i in known {
            if let Some(pkg) = i.groups.first() {
                let dir = i
                    .file
                    .as_deref()
                    .and_then(|f| package_of(root, f))
                    .map(|(d, _)| d);
                let e = c
                    .crates
                    .entry(pkg.replace('-', "_"))
                    .or_insert((pkg.clone(), None));
                if e.1.is_none() {
                    e.1 = dir;
                }
            }
        }
        if let Some(name) = package_name(&root.join("Cargo.toml")) {
            c.crates
                .entry(name.replace('-', "_"))
                .or_insert((name.clone(), Some(root.to_path_buf())));
            c.pkg = name;
            c.pkg_dir = Some(root.to_path_buf());
        }
        c
    }

    fn line(&mut self, root: &Path, l: &Line) {
        match l {
            Line::Running { source, .. } => {
                self.target = libtest::target_of_source(source);
                let file = super::absolute(root, &source.replace('\\', "/"));
                if let Some((dir, name)) = package_of(root, &file) {
                    self.crates
                        .entry(name.replace('-', "_"))
                        .or_insert((name.clone(), Some(dir.clone())));
                    self.pkg = name;
                    self.pkg_dir = Some(dir);
                }
            }
            Line::DocTests(krate) => {
                self.target = "doc".into();
                if let Some((pkg, dir)) = self.crates.get(&krate.replace('-', "_")) {
                    self.pkg = pkg.clone();
                    self.pkg_dir = dir.clone();
                } else {
                    self.pkg = krate.to_string();
                }
            }
            _ => {}
        }
    }
}

impl TestSupport for RustTests {
    fn runner_name(&self) -> &'static str {
        "cargo test"
    }

    fn scan(&self, root: &Path) -> Vec<TestItem> {
        let mut out = Vec::new();
        let mut pkgs: HashMap<PathBuf, Option<(PathBuf, String)>> = HashMap::new();
        for file in super::source_files(root, "rs") {
            let Ok(text) = std::fs::read_to_string(&file) else {
                continue;
            };
            if !text.contains("test") {
                continue;
            }
            let dir = file.parent().unwrap_or(root).to_path_buf();
            let pkg = pkgs
                .entry(dir)
                .or_insert_with(|| package_of(root, &file))
                .clone();
            if let Some((pkg_dir, name)) = pkg {
                out.extend(scan_file_in(&pkg_dir, &name, &file, &text));
            }
        }
        out
    }

    fn scan_file(&self, root: &Path, file: &Path, text: &str) -> Vec<TestItem> {
        match package_of(root, file) {
            Some((pkg_dir, name)) => scan_file_in(&pkg_dir, &name, file, text),
            None => Vec::new(),
        }
    }

    fn list_command(&self, root: &Path, tool: &Path) -> Option<TestCommand> {
        let mut args = vec!["test", "--no-fail-fast"];
        if is_workspace(root) {
            args.push("--workspace");
        }
        args.extend(["--", "--list", "--format", "terse"]);
        Some(TestCommand::new(tool, &args, root))
    }

    fn parse_list(&self, root: &Path, output: &str, scanned: &[TestItem]) -> Vec<TestItem> {
        let mut cx = Context::new(root, scanned);
        let mut listed = Vec::new();
        for line in output.lines() {
            let l = libtest::classify(line);
            match l {
                Line::Listed { name, bench } => listed.push(listed_item(
                    root,
                    cx.pkg_dir.as_deref(),
                    &cx.pkg,
                    &cx.target,
                    name,
                    bench,
                )),
                _ => cx.line(root, &l),
            }
        }
        let mut items = super::merge_listed(listed, scanned, false);
        // Ignored is not in the list: the scan knows.
        for i in &mut items {
            if let Some(s) = scanned.iter().find(|s| s.id == i.id) {
                i.ignored = s.ignored;
            }
        }
        items
    }

    fn run_commands(
        &self,
        root: &Path,
        tool: &Path,
        items: Option<&[TestItem]>,
    ) -> Vec<TestCommand> {
        let Some(items) = items else {
            let mut args = vec!["test", "--no-fail-fast"];
            if is_workspace(root) {
                args.push("--workspace");
            }
            return vec![TestCommand::new(tool, &args, root)];
        };
        let mut pkgs: Vec<&str> = Vec::new();
        for i in items {
            let p = i.groups.first().map(String::as_str).unwrap_or("");
            if !pkgs.contains(&p) {
                pkgs.push(p);
            }
        }
        let mut out = Vec::new();
        for pkg in pkgs {
            let mine: Vec<&TestItem> = items
                .iter()
                .filter(|i| i.groups.first().map(String::as_str).unwrap_or("") == pkg)
                .collect();
            let (docs, units): (Vec<&TestItem>, Vec<&TestItem>) =
                mine.into_iter().partition(|i| i.kind == TestKind::Doc);
            let base = |extra: &[String]| {
                let mut a: Vec<String> = vec!["test".into(), "--no-fail-fast".into()];
                if !pkg.is_empty() {
                    a.push("-p".into());
                    a.push(pkg.into());
                }
                a.extend(extra.iter().cloned());
                a
            };
            if !units.is_empty() {
                let mut targets: Vec<String> = Vec::new();
                for i in &units {
                    let flag = match i.target.split_once(':') {
                        None if i.target == "bin" => vec!["--bin".to_string(), pkg.to_string()],
                        None => vec!["--lib".to_string()],
                        Some((kind, name)) => vec![format!("--{kind}"), name.to_string()],
                    };
                    if !targets.windows(flag.len()).any(|w| w == flag.as_slice()) {
                        targets.extend(flag);
                    }
                }
                // FEATB-08: a long selection becomes several command lines.
                for chunk in super::chunk_by_len(&units, |i| i.filter.len(), FILTER_BYTES) {
                    let mut args = base(&targets);
                    args.push("--".into());
                    args.push("--exact".into());
                    if chunk.iter().any(|i| i.ignored) {
                        args.push("--include-ignored".into());
                    }
                    args.extend(chunk.iter().map(|i| i.filter.clone()));
                    out.push(TestCommand {
                        program: tool.to_path_buf(),
                        args,
                        dir: root.to_path_buf(),
                    });
                }
            }
            if !docs.is_empty() {
                for chunk in super::chunk_by_len(&docs, |i| i.filter.len(), FILTER_BYTES) {
                    let mut args = base(&["--doc".to_string()]);
                    args.push("--".into());
                    args.extend(chunk.iter().map(|i| i.filter.clone()));
                    out.push(TestCommand {
                        program: tool.to_path_buf(),
                        args,
                        dir: root.to_path_buf(),
                    });
                }
            }
        }
        out
    }

    fn parser(&self, root: &Path, known: &[TestItem]) -> Box<dyn TestOutputParser> {
        Box::new(RustParser::new(root, known))
    }

    fn debug_target(
        &self,
        root: &Path,
        tool: &Path,
        item: &TestItem,
    ) -> Result<DebugLaunch, String> {
        if item.kind == TestKind::Doc {
            return Err("Doc tests run inside rustdoc and cannot be debugged; move the code into a #[test] to debug it.".into());
        }
        let pkg = item.groups.first().cloned().unwrap_or_default();
        let mut args: Vec<String> = vec![
            "test".into(),
            "--no-run".into(),
            "--message-format=json".into(),
        ];
        if !pkg.is_empty() {
            args.extend(["-p".into(), pkg.clone()]);
        }
        let (kind, name) = match item.target.split_once(':') {
            Some((k, n)) => (k.to_string(), n.to_string()),
            None if item.target == "bin" => ("bin".to_string(), pkg.clone()),
            None => ("lib".to_string(), String::new()),
        };
        if kind == "lib" {
            args.push("--lib".into());
        } else {
            args.extend([format!("--{kind}"), name.clone()]);
        }
        let mut cmd = std::process::Command::new(tool);
        cmd.args(&args)
            .current_dir(root)
            .stdin(std::process::Stdio::null());
        super::runner::no_console(&mut cmd);
        let out = cmd
            .output()
            .map_err(|e| format!("Could not run cargo: {e}"))?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        let mut exe = None;
        for m in cargo_metadata::Message::parse_stream(stdout.as_bytes()).flatten() {
            if let cargo_metadata::Message::CompilerArtifact(a) = m
                && a.profile.test
                && let Some(e) = a.executable
            {
                let kinds: Vec<String> = a.target.kind.iter().map(|k| k.to_string()).collect();
                let matches = match kind.as_str() {
                    "lib" => kinds.iter().any(|k| k.contains("lib")),
                    k => kinds.iter().any(|x| x == k) && a.target.name == name,
                };
                if matches || exe.is_none() {
                    exe = Some(PathBuf::from(e.as_std_path()));
                }
            }
        }
        let Some(program) = exe else {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(format!("The test program did not build:\n{}", err.trim()));
        };
        let cwd = package_of(root, item.file.as_deref().unwrap_or(root))
            .map(|(d, _)| d)
            .unwrap_or_else(|| root.to_path_buf());
        Ok(DebugLaunch {
            name: format!("Debug test {}", item.filter),
            program,
            args: vec![
                item.filter.clone(),
                "--exact".into(),
                "--nocapture".into(),
                "--test-threads=1".into(),
                "--include-ignored".into(),
            ],
            cwd,
            language: "rust".into(),
        })
    }

    fn empty_hint(&self) -> &'static str {
        "No tests found. Add one to any .rs file:\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn it_works() {\n        assert_eq!(2 + 2, 4);\n    }\n}\n\nthen click Refresh (or save the file)."
    }
}

/// Reads `cargo test` output into results.
pub struct RustParser {
    root: PathBuf,
    cx: Context,
    known: HashMap<String, usize>,
    /// Failed tests waiting for their captured output.
    pending: Vec<(String, TestResult)>,
    /// The failure whose output is being read.
    reading: Option<(String, String)>,
    /// `running N tests` and the second `failures:` list end the outputs.
    in_failures: bool,
    known_items: Vec<TestItem>,
}

impl RustParser {
    pub fn new(root: &Path, known: &[TestItem]) -> Self {
        RustParser {
            root: root.to_path_buf(),
            cx: Context::new(root, known),
            known: known
                .iter()
                .enumerate()
                .map(|(k, i)| (i.id.clone(), k))
                .collect(),
            pending: Vec::new(),
            reading: None,
            in_failures: false,
            known_items: known.to_vec(),
        }
    }

    fn id_of(&self, name: &str) -> String {
        format!("{}/{}/{name}", self.cx.pkg, self.cx.target)
    }

    fn finished(&self, name: &str, r: TestResult) -> TestEvent {
        let id = self.id_of(name);
        if self.known.contains_key(&id) {
            TestEvent::Finished(id, r)
        } else {
            let mut item = listed_item(
                &self.root,
                self.cx.pkg_dir.as_deref(),
                &self.cx.pkg,
                &self.cx.target,
                name,
                false,
            );
            if let Some(s) = self.known_items.iter().find(|s| s.id == item.id) {
                item = s.clone();
            }
            TestEvent::Discovered(item, r)
        }
    }

    /// Ends the captured output being read: its failure is complete.
    fn close_reading(&mut self) -> Vec<TestEvent> {
        let Some((name, text)) = self.reading.take() else {
            return Vec::new();
        };
        let Some(k) = self.pending.iter().position(|(p, _)| *p == name) else {
            return Vec::new();
        };
        let (_, mut r) = self.pending.remove(k);
        let text = text.trim_matches('\n').to_string();
        r.message = libtest::panic_message(&text);
        if let Some((file, line, _)) = text.lines().find_map(libtest::panic_location) {
            let rel = file.replace('\\', "/");
            let path = [
                super::absolute(&self.root, &rel),
                self.cx
                    .pkg_dir
                    .as_deref()
                    .map(|d| d.join(&rel))
                    .unwrap_or_default(),
            ]
            .into_iter()
            .find(|p| p.is_file())
            .unwrap_or_else(|| super::absolute(&self.root, &rel));
            r.location = Some((path, line.saturating_sub(1)));
        }
        r.output = text;
        vec![self.finished(&name, r)]
    }

    fn flush(&mut self) -> Vec<TestEvent> {
        let mut ev = self.close_reading();
        for (name, r) in std::mem::take(&mut self.pending) {
            ev.push(self.finished(&name, r));
        }
        ev
    }
}

impl TestOutputParser for RustParser {
    fn line(&mut self, line: &str) -> Vec<TestEvent> {
        let l = libtest::classify(line);
        match l {
            Line::Running { .. } | Line::DocTests(_) => {
                let ev = self.flush();
                self.cx.line(&self.root, &l);
                self.in_failures = false;
                ev
            }
            Line::Result { name, status } if self.reading.is_none() => {
                if status == TestStatus::Failed {
                    // Its captured output comes in the failures section.
                    self.pending.push((
                        name.to_string(),
                        TestResult {
                            status,
                            ..Default::default()
                        },
                    ));
                    Vec::new()
                } else {
                    vec![self.finished(
                        name,
                        TestResult {
                            status,
                            ..Default::default()
                        },
                    )]
                }
            }
            Line::OutputHeader(name) => {
                let ev = self.close_reading();
                if self.pending.iter().any(|(p, _)| p == name) {
                    self.reading = Some((name.to_string(), String::new()));
                }
                ev
            }
            Line::Failures => {
                // The first `failures:` opens the outputs, the second lists
                // the names: the outputs are over.
                let ev = self.close_reading();
                self.in_failures = !self.in_failures;
                ev
            }
            Line::Summary(_) => {
                self.in_failures = false;
                self.flush()
            }
            _ => {
                if let Some((_, text)) = &mut self.reading {
                    text.push_str(line.trim_end_matches(['\r', '\n']));
                    text.push('\n');
                }
                Vec::new()
            }
        }
    }

    fn finish(&mut self, _exit: Option<i32>) -> Vec<TestEvent> {
        self.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_selection_is_split() {
        let items: Vec<TestItem> = (0..600)
            .map(|i| TestItem {
                id: format!("p/lib/m::t{i}"),
                groups: vec!["p".into(), "lib".into()],
                label: format!("t{i}"),
                filter: format!("module::submodule::a_rather_long_test_name_{i:030}"),
                target: "lib".into(),
                ..Default::default()
            })
            .collect();
        let cmds = RustTests.run_commands(Path::new("."), Path::new("cargo"), Some(&items));
        assert!(cmds.len() > 1);
        let mut seen = 0;
        for c in &cmds {
            let joined: usize = c.args.iter().map(|a| a.len() + 1).sum();
            assert!(joined < 9000, "{joined}");
            seen += c.args.iter().filter(|a| a.starts_with("module::")).count();
        }
        assert_eq!(seen, 600);
    }

    #[test]
    fn test_functions_are_found_with_their_modules() {
        crate::register();
        let src = "fn main() {}\n\n#[cfg(test)]\nmod tests {\n    use super::*;\n\n    #[test]\n    fn adds() {}\n\n    #[test]\n    #[ignore = \"slow\"]\n    fn slow() {}\n\n    mod deeper {\n        #[tokio::test]\n        async fn spins() {}\n    }\n\n    fn helper() {}\n}\n";
        let found = scan_source(src);
        assert_eq!(found.len(), 3, "{found:?}");
        assert_eq!(
            found[0],
            (vec!["tests".to_string()], "adds".to_string(), 7, 6, false)
        );
        assert_eq!(
            found[1],
            (vec!["tests".to_string()], "slow".to_string(), 11, 9, true)
        );
        assert_eq!(
            found[2],
            (
                vec!["tests".to_string(), "deeper".to_string()],
                "spins".to_string(),
                15,
                14,
                false
            )
        );
    }

    #[test]
    fn files_map_to_targets_and_modules() {
        crate::register();
        let dir = std::env::temp_dir().join(format!("rs_tests_targets_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/lib.rs"), "").unwrap();
        let t = |p: &str| target_and_modules(&dir, &dir.join(p));
        assert_eq!(t("src/lib.rs"), ("lib".to_string(), vec![]));
        assert_eq!(
            t("src/a/mod.rs"),
            ("lib".to_string(), vec!["a".to_string()])
        );
        assert_eq!(
            t("src/a/b.rs"),
            ("lib".to_string(), vec!["a".to_string(), "b".to_string()])
        );
        assert_eq!(t("src/bin/tool.rs"), ("bin:tool".to_string(), vec![]));
        assert_eq!(t("tests/it.rs"), ("test:it".to_string(), vec![]));
        assert_eq!(
            t("tests/it/helpers.rs"),
            ("test:it".to_string(), vec!["helpers".to_string()])
        );
        std::fs::remove_file(dir.join("src/lib.rs")).unwrap();
        assert_eq!(t("src/main.rs"), ("bin".to_string(), vec![]));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
