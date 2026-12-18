//! Breakpoints and watches: what the user set, kept per project in
//! `.forge/debug.json` (paths relative to the project).

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// A source breakpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Breakpoint {
    /// Stable while the IDE runs (the gutter mark's tag).
    pub id: u64,
    pub path: PathBuf,
    /// 0-based.
    pub line: usize,
    pub enabled: bool,
    /// Stops only when this expression is true (empty: always).
    pub condition: String,
    /// Stops on the hit this says (`3`, `>= 5`, `% 2`; the adapter's
    /// syntax); empty: every hit.
    pub hit_condition: String,
    /// A logpoint: prints this (`{expr}` interpolated) instead of
    /// stopping.
    pub log_message: String,
    /// What the adapter said: `Some(false)` when it could not place it.
    pub verified: Option<bool>,
    /// The adapter's reason when it could not place it.
    pub message: Option<String>,
}

impl Breakpoint {
    pub fn is_logpoint(&self) -> bool {
        !self.log_message.trim().is_empty()
    }
    pub fn is_conditional(&self) -> bool {
        !self.condition.trim().is_empty() || !self.hit_condition.trim().is_empty()
    }
    /// One line for the Breakpoints pane and tooltips.
    pub fn describe(&self) -> String {
        let name = self
            .path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let mut s = format!("{name}:{}", self.line + 1);
        if !self.condition.trim().is_empty() {
            s.push_str(&format!("  when {}", self.condition.trim()));
        }
        if !self.hit_condition.trim().is_empty() {
            s.push_str(&format!("  hit count {}", self.hit_condition.trim()));
        }
        if self.is_logpoint() {
            s.push_str(&format!("  logs \"{}\"", self.log_message.trim()));
        }
        if !self.enabled {
            s.push_str("  (disabled)");
        } else if self.verified == Some(false) {
            s.push_str(&format!(
                "  (not placed{})",
                self.message
                    .as_deref()
                    .map(|m| format!(": {m}"))
                    .unwrap_or_default()
            ));
        }
        s
    }
}

/// What `setBreakpoints` sends for one breakpoint (1-based line).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceBreakpoint {
    pub line: usize,
    pub condition: Option<String>,
    pub hit_condition: Option<String>,
    pub log_message: Option<String>,
}

impl SourceBreakpoint {
    pub fn to_json(&self) -> Value {
        let mut v = json!({ "line": self.line });
        if let Some(c) = &self.condition {
            v["condition"] = json!(c);
        }
        if let Some(c) = &self.hit_condition {
            v["hitCondition"] = json!(c);
        }
        if let Some(c) = &self.log_message {
            v["logMessage"] = json!(c);
        }
        v
    }
}

fn opt(s: &str) -> Option<String> {
    let t = s.trim();
    (!t.is_empty()).then(|| t.to_string())
}

/// The breakpoints of a project.
#[derive(Clone, Debug, Default)]
pub struct Breakpoints {
    list: Vec<Breakpoint>,
    next_id: u64,
}

fn same(a: &Path, b: &Path) -> bool {
    crate::lsp::same_path(a, b)
}

impl Breakpoints {
    pub fn all(&self) -> &[Breakpoint] {
        &self.list
    }
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
    pub fn len(&self) -> usize {
        self.list.len()
    }
    pub fn get(&self, id: u64) -> Option<&Breakpoint> {
        self.list.iter().find(|b| b.id == id)
    }
    pub fn get_mut(&mut self, id: u64) -> Option<&mut Breakpoint> {
        self.list.iter_mut().find(|b| b.id == id)
    }
    /// The breakpoint on `line` of `path`.
    pub fn at(&self, path: &Path, line: usize) -> Option<&Breakpoint> {
        self.list
            .iter()
            .find(|b| b.line == line && same(&b.path, path))
    }
    /// Adds a breakpoint (or returns the one there).
    pub fn add(&mut self, path: &Path, line: usize) -> u64 {
        if let Some(b) = self.at(path, line) {
            return b.id;
        }
        self.next_id += 1;
        let id = self.next_id;
        self.list.push(Breakpoint {
            id,
            path: path.to_path_buf(),
            line,
            enabled: true,
            condition: String::new(),
            hit_condition: String::new(),
            log_message: String::new(),
            verified: None,
            message: None,
        });
        id
    }
    /// Adds a breakpoint on `line`, or removes the one there; whether one
    /// is there now.
    pub fn toggle(&mut self, path: &Path, line: usize) -> bool {
        match self.at(path, line).map(|b| b.id) {
            Some(id) => {
                self.remove(id);
                false
            }
            None => {
                self.add(path, line);
                true
            }
        }
    }
    pub fn remove(&mut self, id: u64) -> Option<Breakpoint> {
        let i = self.list.iter().position(|b| b.id == id)?;
        Some(self.list.remove(i))
    }
    pub fn clear(&mut self) {
        self.list.clear();
    }
    /// The files that have breakpoints.
    pub fn files(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = Vec::new();
        for b in &self.list {
            if !out.iter().any(|p| same(p, &b.path)) {
                out.push(b.path.clone());
            }
        }
        out
    }
    pub fn in_file(&self, path: &Path) -> Vec<&Breakpoint> {
        let mut v: Vec<&Breakpoint> = self.list.iter().filter(|b| same(&b.path, path)).collect();
        v.sort_by_key(|b| b.line);
        v
    }
    /// What `setBreakpoints` sends for `path` (the enabled ones), with
    /// the ids in the same order.
    pub fn requested(&self, path: &Path) -> (Vec<SourceBreakpoint>, Vec<u64>) {
        self.in_file(path)
            .into_iter()
            .filter(|b| b.enabled)
            .map(|b| {
                (
                    SourceBreakpoint {
                        line: b.line + 1,
                        condition: opt(&b.condition),
                        hit_condition: opt(&b.hit_condition),
                        log_message: opt(&b.log_message),
                    },
                    b.id,
                )
            })
            .unzip()
    }
    /// Moves breakpoints of `path` to the lines the editor has now (the
    /// gutter marks follow edits; `lines` maps id to line).
    pub fn follow_lines(&mut self, lines: &[(u64, usize)]) -> bool {
        let mut changed = false;
        for (id, line) in lines {
            if let Some(b) = self.get_mut(*id)
                && b.line != *line
            {
                b.line = *line;
                changed = true;
            }
        }
        changed
    }
    /// Forgets what the adapter said (a new session).
    pub fn reset_verified(&mut self) {
        for b in &mut self.list {
            b.verified = None;
            b.message = None;
        }
    }
}

/// A breakpoint on a function by name (New Breakpoint > Function
/// Breakpoint).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FunctionBp {
    /// Stable while the IDE runs ([`FUNCTION_IDS`] and up).
    pub id: u64,
    pub name: String,
    pub enabled: bool,
    pub condition: String,
    pub hit_condition: String,
    pub verified: Option<bool>,
    pub message: Option<String>,
}

/// Where function breakpoints' ids start (source breakpoints' are below).
pub const FUNCTION_IDS: u64 = 1 << 40;

impl FunctionBp {
    pub fn describe(&self) -> String {
        let mut s = format!("Function: {}", self.name);
        if !self.condition.trim().is_empty() {
            s.push_str(&format!("  when {}", self.condition.trim()));
        }
        if !self.hit_condition.trim().is_empty() {
            s.push_str(&format!("  hit count {}", self.hit_condition.trim()));
        }
        if !self.enabled {
            s.push_str("  (disabled)");
        } else if self.verified == Some(false) {
            s.push_str(&format!(
                "  (not found{})",
                self.message
                    .as_deref()
                    .map(|m| format!(": {m}"))
                    .unwrap_or_default()
            ));
        }
        s
    }
    /// What `setFunctionBreakpoints` sends for it.
    pub fn request(&self) -> super::session::FunctionBreakpoint {
        super::session::FunctionBreakpoint {
            name: self.name.trim().to_string(),
            condition: opt(&self.condition),
            hit_condition: opt(&self.hit_condition),
        }
    }
}

/// A data breakpoint as a project keeps it (Break When Value Changes):
/// the expression watched and the function it was set in.  The address it
/// watched is gone with the session; the next session sets it again the
/// first time the program stops in that function (where the variable
/// exists).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataBpSetting {
    pub name: String,
    /// The function it was set in, as the call stack named it (`None`:
    /// anywhere it can be watched).
    pub function: Option<String>,
    pub enabled: bool,
}

/// An exception filter's setting (Exception Settings).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExceptionSetting {
    pub filter: String,
    pub enabled: bool,
    pub condition: String,
}

/// What a project keeps: breakpoints, function and data breakpoints,
/// watches, exception settings (and the filters the adapter offered last,
/// for the dialog while nothing is debugged).
#[derive(Clone, Debug, Default)]
pub struct DebugState {
    pub breakpoints: Breakpoints,
    pub watches: Vec<String>,
    pub functions: Vec<FunctionBp>,
    pub exceptions: Vec<ExceptionSetting>,
    pub known_filters: Vec<super::session::ExceptionFilter>,
    pub data: Vec<DataBpSetting>,
}

/// Where a project's debugger state lives.
pub fn state_path(root: &Path) -> PathBuf {
    root.join(".forge").join("debug.json")
}

impl DebugState {
    /// The JSON (paths relative to `root` when inside it).
    pub fn to_json(&self, root: &Path) -> Value {
        let bps: Vec<Value> = self
            .breakpoints
            .all()
            .iter()
            .map(|b| {
                let p = b
                    .path
                    .strip_prefix(root)
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|_| b.path.clone());
                let mut v =
                    json!({ "path": p.to_string_lossy().replace('\\', "/"), "line": b.line + 1 });
                if !b.enabled {
                    v["enabled"] = json!(false);
                }
                for (k, s) in [
                    ("condition", &b.condition),
                    ("hitCondition", &b.hit_condition),
                    ("logMessage", &b.log_message),
                ] {
                    if !s.trim().is_empty() {
                        v[k] = json!(s);
                    }
                }
                v
            })
            .collect();
        let mut v = json!({ "breakpoints": bps, "watches": self.watches });
        if !self.functions.is_empty() {
            let list: Vec<Value> = self
                .functions
                .iter()
                .map(|f| {
                    let mut o = json!({ "name": f.name });
                    if !f.enabled {
                        o["enabled"] = json!(false);
                    }
                    for (k, s) in [
                        ("condition", &f.condition),
                        ("hitCondition", &f.hit_condition),
                    ] {
                        if !s.trim().is_empty() {
                            o[k] = json!(s);
                        }
                    }
                    o
                })
                .collect();
            v["functionBreakpoints"] = Value::Array(list);
        }
        if !self.data.is_empty() {
            let list: Vec<Value> = self
                .data
                .iter()
                .map(|d| {
                    let mut o = json!({ "expression": d.name });
                    if let Some(f) = &d.function {
                        o["function"] = json!(f);
                    }
                    if !d.enabled {
                        o["enabled"] = json!(false);
                    }
                    o
                })
                .collect();
            v["dataBreakpoints"] = Value::Array(list);
        }
        if !self.exceptions.is_empty() {
            let list: Vec<Value> = self
                .exceptions
                .iter()
                .map(|e| {
                    let mut o = json!({ "filter": e.filter, "enabled": e.enabled });
                    if !e.condition.trim().is_empty() {
                        o["condition"] = json!(e.condition);
                    }
                    o
                })
                .collect();
            v["exceptions"] = Value::Array(list);
        }
        if !self.known_filters.is_empty() {
            let list: Vec<Value> = self
                .known_filters
                .iter()
                .map(|f| {
                    let mut o = json!({ "filter": f.filter, "label": f.label, "default": f.default, "supportsCondition": f.supports_condition });
                    if let Some(d) = &f.description {
                        o["description"] = json!(d);
                    }
                    if let Some(d) = &f.condition_description {
                        o["conditionDescription"] = json!(d);
                    }
                    o
                })
                .collect();
            v["exceptionFilters"] = Value::Array(list);
        }
        v
    }

    /// Adds a function breakpoint; its id.
    pub fn add_function(&mut self, name: &str) -> u64 {
        let id = self
            .functions
            .iter()
            .map(|f| f.id + 1)
            .max()
            .unwrap_or(FUNCTION_IDS)
            .max(FUNCTION_IDS);
        self.functions.push(FunctionBp {
            id,
            name: name.trim().to_string(),
            enabled: true,
            condition: String::new(),
            hit_condition: String::new(),
            verified: None,
            message: None,
        });
        id
    }
    pub fn function(&self, id: u64) -> Option<&FunctionBp> {
        self.functions.iter().find(|f| f.id == id)
    }
    pub fn function_mut(&mut self, id: u64) -> Option<&mut FunctionBp> {
        self.functions.iter_mut().find(|f| f.id == id)
    }
    /// The enabled function breakpoints as sent, with their ids in order.
    pub fn requested_functions(&self) -> (Vec<super::session::FunctionBreakpoint>, Vec<u64>) {
        self.functions
            .iter()
            .filter(|f| f.enabled && !f.name.trim().is_empty())
            .map(|f| (f.request(), f.id))
            .unzip()
    }
    /// The exception filters turned on, with their conditions (`known`:
    /// the adapter's filters; those the user never set are not on).
    pub fn exception_options(&self) -> Vec<(String, Option<String>)> {
        self.exceptions
            .iter()
            .filter(|e| e.enabled)
            .map(|e| (e.filter.clone(), opt(&e.condition)))
            .collect()
    }

    pub fn from_json(v: &Value, root: &Path) -> DebugState {
        let mut st = DebugState::default();
        for b in v
            .get("breakpoints")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let (Some(p), Some(line)) = (
                b.get("path").and_then(Value::as_str),
                b.get("line").and_then(Value::as_u64),
            ) else {
                continue;
            };
            let p = Path::new(p);
            let path = if p.is_absolute() {
                p.to_path_buf()
            } else {
                root.join(p)
            };
            let id = st.breakpoints.add(&path, (line as usize).saturating_sub(1));
            let bp = st.breakpoints.get_mut(id).unwrap();
            bp.enabled = b.get("enabled").and_then(Value::as_bool).unwrap_or(true);
            let s = |k: &str| {
                b.get(k)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            };
            bp.condition = s("condition");
            bp.hit_condition = s("hitCondition");
            bp.log_message = s("logMessage");
        }
        st.watches = v
            .get("watches")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        for f in v
            .get("functionBreakpoints")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(name) = f.get("name").and_then(Value::as_str) else {
                continue;
            };
            let id = st.add_function(name);
            let s = |k: &str| {
                f.get(k)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            };
            let fb = st.function_mut(id).unwrap();
            fb.enabled = f.get("enabled").and_then(Value::as_bool).unwrap_or(true);
            fb.condition = s("condition");
            fb.hit_condition = s("hitCondition");
        }
        for e in v
            .get("exceptions")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(filter) = e.get("filter").and_then(Value::as_str) else {
                continue;
            };
            let enabled = e.get("enabled").and_then(Value::as_bool).unwrap_or(true);
            let condition = e
                .get("condition")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            st.exceptions.push(ExceptionSetting {
                filter: filter.to_string(),
                enabled,
                condition,
            });
        }
        for d in v
            .get("dataBreakpoints")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(name) = d
                .get("expression")
                .and_then(Value::as_str)
                .filter(|n| !n.trim().is_empty())
            else {
                continue;
            };
            let function = d
                .get("function")
                .and_then(Value::as_str)
                .map(str::to_string);
            st.data.push(DataBpSetting {
                name: name.to_string(),
                function,
                enabled: d.get("enabled").and_then(Value::as_bool).unwrap_or(true),
            });
        }
        st.known_filters = v
            .get("exceptionFilters")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(super::session::ExceptionFilter::from_json)
            .collect();
        st
    }

    pub fn load(root: &Path) -> DebugState {
        Self::load_checked(root).0
    }

    /// The saved state, and what to tell the user when the file is there but cannot be read: the state is empty
    /// then, and a copy of the file is kept.
    pub fn load_checked(root: &Path) -> (DebugState, Option<String>) {
        let path = state_path(root);
        match read_state(&path) {
            Ok(v) => (
                v.map(|v| DebugState::from_json(&v, root))
                    .unwrap_or_default(),
                None,
            ),
            Err(e) => {
                let kept = std::fs::copy(&path, bad_path(&path)).is_ok();
                (DebugState::default(), Some(unreadable(&path, &e, kept)))
            }
        }
    }

    /// Writes `.forge/debug.json` (removes it when there is nothing to
    /// keep).  A file that cannot be read is moved or copied to `debug.json.bad` first; the text
    /// returned tells the user.
    pub fn save(&self, root: &Path) -> std::io::Result<Option<String>> {
        let path = state_path(root);
        let (old, problem) = match read_state(&path) {
            Ok(v) => (v, None),
            Err(e) => (None, Some(e)),
        };
        // `skipFiles` (the debugger's step filter patterns) is the user's, not this state's:
        // it stays in the file.
        let skip_files = old
            .and_then(|v| v.get("skipFiles").cloned())
            .filter(|s| s.as_array().is_some_and(|a| !a.is_empty()));
        let mut json = if self.breakpoints.is_empty()
            && self.watches.is_empty()
            && self.functions.is_empty()
            && self.exceptions.is_empty()
            && self.data.is_empty()
        {
            if skip_files.is_none() {
                // Nothing to write over a file that cannot be read: it stays for the user to mend.
                if problem.is_none() && path.exists() {
                    std::fs::remove_file(&path)?;
                }
                return Ok(None);
            }
            json!({})
        } else {
            self.to_json(root)
        };
        if let Some(s) = skip_files {
            json["skipFiles"] = s;
        }
        if problem.is_some() {
            let bad = bad_path(&path);
            std::fs::copy(&path, &bad)
                .map(|_| ())
                .or_else(|_| std::fs::rename(&path, &bad))?;
        }
        ccl::fsutil::write_atomic(
            &path,
            serde_json::to_string_pretty(&json).unwrap_or_default(),
        )?;
        Ok(problem.map(|e| unreadable(&path, &e, true)))
    }
}

/// The JSON object in the state file (`None`: no file, or an empty one).
fn read_state(path: &Path) -> Result<Option<Value>, String> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    if bytes.trim_ascii().is_empty() {
        return Ok(None);
    }
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(v) if v.is_object() => Ok(Some(v)),
        Ok(_) => Err("not a JSON object".into()),
        Err(e) => Err(e.to_string()),
    }
}

/// Where a state file that cannot be read is kept.
fn bad_path(path: &Path) -> PathBuf {
    path.with_extension("json.bad")
}

fn unreadable(path: &Path, why: &str, kept: bool) -> String {
    let copy = if kept {
        format!(" A copy is kept as {}.", bad_path(path).display())
    } else {
        String::new()
    };
    format!(
        "Could not read the breakpoints and watches in {}: {why}.{copy}",
        path.display()
    )
}

// ---- lines with code ----------------------------------------------------------------

/// How far below a line without code a click looks for one to put the
/// breakpoint on (Visual Studio moves it to the next statement).
pub const NEXT_CODE_LINES: usize = 5;

/// What counts as a line without code in a file's language: blank lines,
/// comments (line, block and doc comments) and, for Rust, attribute-only
/// lines.  A debugger cannot stop on those.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodeRule {
    pub comments: crate::lang::Comments,
    /// Block comments nest (Rust, Nim).
    pub nested: bool,
    /// `#[...]` / `#![...]` lines are not code (Rust attributes).
    pub attributes: bool,
}

impl CodeRule {
    /// The rule for `path`: its language's comments (the IDE's languages,
    /// then the common C-like and `#`-comment ones by extension).
    pub fn for_path(path: &Path) -> Option<CodeRule> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let comments = match crate::lang::for_path(path) {
            Some(l) => l.comments(),
            None => {
                let (line, block) = match ext.as_str() {
                    "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" | "m" | "mm" | "cs"
                    | "java" | "js" | "jsx" | "mjs" | "ts" | "tsx" | "go" | "kt" | "swift"
                    | "dart" | "scala" | "odin" | "v" => ("//", Some(("/*", "*/"))),
                    "py" | "pyw" | "sh" | "bash" | "rb" | "pl" | "r" | "jl" | "ps1" => ("#", None),
                    "lua" => ("--", Some(("--[[", "]]"))),
                    _ => return None,
                };
                crate::lang::Comments { line, block }
            }
        };
        Some(CodeRule {
            comments,
            nested: ext == "rs" || comments.block == Some(("#[", "]#")),
            attributes: ext == "rs",
        })
    }

    /// Whether each of `lines` has code.
    pub fn code_lines<S: AsRef<str>>(&self, lines: &[S]) -> Vec<bool> {
        let (lc, block) = (self.comments.line, self.comments.block);
        // Open block comments, open attribute brackets.
        let (mut depth, mut attr) = (0usize, 0usize);
        let mut out = Vec::with_capacity(lines.len());
        for line in lines {
            let s = line.as_ref();
            let b = s.as_bytes();
            let mut code = false;
            let mut i = 0;
            while i < b.len() {
                // Never slice inside a multi-byte character (LSPDBG-02).
                while i < b.len() && !s.is_char_boundary(i) {
                    i += 1;
                }
                if i >= b.len() {
                    break;
                }
                let rest = &s[i..];
                if depth > 0 {
                    let (open, close) = block.expect("in a block comment");
                    if rest.starts_with(close) {
                        depth -= 1;
                        i += close.len();
                    } else if self.nested && rest.starts_with(open) {
                        depth += 1;
                        i += open.len();
                    } else {
                        i += rest.chars().next().map_or(1, char::len_utf8);
                    }
                    continue;
                }
                let c = b[i];
                if c.is_ascii_whitespace() {
                    i += 1;
                    continue;
                }
                if let Some((open, _)) = block
                    && rest.starts_with(open)
                {
                    depth += 1;
                    i += open.len();
                    continue;
                }
                if !lc.is_empty()
                    && rest.starts_with(lc)
                    && !(self.attributes && (rest.starts_with("#[") || rest.starts_with("#![")))
                {
                    break;
                }
                // An attribute (until its brackets close) is not code.
                if self.attributes
                    && attr == 0
                    && !code
                    && (rest.starts_with("#[") || rest.starts_with("#!["))
                {
                    attr = 1;
                    i += if rest.starts_with("#[") { 2 } else { 3 };
                    continue;
                }
                if attr > 0 {
                    match c {
                        b'[' => attr += 1,
                        b']' => attr -= 1,
                        b'"' => i = skip_string(b, i) - 1,
                        _ => {}
                    }
                    i += rest.chars().next().map_or(1, char::len_utf8);
                    continue;
                }
                code = true;
                match c {
                    b'"' => i = skip_string(b, i),
                    // A character literal ('"', '\''); a lifetime is left.
                    b'\'' if b.get(i + 2) == Some(&b'\'') => i += 3,
                    b'\'' if b.get(i + 1) == Some(&b'\\') => {
                        i = b[i + 2..]
                            .iter()
                            .position(|&x| x == b'\'')
                            .map_or(b.len(), |k| i + 3 + k)
                    }
                    _ => i += rest.chars().next().map_or(1, char::len_utf8),
                }
            }
            out.push(code);
        }
        out
    }
}

/// The index after the string literal starting at `b[i]` (a `"`), or
/// the line's end when it does not close there.
fn skip_string(b: &[u8], i: usize) -> usize {
    let mut j = i + 1;
    while j < b.len() {
        match b[j] {
            b'\\' => j += 2,
            b'"' => return j + 1,
            _ => j += 1,
        }
    }
    b.len()
}

/// The line a breakpoint asked for on `line` goes on: `line` when it has
/// code, else the next line with code within [`NEXT_CODE_LINES`];
/// `None` when there is none that close (or `line` is past the end).
/// Without a rule only blank lines are skipped.
pub fn breakpoint_line<S: AsRef<str>>(
    lines: &[S],
    line: usize,
    rule: Option<&CodeRule>,
) -> Option<usize> {
    if line >= lines.len() {
        return None;
    }
    let last = (line + NEXT_CODE_LINES).min(lines.len() - 1);
    match rule {
        Some(r) => {
            let code = r.code_lines(&lines[..=last]);
            (line..=last).find(|&l| code[l])
        }
        None => (line..=last).find(|&l| !lines[l].as_ref().trim().is_empty()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_lines_do_not_panic_on_non_ascii() {
        // LSPDBG-02
        let rule = CodeRule {
            comments: crate::lang::Comments {
                line: "//",
                block: Some(("/*", "*/")),
            },
            nested: true,
            attributes: true,
        };
        let lines = [
            "let c = 'é';",
            "let s = \"a",
            "  größer\";",
            "#[doc = \"ü\"] // ö",
            "let π = 3;",
            "\"\\é\"",
        ];
        assert_eq!(
            rule.code_lines(&lines),
            [true, true, true, false, true, true]
        );
        assert_eq!(breakpoint_line(&lines, 0, Some(&rule)), Some(0));
    }

    #[test]
    fn breakpoints_toggle_and_persist() {
        let root = std::env::temp_dir().join(format!("rs-debug-state-{}", std::process::id()));
        let main = root.join("src").join("main.rs");
        let mut st = DebugState::default();
        assert!(st.breakpoints.toggle(&main, 4));
        assert!(st.breakpoints.toggle(&main, 2));
        assert!(!st.breakpoints.toggle(&main, 4));
        let id = st.breakpoints.add(&main, 9);
        {
            let b = st.breakpoints.get_mut(id).unwrap();
            b.condition = "i > 3".into();
            b.log_message = "i = {i}".into();
        }
        let other = st.breakpoints.add(&root.join("src/lib.rs"), 0);
        st.breakpoints.get_mut(other).unwrap().enabled = false;
        st.watches = vec!["v.len()".into()];
        let fid = st.add_function("my_crate::compute");
        st.function_mut(fid).unwrap().condition = "n > 2".into();
        st.exceptions.push(ExceptionSetting {
            filter: "cpp_throw".into(),
            enabled: true,
            condition: "std::bad_alloc".into(),
        });
        st.exceptions.push(ExceptionSetting {
            filter: "cpp_catch".into(),
            enabled: false,
            condition: String::new(),
        });
        st.data.push(DataBpSetting {
            name: "total".into(),
            function: Some("my_crate::main".into()),
            enabled: true,
        });
        st.data.push(DataBpSetting {
            name: "self.count".into(),
            function: None,
            enabled: false,
        });
        st.known_filters.push(crate::debug::ExceptionFilter {
            filter: "cpp_throw".into(),
            label: "C++: on throw".into(),
            description: None,
            default: false,
            supports_condition: true,
            condition_description: None,
        });
        let (req, ids) = st.breakpoints.requested(&main);
        assert_eq!(req.iter().map(|r| r.line).collect::<Vec<_>>(), [3, 10]);
        assert_eq!(ids.len(), 2);
        assert_eq!(
            req[1].to_json(),
            json!({"line": 10, "condition": "i > 3", "logMessage": "i = {i}"})
        );
        assert!(
            st.breakpoints
                .requested(&root.join("src/lib.rs"))
                .0
                .is_empty(),
            "disabled ones are not sent"
        );

        st.save(&root).unwrap();
        let back = DebugState::load(&root);
        assert_eq!(back.watches, ["v.len()"]);
        assert_eq!(back.functions.len(), 1);
        assert_eq!(
            (
                back.functions[0].name.as_str(),
                back.functions[0].condition.as_str(),
                back.functions[0].id >= FUNCTION_IDS
            ),
            ("my_crate::compute", "n > 2", true)
        );
        assert_eq!(
            back.functions[0].describe(),
            "Function: my_crate::compute  when n > 2"
        );
        assert_eq!(
            back.requested_functions().0[0].condition.as_deref(),
            Some("n > 2")
        );
        assert_eq!(
            back.exception_options(),
            [("cpp_throw".to_string(), Some("std::bad_alloc".to_string()))]
        );
        assert!(back.known_filters[0].supports_condition);
        assert_eq!(back.data, st.data);
        assert_eq!(back.breakpoints.len(), 3);
        let b = back.breakpoints.at(&main, 9).unwrap();
        assert_eq!(
            (b.condition.as_str(), b.log_message.as_str(), b.enabled),
            ("i > 3", "i = {i}", true)
        );
        assert!(
            !back
                .breakpoints
                .at(&root.join("src/lib.rs"), 0)
                .unwrap()
                .enabled
        );
        let text = std::fs::read_to_string(state_path(&root)).unwrap();
        assert!(text.contains("\"src/main.rs\""), "relative paths: {text}");
        DebugState::default().save(&root).unwrap();
        assert!(!state_path(&root).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_state_file_that_does_not_parse_is_kept_aside_before_it_is_replaced() {
        let root = std::env::temp_dir().join(format!("ff_debug_bad_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".forge")).unwrap();
        let (file, bad) = (state_path(&root), root.join(".forge/debug.json.bad"));
        let broken: &[&[u8]] = &[
            b"{\"breakpoints\": [",
            b"[1, 2]",
            b"{\"watches\": \"\xff\"}",
        ];
        for text in broken {
            let _ = std::fs::remove_file(&bad);
            std::fs::write(&file, text).unwrap();
            // Nothing to write: the file stays as the user left it.
            DebugState::default().save(&root).unwrap();
            assert_eq!(std::fs::read(&file).unwrap(), *text);
            let mut st = DebugState::default();
            st.watches.push("x".into());
            st.save(&root).unwrap();
            assert_eq!(std::fs::read(&bad).unwrap(), *text);
            assert_eq!(DebugState::load(&root).watches, ["x"]);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn breakpoints_follow_edits_and_describe_themselves() {
        let mut b = Breakpoints::default();
        let p = Path::new("/p/src/main.rs");
        let id = b.add(p, 4);
        assert!(b.follow_lines(&[(id, 6)]));
        assert!(b.at(p, 6).is_some() && b.at(p, 4).is_none());
        let bp = b.get_mut(id).unwrap();
        bp.hit_condition = "3".into();
        assert_eq!(bp.describe(), "main.rs:7  hit count 3");
        bp.verified = Some(false);
        bp.message = Some("no code".into());
        assert!(bp.describe().ends_with("(not placed: no code)"));
    }
}
