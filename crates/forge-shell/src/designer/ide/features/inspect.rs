//! Inspections: suppress diagnostics and analyze the whole project.
//!
//! # Suppressing
//!
//! A problem is hidden from the Problems tree (and the status bar counters) when
//!
//! * a line of the file holds the inline marker `forge-ignore` (any comment style): it hides
//!   the problems of that line; `forge-ignore: E0425, clippy::x` hides only those codes;
//!   `forge-ignore-next-line` (with the same optional codes) hides the next line's, or
//! * a rule of the project's ignore list, `<project>/.forge/problems.json`, matches it: a
//!   code everywhere, a code in one file, or one line of one file (with or without a code).
//!
//! The Problems window shows how many problems are suppressed; **Problems: Show Suppressed**
//! toggles a collapsed "Suppressed" node listing them.  The commands (palette only, also in the
//! Problems context menu) act on the selected problem.
//!
//! # Whole-project analysis
//!
//! **Problems: Analyze Whole Project** runs the project language's checker over everything
//! (`cargo check`, `ruff check`, `tsc --noEmit`, `go vet`; or the command of the setting
//! `problems.analyzeCommand`) on a worker thread, as a Background Task that can be canceled
//! (`features/bgtasks.rs`), and merges the result into Problems.  A checker runs project code
//! (build scripts, plug-ins), so Restricted Mode refuses it.

use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::problems::ProblemsFeature;
use super::*;
use crate::designer::workspace;
use ccl::extra::TextPos;

pub const ANALYZE: &str = "Problems.AnalyzeProject";
pub const CANCEL_ANALYSIS: &str = "Problems.CancelAnalysis";
pub const CLEAR_ANALYSIS: &str = "Problems.ClearAnalysis";
pub const IGNORE_CODE: &str = "Problems.IgnoreCode";
pub const IGNORE_IN_FILE: &str = "Problems.IgnoreCodeInFile";
pub const IGNORE_LINE: &str = "Problems.IgnoreLine";
pub const RESTORE: &str = "Problems.RestoreIgnored";
pub const RESTORE_ALL: &str = "Problems.RestoreAllIgnored";
pub const TOGGLE_SUPPRESSED: &str = "Problems.ToggleSuppressed";

const SHOW_SETTING: &str = "problems.showSuppressed";
pub const COMMAND_SETTING: &str = "problems.analyzeCommand";
const MARKER: &str = "forge-ignore";

// ---- pure logic ------------------------------------------------------------------------------

/// One entry of the ignore list.  At least a code or a path is set.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rule {
    pub code: Option<String>,
    /// Relative to the project folder, with `/`.
    pub path: Option<String>,
    /// 1-based.
    pub line: Option<usize>,
}

impl Rule {
    fn valid(&self) -> bool {
        self.code.is_some() || self.path.is_some()
    }

    /// Whether the rule hides a problem of `rel` (its project-relative path) at 1-based `line`
    /// with `code`.
    pub fn matches(&self, rel: &str, line: usize, code: Option<&str>) -> bool {
        if !self.valid() {
            return false;
        }
        if let Some(c) = &self.code
            && !code.is_some_and(|k| k.eq_ignore_ascii_case(c))
        {
            return false;
        }
        if let Some(p) = &self.path
            && !(if cfg!(windows) {
                p.eq_ignore_ascii_case(rel)
            } else {
                p == rel
            })
        {
            return false;
        }
        self.line.is_none_or(|l| l == line)
    }
}

/// The rules of a `problems.json` text (damaged entries are skipped).
pub fn parse_rules(text: &str) -> Vec<Rule> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let Some(list) = v.get("ignore").and_then(|l| l.as_array()) else {
        return Vec::new();
    };
    let s = |e: &serde_json::Value, k: &str| {
        e.get(k)
            .and_then(|x| x.as_str())
            .filter(|x| !x.is_empty())
            .map(str::to_string)
    };
    list.iter()
        .map(|e| Rule {
            code: s(e, "code"),
            path: s(e, "path"),
            line: e
                .get("line")
                .and_then(|x| x.as_u64())
                .map(|n| n as usize)
                .filter(|n| *n > 0),
        })
        .filter(Rule::valid)
        .collect()
}

/// The `problems.json` text of `rules`.
pub fn rules_json(rules: &[Rule]) -> String {
    let list: Vec<serde_json::Value> = rules
        .iter()
        .map(|r| {
            let mut o = serde_json::Map::new();
            if let Some(c) = &r.code {
                o.insert("code".into(), c.clone().into());
            }
            if let Some(p) = &r.path {
                o.insert("path".into(), p.clone().into());
            }
            if let Some(l) = r.line {
                o.insert("line".into(), l.into());
            }
            serde_json::Value::Object(o)
        })
        .collect();
    let mut text =
        serde_json::to_string_pretty(&serde_json::json!({ "version": 1, "ignore": list }))
            .unwrap_or_default();
    text.push('\n');
    text
}

/// An inline `forge-ignore` marker of one line of source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inline {
    /// `forge-ignore-next-line`: it covers the next line, not its own.
    pub next_line: bool,
    /// The codes it names; none: every problem.
    pub codes: Vec<String>,
}

/// The marker in `line`, if it has one.
pub fn inline_marker(line: &str) -> Option<Inline> {
    let at = line.find(MARKER)?;
    let mut rest = &line[at + MARKER.len()..];
    let next_line = rest.starts_with("-next-line");
    if next_line {
        rest = &rest["-next-line".len()..];
    }
    // A longer word (`forge-ignored`) is not the marker.
    if rest
        .chars()
        .next()
        .is_some_and(|c| c.is_alphanumeric() || c == '-' || c == '_')
    {
        return None;
    }
    let codes = match rest.trim_start().strip_prefix(':') {
        Some(list) => list
            .trim_end()
            .trim_end_matches("*/")
            .trim_end_matches("-->")
            .split([',', ' ', '\t'])
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .map(str::to_string)
            .collect(),
        None => Vec::new(),
    };
    Some(Inline { next_line, codes })
}

/// Whether a marker in `lines` hides a problem at 0-based `line` with `code`.
pub fn inline_suppressed(lines: &[&str], line: usize, code: Option<&str>) -> bool {
    let covers = |m: &Inline| {
        m.codes.is_empty()
            || code.is_some_and(|c| m.codes.iter().any(|k| k.eq_ignore_ascii_case(c)))
    };
    let own = lines
        .get(line)
        .and_then(|l| inline_marker(l))
        .is_some_and(|m| !m.next_line && covers(&m));
    let above = line > 0
        && lines
            .get(line - 1)
            .and_then(|l| inline_marker(l))
            .is_some_and(|m| m.next_line && covers(&m));
    own || above
}

/// Which checker a project gets: the program, its arguments and how its output reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checker {
    pub name: &'static str,
    pub program: String,
    pub args: Vec<String>,
    pub format: Format,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    CargoJson,
    RuffJson,
    /// `path:line:col: level: text`, `path(line,col): error TSnnnn: text`, `path:line:col: text`.
    Lines,
}

/// The checker for the project at `root`; `custom` is the setting's command line.
pub fn pick_checker(root: &Path, custom: Option<&str>, cargo: &Path) -> Option<Checker> {
    if let Some(c) = custom.map(str::trim).filter(|c| !c.is_empty()) {
        let mut parts = c.split_whitespace().map(str::to_string);
        let program = parts.next()?;
        return Some(Checker {
            name: "custom checker",
            program,
            args: parts.collect(),
            format: Format::Lines,
        });
    }
    let has = |f: &str| root.join(f).is_file();
    let strs = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    if has("Cargo.toml") {
        Some(Checker {
            name: "cargo check",
            program: cargo.to_string_lossy().into_owned(),
            args: strs(&[
                "check",
                "--workspace",
                "--all-targets",
                "--message-format=json",
                "--color=never",
            ]),
            format: Format::CargoJson,
        })
    } else if has("tsconfig.json") {
        let local = root
            .join("node_modules")
            .join(".bin")
            .join(if cfg!(windows) { "tsc.cmd" } else { "tsc" });
        Some(Checker {
            name: "tsc",
            program: if local.is_file() {
                local.to_string_lossy().into_owned()
            } else {
                "tsc".into()
            },
            args: strs(&["--noEmit", "--pretty", "false"]),
            format: Format::Lines,
        })
    } else if has("go.mod") {
        Some(Checker {
            name: "go vet",
            program: "go".into(),
            args: strs(&["vet", "./..."]),
            format: Format::Lines,
        })
    } else if has("pyproject.toml")
        || has("ruff.toml")
        || has("setup.py")
        || has("requirements.txt")
    {
        Some(Checker {
            name: "ruff",
            program: "ruff".into(),
            args: strs(&["check", "--output-format=json", "--no-cache", "."]),
            format: Format::RuffJson,
        })
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn problem(
    root: &Path,
    file: &str,
    line: usize,
    col: usize,
    rank: u8,
    message: String,
    code: Option<String>,
    source: &str,
) -> lsp::Problem {
    let p = Path::new(file);
    lsp::Problem {
        path: if p.is_absolute() {
            p.to_path_buf()
        } else {
            root.join(p)
        },
        pos: TextPos::new(line.saturating_sub(1), col.saturating_sub(1)),
        rank,
        message,
        code,
        source: source.to_string(),
        lsp: None,
        detail: None,
    }
}

/// A cargo JSON message as the editor shows it: the primary span, and the other spans with a label
/// (the borrow's other use) as related places.
fn cargo_detail(
    root: &Path,
    m: &serde_json::Value,
    spans: &[serde_json::Value],
    primary: &serde_json::Value,
) -> ccl::extra::EditorDiagnostic {
    use ccl::extra::{DiagnosticSeverity, EditorDiagnostic, RelatedInfo, TextRange};
    let n = |s: &serde_json::Value, k: &str| {
        s.get(k)
            .and_then(|x| x.as_u64())
            .unwrap_or(1)
            .saturating_sub(1) as usize
    };
    let range = |s: &serde_json::Value| {
        let start = TextPos::new(n(s, "line_start"), n(s, "column_start"));
        let end = TextPos::new(n(s, "line_end"), n(s, "column_end"));
        TextRange::new(start, end.max(start))
    };
    let file = |s: &serde_json::Value| {
        let p = Path::new(
            s.get("file_name")
                .and_then(|f| f.as_str())
                .unwrap_or_default(),
        );
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            root.join(p)
        }
    };
    let own = file(primary);
    let text = |k: &str| m.get(k).and_then(|t| t.as_str()).map(str::to_string);
    EditorDiagnostic {
        range: range(primary),
        severity: match m.get("level").and_then(|x| x.as_str()) {
            Some("warning") => DiagnosticSeverity::Warning,
            Some("note") | Some("help") => DiagnosticSeverity::Info,
            _ => DiagnosticSeverity::Error,
        },
        message: text("message").unwrap_or_default(),
        source: Some("rustc".into()),
        code: m
            .get("code")
            .and_then(|c| c.get("code"))
            .and_then(|c| c.as_str())
            .map(str::to_string),
        related: spans
            .iter()
            .filter(|s| s.get("is_primary").and_then(|b| b.as_bool()) != Some(true))
            .filter_map(|s| {
                let label = s.get("label").and_then(|l| l.as_str())?;
                let f = file(s);
                Some(RelatedInfo {
                    file: (!workspace::same_path(&f, &own)).then_some(f),
                    range: range(s),
                    message: label.to_string(),
                })
            })
            .collect(),
    }
}

/// The problems in a checker's output lines.
pub fn parse_output(
    format: Format,
    root: &Path,
    source: &str,
    lines: &[String],
) -> Vec<lsp::Problem> {
    let mut out = Vec::new();
    match format {
        Format::CargoJson => {
            for l in lines.iter().filter(|l| l.starts_with('{')) {
                let Ok(v) = serde_json::from_str::<serde_json::Value>(l) else {
                    continue;
                };
                if v.get("reason").and_then(|r| r.as_str()) != Some("compiler-message") {
                    continue;
                }
                let Some(m) = v.get("message") else { continue };
                let rank = match m.get("level").and_then(|x| x.as_str()) {
                    Some("error") | Some("error: internal compiler error") => 0,
                    Some("warning") => 1,
                    Some("note") | Some("help") => 2,
                    _ => continue,
                };
                let Some(spans) = m.get("spans").and_then(|s| s.as_array()) else {
                    continue;
                };
                let Some(span) = spans
                    .iter()
                    .find(|s| s.get("is_primary").and_then(|b| b.as_bool()) == Some(true))
                    .or_else(|| spans.first())
                else {
                    continue;
                };
                let text = m
                    .get("message")
                    .and_then(|t| t.as_str())
                    .unwrap_or_default();
                let n = |k: &str| span.get(k).and_then(|x| x.as_u64()).unwrap_or(1) as usize;
                let detail = cargo_detail(root, m, spans, span);
                let mut p = problem(
                    root,
                    span.get("file_name")
                        .and_then(|f| f.as_str())
                        .unwrap_or_default(),
                    n("line_start"),
                    n("column_start"),
                    rank,
                    text.to_string(),
                    m.get("code")
                        .and_then(|c| c.get("code"))
                        .and_then(|c| c.as_str())
                        .map(str::to_string),
                    source,
                );
                p.detail = Some(detail);
                out.push(p);
            }
        }
        Format::RuffJson => {
            let text = lines.join("\n");
            if let Ok(serde_json::Value::Array(list)) = serde_json::from_str(&text) {
                for d in list {
                    let loc = |k: &str| {
                        d.get("location")
                            .and_then(|l| l.get(k))
                            .and_then(|x| x.as_u64())
                            .unwrap_or(1) as usize
                    };
                    out.push(problem(
                        root,
                        d.get("filename")
                            .and_then(|f| f.as_str())
                            .unwrap_or_default(),
                        loc("row"),
                        loc("column"),
                        1,
                        d.get("message")
                            .and_then(|m| m.as_str())
                            .unwrap_or_default()
                            .to_string(),
                        d.get("code").and_then(|c| c.as_str()).map(str::to_string),
                        source,
                    ));
                }
            }
        }
        Format::Lines => {
            for l in lines {
                if let Some(m) = crate::lang::diagnostics::parse_build_line(root, l)
                    && let Some(file) = &m.file
                {
                    let rank = match m.level.as_str() {
                        "error" => 0,
                        "warning" => 1,
                        "note" | "help" | "hint" => 2,
                        _ => continue,
                    };
                    // `TS2322: Type ...`: the code leads the text.
                    let (code, text) = match m.text.split_once(": ") {
                        Some((c, t))
                            if c.len() > 2
                                && c.chars().all(|ch| ch.is_ascii_alphanumeric())
                                && c.chars().any(|ch| ch.is_ascii_digit())
                                && c.chars().next().is_some_and(|ch| ch.is_ascii_uppercase()) =>
                        {
                            (Some(c.to_string()), t.to_string())
                        }
                        _ => (None, m.text.clone()),
                    };
                    out.push(problem(
                        root,
                        &file.to_string_lossy(),
                        m.line,
                        m.column,
                        rank,
                        text,
                        code,
                        source,
                    ));
                    continue;
                }
                // `go vet`: `path:line:col: text`.
                let mut it = l.splitn(4, ':');
                if let (Some(f), Some(ln), Some(c), Some(t)) =
                    (it.next(), it.next(), it.next(), it.next())
                    && let (Ok(ln), Ok(c)) = (ln.trim().parse::<usize>(), c.trim().parse::<usize>())
                    && !f.trim().is_empty()
                {
                    out.push(problem(
                        root,
                        f.trim(),
                        ln,
                        c,
                        1,
                        t.trim().to_string(),
                        None,
                        source,
                    ));
                }
            }
        }
    }
    out
}

// ---- the feature -------------------------------------------------------------------------------

#[derive(Default)]
struct Shared {
    done: AtomicBool,
    cancel: AtomicBool,
    lines: Mutex<Vec<String>>,
    /// The checker could not run: why.
    error: Mutex<Option<String>>,
}

struct Run {
    shared: Arc<Shared>,
    guard: bgtasks::TaskGuard,
    checker: Checker,
    root: PathBuf,
}

#[derive(Default)]
pub struct InspectFeature {
    root: Option<PathBuf>,
    rules: Vec<Rule>,
    /// Bumped by every change of the rules, the toggle or the analysis (Problems rebuilds).
    revision: u64,
    analysis: Vec<lsp::Problem>,
    /// Whether the last analysis finished (tests and the status line).
    pub analyzed: bool,
    run: Option<Run>,
}

fn worker(shared: Arc<Shared>, c: Checker, root: PathBuf) {
    let mut cmd = Command::new(&c.program);
    cmd.args(&c.args)
        .current_dir(&root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // XCUT-09: no console window on Windows; a group of its own so Cancel ends cargo's children too.
    crate::workflow::hide_console(&mut cmd);
    crate::workflow::process_tree::prepare(&mut cmd);
    let spawned = cmd.spawn();
    let mut child = match spawned {
        Ok(c) => c,
        Err(e) => {
            let why = if e.kind() == std::io::ErrorKind::NotFound {
                format!("{} is not installed (or not on the PATH).", c.program)
            } else {
                format!("{} could not start: {e}", c.program)
            };
            *shared.error.lock().unwrap_or_else(|e| e.into_inner()) = Some(why);
            shared.done.store(true, Ordering::SeqCst);
            return;
        }
    };
    let tree = crate::workflow::process_tree::ProcessTree::attach(&child);
    let (tx, rx) = mpsc::channel::<String>();
    if let Some(o) = child.stdout.take() {
        let tx = tx.clone();
        std::thread::spawn(move || {
            for l in crate::workflow::lossy_lines(o) {
                if tx.send(l).is_err() {
                    break;
                }
            }
        });
    }
    if let Some(e) = child.stderr.take() {
        let tx = tx.clone();
        std::thread::spawn(move || {
            for l in crate::workflow::lossy_lines(e) {
                if tx.send(l).is_err() {
                    break;
                }
            }
        });
    }
    drop(tx);
    loop {
        if shared.cancel.load(Ordering::SeqCst) {
            if tree.is_tree() {
                tree.kill();
            } else {
                let _ = child.kill();
            }
            break;
        }
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(l) => shared
                .lines
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(l),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    let _ = child.wait();
    shared.done.store(true, Ordering::SeqCst);
}

impl IdeFeature for InspectFeature {
    fn id(&self) -> &'static str {
        "inspect"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(ANALYZE, "Problems: Analyze Whole Project"),
            CommandSpec::new(CANCEL_ANALYSIS, "Problems: Cancel Project Analysis"),
            CommandSpec::new(CLEAR_ANALYSIS, "Problems: Clear Project Analysis Results"),
            CommandSpec::new(IGNORE_CODE, "Problems: Ignore All of This Code"),
            CommandSpec::new(IGNORE_IN_FILE, "Problems: Ignore This Code in This File"),
            CommandSpec::new(IGNORE_LINE, "Problems: Ignore This Line"),
            CommandSpec::new(RESTORE, "Problems: Restore Selected Suppressed Problem"),
            CommandSpec::new(RESTORE_ALL, "Problems: Clear the Ignore List"),
            CommandSpec::new(TOGGLE_SUPPRESSED, "Problems: Show Suppressed Problems"),
        ]
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        self.sync_root(ide);
        match cmd {
            ANALYZE => self.analyze(ide, app),
            CANCEL_ANALYSIS => match self.run.as_ref().map(|r| r.guard.id()) {
                Some(id) => {
                    bgtasks::cancel(id);
                    self.poll(ide, app);
                }
                None => ide.set_status(app, "No project analysis is running."),
            },
            CLEAR_ANALYSIS => {
                self.analysis.clear();
                self.analyzed = false;
                self.revision += 1;
                self.publish_findings(ide, app);
                ide.set_status(app, "Project analysis results cleared.");
            }
            RESTORE_ALL => {
                let n = self.rules.len();
                self.rules.clear();
                self.save(ide, app);
                ide.set_status(app, format!("Ignore list cleared ({n} entries)."));
            }
            TOGGLE_SUPPRESSED => {
                let on = !Self::showing(ide);
                ide.set_feature_setting(app, SHOW_SETTING, if on { "true" } else { "" });
                self.revision += 1;
                ide.set_status(
                    app,
                    if on {
                        "Suppressed problems are listed under Suppressed."
                    } else {
                        "Suppressed problems are hidden."
                    },
                );
            }
            IGNORE_CODE | IGNORE_IN_FILE | IGNORE_LINE | RESTORE => {
                let p = ide
                    .feature::<ProblemsFeature>()
                    .and_then(|f| f.selected(app));
                match p {
                    Some(p) => match cmd {
                        IGNORE_CODE => self.ignore(ide, app, &p, Scope::Code),
                        IGNORE_IN_FILE => self.ignore(ide, app, &p, Scope::CodeInFile),
                        IGNORE_LINE => self.ignore(ide, app, &p, Scope::Line),
                        _ => self.restore(ide, app, &p),
                    },
                    None => ide.set_status(app, "Select a problem first."),
                }
            }
            _ => {}
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::ProjectOpened(_)
            | IdeEvent::ActiveRootChanged(_)
            | IdeEvent::ProjectClosed(_) => self.sync_root(ide),
            // The findings describe the text as it was analyzed.
            IdeEvent::FileEdited(path) => ide.drop_checker_findings(app, path),
            _ => {}
        }
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        self.sync_root(ide);
        self.poll(ide, app);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Code,
    CodeInFile,
    Line,
}

impl InspectFeature {
    fn showing(ide: &Ide) -> bool {
        ide.feature_setting(SHOW_SETTING) == Some("true")
    }

    fn file(root: &Path) -> PathBuf {
        root.join(".forge").join("problems.json")
    }

    /// Loads the ignore list when the project changed; forgets the analysis of the old one.
    fn sync_root(&mut self, ide: &Ide) {
        if self.root == ide.project_root {
            return;
        }
        self.root = ide.project_root.clone();
        self.analysis.clear();
        self.analyzed = false;
        self.rules = self
            .root
            .as_deref()
            .and_then(|r| std::fs::read_to_string(Self::file(r)).ok())
            .map(|t| parse_rules(&t))
            .unwrap_or_default();
        self.revision += 1;
    }

    fn save(&mut self, ide: &mut Ide, app: &mut App) {
        self.revision += 1;
        let Some(root) = self.root.clone() else {
            return;
        };
        let file = Self::file(&root);
        let result = if self.rules.is_empty() {
            match std::fs::remove_file(&file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        } else {
            std::fs::create_dir_all(root.join(".forge"))
                .and_then(|_| ccl::fsutil::write_atomic(&file, rules_json(&self.rules)))
        };
        if let Err(e) = result {
            ide.set_status(app, format!("Could not save {}: {e}", file.display()));
        }
    }

    fn rel(&self, p: &Path) -> String {
        match &self.root {
            Some(r) => workspace::relative(r, p).replace('\\', "/"),
            None => p.display().to_string().replace('\\', "/"),
        }
    }

    fn rule_hides(&self, p: &lsp::Problem) -> bool {
        let rel = self.rel(&p.path);
        self.rules
            .iter()
            .any(|r| r.matches(&rel, p.pos.line + 1, p.code.as_deref()))
    }

    fn ignore(&mut self, ide: &mut Ide, app: &mut App, p: &lsp::Problem, scope: Scope) {
        let rule = match scope {
            Scope::Code | Scope::CodeInFile => {
                let Some(code) = p.code.clone() else {
                    ide.set_status(app, "This problem has no code; use Ignore This Line.");
                    return;
                };
                Rule {
                    code: Some(code),
                    path: (scope == Scope::CodeInFile).then(|| self.rel(&p.path)),
                    line: None,
                }
            }
            Scope::Line => Rule {
                code: p.code.clone(),
                path: Some(self.rel(&p.path)),
                line: Some(p.pos.line + 1),
            },
        };
        if self.root.is_none() {
            ide.set_status(app, "Open a project first: the ignore list belongs to it.");
            return;
        }
        if !self.rules.contains(&rule) {
            self.rules.push(rule);
        }
        self.save(ide, app);
        ide.set_status(
            app,
            "Ignored; Problems: Show Suppressed lists what is hidden.",
        );
    }

    fn restore(&mut self, ide: &mut Ide, app: &mut App, p: &lsp::Problem) {
        let rel = self.rel(&p.path);
        let before = self.rules.len();
        self.rules
            .retain(|r| !r.matches(&rel, p.pos.line + 1, p.code.as_deref()));
        if self.rules.len() == before {
            ide.set_status(
                app,
                format!("Not on the ignore list: remove its {MARKER} comment instead."),
            );
            return;
        }
        self.save(ide, app);
        ide.set_status(app, "Restored.");
    }

    fn analyze(&mut self, ide: &mut Ide, app: &mut App) {
        if self.run.is_some() {
            ide.set_status(app, "A project analysis is already running.");
            return;
        }
        if !ide.require_workspace_trust(app, "Analyzing the project") {
            return;
        }
        let Some(root) = ide.project_root.clone() else {
            ide.set_status(app, "Open a project first.");
            return;
        };
        let custom = ide.feature_setting(COMMAND_SETTING).map(str::to_string);
        let cargo = crate::designer::toolchain::cargo_command();
        let Some(checker) = pick_checker(&root, custom.as_deref(), &cargo) else {
            ide.set_status(
                app,
                "No checker is known for this project (set problems.analyzeCommand).",
            );
            return;
        };
        let shared = Arc::new(Shared::default());
        let flag = shared.clone();
        let guard = bgtasks::register(&format!("Analyze project ({})", checker.name), move || {
            flag.cancel.store(true, Ordering::SeqCst)
        });
        let (s, c, r) = (shared.clone(), checker.clone(), root.clone());
        std::thread::spawn(move || worker(s, c, r));
        ide.set_status(app, format!("Analyzing with {}...", checker.name));
        self.run = Some(Run {
            shared,
            guard,
            checker,
            root,
        });
    }

    /// Takes the finished analysis in.
    fn poll(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(run) = &self.run else { return };
        if !run.shared.done.load(Ordering::SeqCst) {
            return;
        }
        let Some(run) = self.run.take() else { return };
        let canceled = run.shared.cancel.load(Ordering::SeqCst);
        drop(run.guard);
        if canceled {
            ide.set_status(app, "Project analysis canceled.");
            return;
        }
        if let Some(why) = run
            .shared
            .error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            ide.set_status(app, why);
            return;
        }
        if self.root.as_deref() != Some(run.root.as_path()) {
            return; // another project opened meanwhile
        }
        let lines =
            std::mem::take(&mut *run.shared.lines.lock().unwrap_or_else(|e| e.into_inner()));
        self.analysis = parse_output(run.checker.format, &run.root, run.checker.name, &lines);
        self.analyzed = true;
        self.revision += 1;
        self.publish_findings(ide, app);
        ide.set_status(
            app,
            format!(
                "Project analysis ({}) found {} problem(s).",
                run.checker.name,
                self.analysis.len()
            ),
        );
    }

    /// Hands the analysis' findings to the editors (squiggles, the borrow explainer).
    fn publish_findings(&self, ide: &mut Ide, app: &mut App) {
        let findings = self
            .analysis
            .iter()
            .filter_map(|p| Some((p.path.clone(), p.detail.clone()?)))
            .collect();
        ide.set_checker_findings(app, findings);
    }

    /// The problems the analysis found.
    pub fn analysis(&self) -> &[lsp::Problem] {
        &self.analysis
    }

    /// Whether an analysis runs.
    pub fn running(&self) -> bool {
        self.run.is_some()
    }

    /// The ignore list.
    pub fn rules(&self) -> &[Rule] {
        &self.rules
    }
}

// ---- what Problems uses ------------------------------------------------------------------------

/// Counts every change that Problems must redraw for.
pub fn revision(ide: &Ide) -> u64 {
    ide.feature::<InspectFeature>().map_or(0, |f| f.revision)
}

/// Whether the suppressed problems are listed.
pub fn show_suppressed(ide: &Ide) -> bool {
    ide.feature_setting(SHOW_SETTING) == Some("true")
}

/// The analysis' problems.
pub fn analysis_problems(ide: &Ide) -> Vec<lsp::Problem> {
    ide.feature::<InspectFeature>()
        .map(|f| f.analysis.clone())
        .unwrap_or_default()
}

/// Splits `all` into the problems that stay and those suppressed by the ignore list or an
/// inline marker.
pub fn partition(ide: &Ide, all: Vec<lsp::Problem>) -> (Vec<lsp::Problem>, Vec<lsp::Problem>) {
    let Some(f) = ide.feature::<InspectFeature>() else {
        return (all, Vec::new());
    };
    let mut files: std::collections::HashMap<PathBuf, Option<String>> = Default::default();
    let (mut kept, mut hidden) = (Vec::new(), Vec::new());
    for p in all {
        if f.rule_hides(&p) {
            hidden.push(p);
            continue;
        }
        let text = files
            .entry(p.path.clone())
            .or_insert_with(|| std::fs::read_to_string(&p.path).ok());
        let marked = text.as_deref().is_some_and(|t| {
            t.contains(MARKER) && {
                let lines: Vec<&str> = t.lines().collect();
                inline_suppressed(&lines, p.pos.line, p.code.as_deref())
            }
        });
        if marked {
            hidden.push(p);
        } else {
            kept.push(p);
        }
    }
    (kept, hidden)
}

/// Whether `p` is suppressed (by the ignore list or an inline marker): only then is there
/// something to restore.
pub fn is_suppressed(ide: &Ide, p: &lsp::Problem) -> bool {
    !partition(ide, vec![p.clone()]).1.is_empty()
}

/// The Problems context menu's entries.
pub fn ignore_problem(ide: &mut Ide, app: &mut App, p: &lsp::Problem, scope: Scope) {
    ide.with_feature::<InspectFeature, _>(app, |f, ide, app| f.ignore(ide, app, p, scope));
}

/// Takes a problem off the ignore list.
pub fn restore_problem(ide: &mut Ide, app: &mut App, p: &lsp::Problem) {
    ide.with_feature::<InspectFeature, _>(app, |f, ide, app| f.restore(ide, app, p));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forge_ignore_markers_suppress_inline_and_next_line_findings() {
        assert_eq!(
            inline_marker("let a = 1; // forge-ignore"),
            Some(Inline {
                next_line: false,
                codes: vec![]
            })
        );
        assert_eq!(
            inline_marker("x = 1  # forge-ignore: E501, W291"),
            Some(Inline {
                next_line: false,
                codes: vec!["E501".into(), "W291".into()]
            })
        );
        assert_eq!(
            inline_marker("/* forge-ignore-next-line: a */"),
            Some(Inline {
                next_line: true,
                codes: vec!["a".into()]
            })
        );
        assert_eq!(inline_marker("forge-ignored"), None);
        assert_eq!(inline_marker("nothing"), None);
        let lines = [
            "// forge-ignore-next-line: E1",
            "bad()",
            "bad() // forge-ignore",
        ];
        assert!(inline_suppressed(&lines, 1, Some("e1")));
        assert!(!inline_suppressed(&lines, 1, Some("E2")));
        assert!(inline_suppressed(&lines, 2, None));
        assert!(!inline_suppressed(&lines, 0, Some("E1")));
    }

    #[test]
    fn ignore_rules_round_trip_through_json_and_match_by_code_path_and_line() {
        let rules = vec![
            Rule {
                code: Some("E1".into()),
                ..Default::default()
            },
            Rule {
                code: None,
                path: Some("src/a.rs".into()),
                line: Some(3),
            },
        ];
        assert_eq!(parse_rules(&rules_json(&rules)), rules);
        assert!(parse_rules("{broken").is_empty());
        assert!(rules[0].matches("x.rs", 1, Some("e1")));
        assert!(!rules[0].matches("x.rs", 1, None));
        assert!(rules[1].matches("src/a.rs", 3, None));
        assert!(!rules[1].matches("src/a.rs", 4, None));
    }

    #[test]
    fn tool_output_parses_cargo_json_ruff_json_and_plain_lines() {
        let root = Path::new("/p");
        let json = r#"{"reason":"compiler-message","message":{"level":"warning","message":"unused variable: `a`","code":{"code":"unused_variables"},"spans":[{"file_name":"src/main.rs","line_start":2,"column_start":9,"is_primary":true}]}}"#;
        let v = parse_output(
            Format::CargoJson,
            root,
            "cargo check",
            &[json.into(), "noise".into()],
        );
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].code.as_deref(), Some("unused_variables"));
        assert_eq!(v[0].pos, TextPos::new(1, 8));
        let e0502 = r#"{"reason":"compiler-message","message":{"level":"error","message":"cannot borrow `v` as mutable","code":{"code":"E0502"},"spans":[{"file_name":"src/b.rs","line_start":4,"column_start":5,"line_end":4,"column_end":14,"is_primary":true,"label":"mutable borrow occurs here"},{"file_name":"src/b.rs","line_start":3,"column_start":17,"line_end":3,"column_end":19,"is_primary":false,"label":"immutable borrow occurs here"}]}}"#;
        let v = parse_output(Format::CargoJson, root, "cargo check", &[e0502.into()]);
        let d = v[0]
            .detail
            .as_ref()
            .expect("the editor's view of the finding");
        assert_eq!(
            (d.code.as_deref(), d.range.start, d.range.end),
            (Some("E0502"), TextPos::new(3, 4), TextPos::new(3, 13))
        );
        assert_eq!(d.related.len(), 1);
        assert_eq!(
            (d.related[0].file.clone(), d.related[0].range.start),
            (None, TextPos::new(2, 16))
        );
        let ruff = r#"[{"code":"F401","message":"unused import","filename":"/p/a.py","location":{"row":1,"column":8}}]"#;
        let v = parse_output(Format::RuffJson, root, "ruff", &[ruff.into()]);
        assert_eq!(v[0].code.as_deref(), Some("F401"));
        let v = parse_output(
            Format::Lines,
            root,
            "tsc",
            &["src/a.ts(3,5): error TS2322: Type 'x' is not assignable.".into()],
        );
        assert_eq!(v[0].code.as_deref(), Some("TS2322"));
        assert_eq!(v[0].pos, TextPos::new(2, 4));
        let v = parse_output(
            Format::Lines,
            root,
            "go vet",
            &["./m.go:7:2: unreachable code".into()],
        );
        assert_eq!(v[0].pos, TextPos::new(6, 1));
        assert_eq!(v[0].message, "unreachable code");
    }
}
