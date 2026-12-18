//! The tools of the IDE's features, for the assistant and MCP agents:
//! tests (`run_tests`, `test_results`), the debugger (`debug_*`), git
//! (`git_*`), the language server (`lsp_*`), the terminal
//! (`terminal_run`), the linter (`run_clippy`) and the dependencies
//! (`deps_list`).  Tools that wait (tests, the language server, the
//! debugger, a command) answer from the assistant feature's idle.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::super::debug::DebugFeature;
use super::super::lint::LintFeature;
use super::super::test_explorer::TestsFeature;
use super::*;
use crate::designer::ide::assistant_ui::{ToolWait, WaitKind, cut};
use crate::designer::ide::tools::{ToolReply, arg_bool, arg_str, arg_usize};
use ccl::extra::TextPos;

impl Ide {
    /// Runs a feature's tool (see the module documentation).
    pub fn call_feature_tool(&mut self, app: &mut App, name: &str, args: &Value, reply: ToolReply) {
        match name {
            "run_tests" => self.tool_run_tests(app, args, reply),
            "lsp_definition" | "lsp_references" | "lsp_hover" | "lsp_rename" => {
                self.tool_lsp(app, name, args, reply)
            }
            "debug_evaluate" => {
                let expr = match arg_str(args, "expression") {
                    Ok(e) => e.to_string(),
                    Err(e) => return reply(app, Err(e)),
                };
                match self
                    .with_feature::<DebugFeature, _>(app, |f, _, _| f.evaluate_for_tool(&expr))
                {
                    Some(Ok(tag)) => self.wait_tool(reply, WaitKind::Debug { tag }, 30),
                    Some(Err(e)) => reply(app, Err(e)),
                    None => reply(app, Err("the debugger is not available".into())),
                }
            }
            "terminal_run" => self.tool_terminal_run(app, args, reply),
            "run_clippy" => {
                if self.building {
                    return reply(app, Err("a build is running already".into()));
                }
                self.with_feature::<LintFeature, _>(app, |f, ide, app| f.run_clippy(ide, app));
                if self.building {
                    self.build_waiters.push(reply);
                } else {
                    let m = self.last_message.clone();
                    reply(app, Err(format!("the linter did not start: {m}")));
                }
            }
            _ => {
                let r = self.feature_tool_now(app, name, args);
                reply(app, r);
            }
        }
    }

    pub fn wait_tool(&mut self, reply: ToolReply, kind: WaitKind, seconds: u64) {
        self.assistant.waits.push(ToolWait {
            deadline: Instant::now() + Duration::from_secs(seconds),
            reply: Some(reply),
            kind,
        });
    }

    pub fn feature_tool_now(
        &mut self,
        app: &mut App,
        name: &str,
        args: &Value,
    ) -> Result<String, String> {
        match name {
            "test_results" => {
                let t = self
                    .feature::<TestsFeature>()
                    .ok_or("the Test Explorer is not available")?;
                if t.tree.items.is_empty() {
                    return Ok("No tests were found yet (run_tests finds and runs them).".into());
                }
                Ok(format!(
                    "{}\n{}",
                    t.tree.counts().text(),
                    self.failed_tests_text()
                ))
            }
            "debug_set_breakpoint" => {
                let path = self.tool_path(arg_str(args, "path")?)?;
                let line = arg_usize(args, "line").ok_or("missing the line")?.max(1) - 1;
                let remove = arg_bool(args, "remove");
                let rel = self.relative_to_project(&path);
                self.with_feature::<DebugFeature, _>(app, |f, ide, app| {
                    let has = f.state.breakpoints.at(&path, line).is_some();
                    if has == remove {
                        f.toggle_breakpoint(ide, app, &path, line);
                    }
                })
                .ok_or("the debugger is not available")?;
                Ok(format!(
                    "{} a breakpoint at {rel}:{}.",
                    if remove { "Cleared" } else { "Set" },
                    line + 1
                ))
            }
            "debug_stack" => {
                let f = self
                    .feature::<DebugFeature>()
                    .ok_or("the debugger is not available")?;
                let mut s = format!(
                    "Debugger: {:?}{}\n",
                    f.phase,
                    if f.stop_reason.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", f.stop_reason)
                    }
                );
                if f.frames.is_empty() {
                    s.push_str("No call stack (the program is not paused).\n");
                }
                for (i, fr) in f.frames.iter().enumerate().take(50) {
                    let at = fr
                        .path
                        .as_ref()
                        .map(|p| format!("  {}:{}", self.relative_to_project(p), fr.line))
                        .unwrap_or_default();
                    s.push_str(&format!(
                        "{}#{i} {}{at}\n",
                        if i == f.frame_index { "> " } else { "  " },
                        fr.name
                    ));
                }
                let bps = f.state.breakpoints.all();
                if !bps.is_empty() {
                    s.push_str("Breakpoints:\n");
                    for b in bps {
                        s.push_str(&format!(
                            "  {}:{}{}\n",
                            self.relative_to_project(&b.path),
                            b.line + 1,
                            if b.enabled { "" } else { " (disabled)" }
                        ));
                    }
                }
                Ok(s)
            }
            "git_status" => {
                let (git, repo) = self.tool_git()?;
                let st = git.status(&repo)?;
                let mut s = format!("Branch: {}\n", st.branch_text());
                for (title, files) in [
                    ("Staged", st.staged()),
                    ("Changed", st.unstaged()),
                    ("Untracked", st.untracked()),
                    ("Conflicts", st.conflicts()),
                ] {
                    if !files.is_empty() {
                        s.push_str(&format!("{title}:\n"));
                        for f in files.iter().take(200) {
                            s.push_str(&format!("  {}{} {}\n", f.index, f.worktree, f.path));
                        }
                    }
                }
                if st.files.is_empty() {
                    s.push_str("Nothing to commit: the working tree is clean.\n");
                }
                Ok(s)
            }
            "git_diff" => {
                let path = args
                    .get("path")
                    .and_then(Value::as_str)
                    .filter(|p| !p.is_empty());
                self.git_diff_text(arg_bool(args, "staged"), path)
            }
            "git_commit" => {
                let message = arg_str(args, "message")?.trim().to_string();
                if message.is_empty() {
                    return Err("the commit message is empty".into());
                }
                let (git, repo) = self.tool_git()?;
                if !self.save_modified_docs(app) {
                    return Err(self.last_message.clone());
                }
                if arg_bool(args, "all") {
                    let o = git.run(&repo, &["add", "-A"]);
                    if !o.ok {
                        return Err(o.text());
                    }
                }
                let r = git.commit(&repo, &message, false);
                if self.feature_ids().contains(&"scm") {
                    self.execute(app, IdeCommand::Ext(ExtCommand("Git.Refresh")));
                }
                r.map(|o| format!("Committed.\n{}", o.trim()))
            }
            "deps_list" => {
                let root = self.project_root.clone().ok_or("no project is open")?;
                let lang =
                    crate::lang::of_project(&root).ok_or("the project's language is unknown")?;
                let manifest = crate::workflow::deps::manifest_of(&root, lang.id())
                    .ok_or("the project has no manifest (Cargo.toml, .nimble, build.zig.zon, pyproject.toml, pixi.toml)")?;
                let deps = crate::workflow::deps::read_manifest(&manifest);
                let mut s = format!(
                    "{} ({} dependencies)\n",
                    self.relative_to_project(&manifest),
                    deps.len()
                );
                for d in &deps {
                    s.push_str(&format!("{}\n", d.row()));
                }
                Ok(s)
            }
            _ => Err(format!("no tool {name}")),
        }
    }

    /// Git and the repository the call acts in.  As in Source Control nothing runs in a folder
    /// that is not trusted: git starts programs a repository's own configuration names.
    pub fn tool_git(&self) -> Result<(crate::vcs::git::Git, PathBuf), String> {
        let root = self.tool_dir().ok_or("no project is open")?;
        if !self.path_trusted(&root) {
            return Err(crate::designer::ide::assistant_ui::RESTRICTED.into());
        }
        let git = crate::vcs::git::Git::find().ok_or("git was not found")?;
        let repo = git
            .repo_root(&root)
            .ok_or("the project is not in a git repository")?;
        Ok((git, repo))
    }

    // ---- tests ----------------------------------------------------------------------------

    pub fn tool_run_tests(&mut self, app: &mut App, args: &Value, reply: ToolReply) {
        let Some(t) = self.feature::<TestsFeature>() else {
            return reply(app, Err("the Test Explorer is not available".into()));
        };
        if t.is_running() {
            return reply(app, Err("tests are running already".into()));
        }
        let before = t.runs_done;
        let filter = args
            .get("filter")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|f| !f.is_empty())
            .map(str::to_string);
        let items = match &filter {
            Some(f) => {
                let found: Vec<usize> = t
                    .tree
                    .items
                    .iter()
                    .enumerate()
                    .filter(|(_, i)| i.full_name().contains(f.as_str()))
                    .map(|(k, _)| k)
                    .collect();
                if found.is_empty() && !t.tree.items.is_empty() {
                    return reply(
                        app,
                        Err(format!(
                            "no test's name contains {f}; test_results lists them"
                        )),
                    );
                }
                (!found.is_empty()).then_some(found)
            }
            None => None,
        };
        self.with_feature::<TestsFeature, _>(app, |f, ide, app| f.run_tests(ide, app, items));
        let started = self
            .feature::<TestsFeature>()
            .is_some_and(|t| t.is_running() || t.runs_done > before);
        if !started {
            let m = self.last_message.clone();
            return reply(app, Err(format!("the tests did not start: {m}")));
        }
        self.wait_tool(reply, WaitKind::Tests { before }, 30 * 60);
    }

    // ---- the language server ----------------------------------------------------------------

    /// The position a tool names: `line` and `column` (1-based), or the
    /// `symbol` on that line.
    pub fn tool_position(&mut self, app: &App, args: &Value) -> Result<(PathBuf, TextPos), String> {
        let path = self.tool_path(arg_str(args, "path")?)?;
        let line = arg_usize(args, "line").ok_or("missing the line")?.max(1) - 1;
        let text = self.tool_text(app, &path)?;
        let l = text.lines().nth(line).ok_or_else(|| {
            format!(
                "{} has no line {}",
                self.relative_to_project(&path),
                line + 1
            )
        })?;
        let col = match (
            arg_usize(args, "column"),
            args.get("symbol")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty()),
        ) {
            (_, Some(sym)) => {
                let name = sym.rsplit([':', '.']).next().unwrap_or(sym);
                let at = find_word(l, name).ok_or_else(|| {
                    format!(
                        "{name} is not on line {} of {}",
                        line + 1,
                        self.relative_to_project(&path)
                    )
                })?;
                l[..at].chars().count()
            }
            (Some(c), None) => c.max(1) - 1,
            (None, None) => l.chars().take_while(|c| c.is_whitespace()).count(),
        };
        Ok((path, TextPos::new(line, col)))
    }

    pub fn tool_lsp(&mut self, app: &mut App, name: &str, args: &Value, reply: ToolReply) {
        let (path, pos) = match self.tool_position(app, args) {
            Ok(p) => p,
            Err(e) => return reply(app, Err(e)),
        };
        // The server knows the file best when it is open.
        if self.doc_index(&path).is_none() {
            let focus = app.focused();
            self.open_file(app, &path, None);
            if let Some(f) = focus {
                app.set_focus(f);
            }
        }
        let Some(position) = self.lsp_position(&path, pos) else {
            return reply(
                app,
                Err(format!(
                    "no language server serves {} (is it installed? Tools > Options > Languages)",
                    self.relative_to_project(&path)
                )),
            );
        };
        let (method, params, what) = match name {
            "lsp_definition" => (
                "textDocument/definition",
                json!({"textDocument": "$doc", "position": position}),
                "definition",
            ),
            "lsp_references" => (
                "textDocument/references",
                json!({"textDocument": "$doc", "position": position, "context": {"includeDeclaration": true}}),
                "references",
            ),
            "lsp_hover" => (
                "textDocument/hover",
                json!({"textDocument": "$doc", "position": position}),
                "hover",
            ),
            _ => {
                let new_name = match arg_str(args, "new_name") {
                    Ok(n) => n.trim().to_string(),
                    Err(e) => return reply(app, Err(e)),
                };
                (
                    "textDocument/rename",
                    json!({"textDocument": "$doc", "position": position, "newName": new_name}),
                    "rename",
                )
            }
        };
        match self.lsp_request(app, &path, method, params) {
            Some(id) => self.wait_tool(reply, WaitKind::Lsp { id, path, what, apply: arg_bool(args, "apply") }, 60),
            None => reply(app, Err("the language server is not ready yet (it may still be indexing): try again in a moment".into())),
        }
    }

    /// An LSP answer as text for the model.
    pub fn lsp_answer_text(
        &mut self,
        app: &mut App,
        path: &Path,
        what: &str,
        apply: bool,
        v: Value,
    ) -> Result<String, String> {
        match what {
            "definition" | "references" => {
                let mut locs: Vec<(PathBuf, lsp_types::Range)> = Vec::new();
                let items: Vec<Value> = match v {
                    Value::Array(a) => a,
                    Value::Null => Vec::new(),
                    o => vec![o],
                };
                for it in items {
                    let uri = it
                        .get("uri")
                        .or_else(|| it.get("targetUri"))
                        .and_then(Value::as_str);
                    let range = it
                        .get("range")
                        .or_else(|| it.get("targetSelectionRange"))
                        .cloned();
                    if let (Some(u), Some(r)) = (uri, range)
                        && let Ok(uri) = u.parse::<lsp_types::Uri>()
                        && let Some(p) = crate::lsp::uri_to_path(&uri)
                        && let Ok(r) = serde_json::from_value::<lsp_types::Range>(r)
                    {
                        locs.push((p, r));
                    }
                }
                if locs.is_empty() {
                    return Ok(format!("No {what} found."));
                }
                let mut out = Vec::new();
                for (p, r) in locs.iter().take(200) {
                    let line = r.start.line as usize;
                    let text = self
                        .tool_text(app, p)
                        .ok()
                        .and_then(|t| t.lines().nth(line).map(|l| l.trim().to_string()))
                        .unwrap_or_default();
                    out.push(format!(
                        "{}:{}:{}: {text}",
                        self.relative_to_project(p).replace('\\', "/"),
                        line + 1,
                        r.start.character + 1
                    ));
                }
                Ok(out.join("\n"))
            }
            "hover" => {
                let c = v.get("contents").cloned().unwrap_or(Value::Null);
                let text = match &c {
                    Value::String(s) => s.clone(),
                    Value::Object(o) => o
                        .get("value")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    Value::Array(a) => a
                        .iter()
                        .map(|x| {
                            x.as_str()
                                .map(str::to_string)
                                .or_else(|| {
                                    x.get("value").and_then(Value::as_str).map(str::to_string)
                                })
                                .unwrap_or_default()
                        })
                        .collect::<Vec<_>>()
                        .join("\n\n"),
                    _ => String::new(),
                };
                Ok(if text.trim().is_empty() {
                    "No hover information here.".into()
                } else {
                    text
                })
            }
            _ => {
                if v.is_null() {
                    return Err("the language server cannot rename this".into());
                }
                let edit: lsp_types::WorkspaceEdit = serde_json::from_value(v)
                    .map_err(|e| format!("an unexpected rename answer: {e}"))?;
                let mut files: Vec<(PathBuf, Vec<lsp_types::TextEdit>)> = Vec::new();
                if let Some(ch) = edit.changes {
                    for (u, e) in ch {
                        if let Some(p) = crate::lsp::uri_to_path(&u) {
                            files.push((p, e));
                        }
                    }
                }
                // Creating, renaming or deleting files is not something this tool does (MCP-22).
                if let Some(lsp_types::DocumentChanges::Operations(_)) = &edit.document_changes {
                    return Err("the server wants to create, rename or delete files: use Refactor > Rename in the IDE".into());
                }
                if let Some(lsp_types::DocumentChanges::Edits(docs)) = edit.document_changes {
                    for d in docs {
                        if let Some(p) = crate::lsp::uri_to_path(&d.text_document.uri) {
                            let e: Vec<lsp_types::TextEdit> = d
                                .edits
                                .into_iter()
                                .map(|e| match e {
                                    lsp_types::OneOf::Left(t) => t,
                                    lsp_types::OneOf::Right(a) => a.text_edit,
                                })
                                .collect();
                            files.push((p, e));
                        }
                    }
                }
                let _ = path;
                // Files outside every workspace root are not the project's: never written.
                let roots: Vec<PathBuf> = self
                    .workspace
                    .roots
                    .iter()
                    .map(|r| r.path.clone())
                    .chain(self.project_root.clone())
                    .collect();
                let (files, outside) = split_rename_files(&roots, files);
                let n: usize = files.iter().map(|(_, e)| e.len()).sum();
                let mut s = format!("{n} edit(s) in {} file(s):\n", files.len());
                if !outside.is_empty() {
                    s.push_str(&format!(
                        "Outside the project (will NOT be changed): {}\n",
                        outside
                            .iter()
                            .map(|(p, _)| p.display().to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
                for (p, es) in &files {
                    for e in es.iter().take(50) {
                        s.push_str(&format!(
                            "  {}:{}:{} -> {}\n",
                            self.relative_to_project(p),
                            e.range.start.line + 1,
                            e.range.start.character + 1,
                            e.new_text
                        ));
                    }
                }
                if !apply {
                    s.push_str("(a preview: call lsp_rename again with apply to make them)");
                    return Ok(s);
                }
                let mut failed = Vec::new();
                for (p, es) in &files {
                    if self.doc_index(p).is_none() {
                        let focus = app.focused();
                        self.open_file(app, p, None);
                        if let Some(f) = focus {
                            app.set_focus(f);
                        }
                    }
                    if !self.apply_lsp_edits(app, p, es) {
                        failed.push(self.relative_to_project(p));
                    } else if let Some(i) = self.doc_index(p) {
                        self.save_doc(app, i);
                    }
                }
                if failed.is_empty() {
                    let skipped = if outside.is_empty() {
                        String::new()
                    } else {
                        format!(
                            "\nSkipped {} file(s) outside the project: {}",
                            outside.len(),
                            outside
                                .iter()
                                .map(|(p, _)| p.display().to_string())
                                .collect::<Vec<_>>()
                                .join(", ")
                        )
                    };
                    Ok(format!("Renamed: {s}{skipped}"))
                } else {
                    Err(format!("the edits did not apply to {}", failed.join(", ")))
                }
            }
        }
    }

    // ---- the terminal ----------------------------------------------------------------------

    pub fn tool_terminal_run(&mut self, app: &mut App, args: &Value, reply: ToolReply) {
        let command = match arg_str(args, "command") {
            Ok(c) => c.to_string(),
            Err(e) => return reply(app, Err(e)),
        };
        let Some(dir) = self.tool_dir() else {
            return reply(app, Err("no project is open".into()));
        };
        let timeout = arg_usize(args, "timeout_seconds")
            .unwrap_or(120)
            .clamp(1, 600) as u64;
        self.add_message(
            app,
            format!("[AI] Running in {}: {command}", dir.display()),
            None,
        );
        let (tx, rx) = std::sync::mpsc::channel();
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = stop.clone();
        std::thread::spawn(move || {
            let _ = tx.send(run_shell_stoppable(
                &command,
                &dir,
                Duration::from_secs(timeout),
                &flag,
            ));
        });
        self.wait_tool(reply, WaitKind::Process(rx, stop), timeout + 10);
    }

    // ---- waiting ----------------------------------------------------------------------------

    /// Answers the tools whose wait is over (the assistant feature's
    /// idle calls this).
    pub fn poll_tool_waits(&mut self, app: &mut App) {
        if self.assistant.waits.is_empty() {
            return;
        }
        let waits = std::mem::take(&mut self.assistant.waits);
        let mut keep = Vec::new();
        for mut w in waits {
            let answer: Option<Result<String, String>> = match &w.kind {
                WaitKind::Tests { before } => {
                    let done = self
                        .feature::<TestsFeature>()
                        .is_some_and(|t| t.runs_done > *before && !t.is_running());
                    done.then(|| {
                        let t = self.feature::<TestsFeature>().expect("checked");
                        let c = t.tree.counts();
                        let text = format!(
                            "{}\n{}",
                            c.text(),
                            if c.failed > 0 {
                                self.failed_tests_text()
                            } else {
                                String::new()
                            }
                        );
                        if c.failed > 0 {
                            Err(cut(&text, 40_000))
                        } else {
                            Ok(text)
                        }
                    })
                }
                WaitKind::Lsp {
                    id,
                    path,
                    what,
                    apply,
                } => {
                    let (id, path, what, apply) = (*id, path.clone(), *what, *apply);
                    match self.take_lsp_answer(&id) {
                        Some(Ok(v)) => Some(self.lsp_answer_text(app, &path, what, apply, v)),
                        Some(Err(e)) => Some(Err(format!("the language server: {e}"))),
                        None if !self.lsp_request_pending(&id) => {
                            Some(Err("the language server stopped".into()))
                        }
                        None => None,
                    }
                }
                WaitKind::Debug { tag } => {
                    let tag = *tag;
                    self.with_feature::<DebugFeature, _>(app, |f, _, _| {
                        f.tool_answers
                            .iter()
                            .position(|(t, _)| *t == tag)
                            .map(|i| f.tool_answers.remove(i).1)
                    })
                    .flatten()
                }
                WaitKind::Process(rx, _) => rx.try_recv().ok(),
            };
            let answer = answer
                .or_else(|| (Instant::now() > w.deadline).then(|| Err("no answer in time".into())));
            match answer {
                Some(a) => {
                    if let Some(r) = w.reply.take() {
                        r(app, a);
                    }
                }
                None => keep.push(w),
            }
        }
        keep.append(&mut self.assistant.waits);
        self.assistant.waits = keep;
    }
}

/// Splits the files of a rename into those inside one of the workspace `roots` (links
/// followed, `tools::confine`) and those outside, which are never written (MCP-22).
/// Files inside the roots and files outside them.
pub type RenameSplit<T> = (Vec<(PathBuf, T)>, Vec<(PathBuf, T)>);

pub fn split_rename_files<T>(roots: &[PathBuf], files: Vec<(PathBuf, T)>) -> RenameSplit<T> {
    files.into_iter().partition(|(p, _)| {
        roots
            .iter()
            .any(|r| crate::designer::ide::tools::confine(r, &p.to_string_lossy()).is_ok())
    })
}

/// Where `word` occurs in `line` as a whole word (a byte index).
pub fn find_word(line: &str, word: &str) -> Option<usize> {
    if word.is_empty() {
        return None;
    }
    let is_id = |c: char| c.is_alphanumeric() || c == '_';
    let mut from = 0;
    while let Some(i) = line[from..].find(word) {
        let at = from + i;
        let before = line[..at].chars().next_back();
        let after = line[at + word.len()..].chars().next();
        if !before.is_some_and(is_id) && !after.is_some_and(is_id) {
            return Some(at);
        }
        from = at + word.len();
    }
    None
}

/// How much of a command's output is kept at the start and at the end (MCP-14).
const KEEP_HEAD: usize = 512 << 10;
const KEEP_TAIL: usize = 512 << 10;

/// Reads `pipe` to its end, keeping the first and the last 512 KiB and a note of what was
/// left out between them.  The pipe is drained whole (a child that cannot write would block).
pub fn read_bounded(mut pipe: impl Read) -> Vec<u8> {
    let mut head: Vec<u8> = Vec::new();
    let mut tail: std::collections::VecDeque<u8> = std::collections::VecDeque::new();
    let mut dropped: u64 = 0;
    let mut buf = vec![0u8; 64 << 10];
    loop {
        let n = match pipe.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        let mut chunk = &buf[..n];
        if head.len() < KEEP_HEAD {
            let take = (KEEP_HEAD - head.len()).min(chunk.len());
            head.extend_from_slice(&chunk[..take]);
            chunk = &chunk[take..];
        }
        if !chunk.is_empty() {
            tail.extend(chunk.iter().copied());
            if tail.len() > KEEP_TAIL {
                let over = tail.len() - KEEP_TAIL;
                tail.drain(..over);
                dropped += over as u64;
            }
        }
    }
    if dropped > 0 {
        head.extend_from_slice(format!("\n[... {dropped} bytes not kept ...]\n").as_bytes());
    }
    head.extend(tail);
    head
}

/// Runs `command` in a shell in `dir`: exit code and output (cut), or an
/// error when it did not end in time.
pub fn run_shell(command: &str, dir: &Path, timeout: Duration) -> Result<String, String> {
    run_shell_stoppable(
        command,
        dir,
        timeout,
        &std::sync::atomic::AtomicBool::new(false),
    )
}

/// [`run_shell`] that also ends the command (and what it started) once
/// `stop` is set (the user pressed Stop, MCP-13).
pub fn run_shell_stoppable(
    command: &str,
    dir: &Path,
    timeout: Duration,
    stop: &std::sync::atomic::AtomicBool,
) -> Result<String, String> {
    let mut cmd = if cfg!(windows) {
        let mut c = std::process::Command::new("powershell");
        c.args(["-NoProfile", "-NonInteractive", "-Command", command]);
        c
    } else {
        let mut c = std::process::Command::new("sh");
        c.args(["-c", command]);
        c
    };
    cmd.current_dir(dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    crate::testing::runner::no_console(&mut cmd);
    crate::workflow::process_tree::prepare(&mut cmd);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("could not start the shell: {e}"))?;
    // A timeout ends what the command started too (a build, a server).
    let tree = crate::workflow::process_tree::ProcessTree::attach(&child);
    // Each pipe is read on its own thread; what it read comes back on a
    // channel, so a program the shell started (which keeps the pipes open
    // after the shell is killed) cannot hold this answer up.
    fn reader(pipe: Option<impl Read + Send + 'static>) -> std::sync::mpsc::Receiver<Vec<u8>> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let s = pipe.map(read_bounded).unwrap_or_default();
            let _ = tx.send(s);
        });
        rx
    }
    let (t_out, t_err) = (reader(child.stdout.take()), reader(child.stderr.take()));
    let start = Instant::now();
    let mut was_stopped = false;
    let status = loop {
        if let Ok(Some(s)) = child.try_wait() {
            break Some(s);
        }
        let stopped = stop.load(std::sync::atomic::Ordering::SeqCst);
        if stopped || start.elapsed() > timeout {
            tree.kill();
            let _ = child.kill();
            let _ = child.wait();
            was_stopped = stopped;
            break None;
        }
        std::thread::sleep(Duration::from_millis(30));
    };
    let collect = |rx: std::sync::mpsc::Receiver<Vec<u8>>| {
        // The rest of the output follows the shell's end at once, unless a
        // program it left running in the background holds the pipe.
        let b = rx
            .recv_timeout(Duration::from_secs(if status.is_some() { 5 } else { 2 }))
            .unwrap_or_default();
        String::from_utf8_lossy(&b).to_string()
    };
    let (o, e) = (collect(t_out), collect(t_err));
    // A program the command left running in the background goes on.
    if status.is_some() {
        tree.release();
    }
    let mut text = o.trim_end().to_string();
    if !e.trim().is_empty() {
        text.push_str(&format!("\n[stderr]\n{}", e.trim_end()));
    }
    let text = cut(&text, 30_000);
    match status {
        Some(s) if s.success() => Ok(format!("Exit code 0.\n{text}")),
        Some(s) => Err(format!("Exit code {}.\n{text}", s.code().unwrap_or(-1))),
        None if was_stopped => Err(format!("Stopped by the user.\n{text}")),
        None => Err(format!(
            "Stopped after {} s (timeout).\n{text}",
            timeout.as_secs()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_found_whole() {
        assert_eq!(find_word("let area = area_of(area);", "area"), Some(4));
        assert_eq!(find_word("fn area_of()", "area"), None);
        assert_eq!(find_word("x.parse()", "parse"), Some(2));
        assert_eq!(find_word("let é = 1;", ""), None);
    }

    #[test]
    fn rename_files_outside_the_roots_are_split_off() {
        // MCP-22
        let base = std::env::temp_dir().join(format!("rs-split-rename-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (a, b) = (base.join("proj"), base.join("vendored"));
        std::fs::create_dir_all(a.join("src")).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join("src/x.rs"), "").unwrap();
        std::fs::write(b.join("y.rs"), "").unwrap();
        let files = vec![
            (a.join("src/x.rs"), 1),
            (b.join("y.rs"), 2),
            (a.join("src/../../vendored/y.rs"), 3),
            (a.join("src/new.rs"), 4),
        ];
        let (inside, outside) = split_rename_files(std::slice::from_ref(&a), files);
        assert_eq!(inside.iter().map(|f| f.1).collect::<Vec<_>>(), [1, 4]);
        assert_eq!(outside.iter().map(|f| f.1).collect::<Vec<_>>(), [2, 3]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn huge_output_is_bounded() {
        // MCP-14: about 50 MB in, at most about 1 MiB kept, the gap marked, the whole pipe read.
        struct Endless(usize);
        impl Read for Endless {
            fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
                let n = b.len().min(self.0);
                b[..n].fill(b'x');
                self.0 -= n;
                Ok(n)
            }
        }
        let out = read_bounded(Endless(50_000_000));
        assert!(out.len() < (1 << 20) + 200, "{} bytes", out.len());
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains("bytes not kept"), "the marker");
        // Short output is kept whole.
        assert_eq!(read_bounded(&b"hello"[..]), b"hello");
    }

    #[test]
    fn shell_commands_answer_with_their_output() {
        let r = run_shell(
            "echo hello",
            &crate::tempdirs::system_temp_dir(),
            Duration::from_secs(60),
        )
        .unwrap();
        assert!(r.contains("hello"), "{r}");
        assert!(
            run_shell(
                "exit 3",
                &crate::tempdirs::system_temp_dir(),
                Duration::from_secs(60)
            )
            .unwrap_err()
            .starts_with("Exit code 3")
        );
    }

    #[test]
    #[cfg(unix)]
    fn a_stop_ends_the_command() {
        // MCP-13: the stop flag ends the command long before its timeout.
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = stop.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        let t = Instant::now();
        let r = run_shell_stoppable(
            "sleep 30",
            &crate::tempdirs::system_temp_dir(),
            Duration::from_secs(60),
            &stop,
        );
        assert!(t.elapsed() < Duration::from_secs(5));
        assert!(r.is_err_and(|e| e.starts_with("Stopped by the user")));
    }

    #[test]
    fn a_timeout_ends_what_the_command_started() {
        // The command starts a grandchild that writes one file at once and
        // another `late` seconds later; the timeout ends it first. (A PowerShell
        // grandchild needs the longer times to start.)
        let (limit, late) = if cfg!(windows) { (5, 8) } else { (1, 3) };
        let tmp = crate::designer::ide::test_dirs::TempDir::new("shell_tree");
        let dir = tmp.path();
        let command = if cfg!(windows) {
            format!(
                "Start-Process powershell -WindowStyle Hidden -ArgumentList '-NoProfile','-Command','Set-Content started.txt x; Start-Sleep {late}; Set-Content late.txt x'; Start-Sleep 30"
            )
        } else {
            format!("(echo x > started.txt; sleep {late}; echo x > late.txt) & sleep 30")
        };
        let r = run_shell(&command, dir, Duration::from_secs(limit));
        assert!(
            r.as_ref().is_err_and(|e| e.starts_with("Stopped after")),
            "{r:?}"
        );
        assert!(
            dir.join("started.txt").exists(),
            "the grandchild did not start in time"
        );
        std::thread::sleep(Duration::from_secs(late));
        assert!(
            !dir.join("late.txt").exists(),
            "the grandchild outlived the timeout"
        );
    }
}
