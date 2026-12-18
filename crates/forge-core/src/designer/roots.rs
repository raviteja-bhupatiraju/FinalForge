//! The workspace model: the folders ("roots") a window shows, which one is active, and the
//! `.code-workspace` file they are saved in.  Pure data and text: no widgets, no `App`.
//!
//! `Ide::project_root` stays the ACTIVE root (see `docs/multi-root-design.md`), so a window with
//! one root is a [`Workspace::single`]: one implicit root, no file.
//!
//! File format: VS Code's `.code-workspace` (JSON; `//` and `/* */` comments and trailing commas are
//! accepted on reading, as VS Code writes them).  What the IDE adds lives under the `"finalForge"` key
//! of the same file, which VS Code ignores; every key this module does not know is kept and written
//! back.  Comments are not kept.  Folder paths are written with `/`, relative to the file's folder.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use serde_json::{Map, Value, json};

use super::workspace::same_path;

/// The version of the `"finalForge"` extras.
pub const EXTRAS_VERSION: u64 = 1;
/// The top-level key of the IDE's own additions to a `.code-workspace` file.
pub const EXTRAS_KEY: &str = "finalForge";
/// Rust Studio's key: still read when `finalForge` is absent; a save writes only the new one. // legacy-name-ok
pub const LEGACY_EXTRAS_KEY: &str = "rustStudio"; // legacy-name-ok
/// The extension of a workspace file.
pub const EXTENSION: &str = "code-workspace";

/// One folder of the workspace.
#[derive(Clone, Debug, PartialEq)]
pub struct Root {
    /// The absolute folder.
    pub path: PathBuf,
    /// The display name, when the file gave one (VS Code's `name`); else the folder's.
    pub name: Option<String>,
    /// Per-root settings overrides (`finalForge.roots.<path as written>.settings`).
    pub settings: BTreeMap<String, Value>,
    /// The path as the file wrote it (kept so a save writes it back the same way).
    written: Option<String>,
}

impl Root {
    pub fn new(path: impl Into<PathBuf>) -> Root {
        Root {
            path: path.into(),
            name: None,
            settings: BTreeMap::new(),
            written: None,
        }
    }

    /// What the Projects tree and the status bar call the root.
    pub fn display_name(&self) -> String {
        self.name
            .clone()
            .filter(|n| !n.trim().is_empty())
            .or_else(|| {
                self.path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
            })
            .unwrap_or_else(|| self.path.display().to_string())
    }

    /// Whether the folder is gone (a root the file names stays in the model, shown as missing).
    pub fn is_missing(&self) -> bool {
        !self.path.is_dir()
    }
}

/// The roots of a window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Workspace {
    pub roots: Vec<Root>,
    /// Index into `roots` (0 when there are none).
    pub active: usize,
    /// The saved file (`None`: not saved yet, or one root opened on its own).
    pub file: Option<PathBuf>,
    /// One root opened with Open Project / Open Folder: not a "workspace" to the user.
    pub implicit: bool,
    /// Workspace-level settings overrides (`settings`).
    pub settings: BTreeMap<String, Value>,
    /// Keys of the file this module does not interpret (written back as they were).
    extra: Map<String, Value>,
    /// Folder entries that are not local paths (`{"uri": ...}`), kept for the save.
    foreign: Vec<Value>,
    /// Unknown keys under `finalForge`.
    extra_studio: Map<String, Value>,
}

impl Workspace {
    /// No root open.
    pub fn empty() -> Workspace {
        Workspace {
            implicit: true,
            ..Workspace::default()
        }
    }

    /// One root on its own (Open Project, Open Folder): the single-root session.
    pub fn single(path: impl Into<PathBuf>) -> Workspace {
        Workspace {
            roots: vec![Root::new(path)],
            implicit: true,
            ..Workspace::default()
        }
    }

    pub fn is_empty(&self) -> bool {
        self.roots.is_empty()
    }

    /// More than one root: the window is a real multi-root workspace.
    pub fn is_multi(&self) -> bool {
        self.roots.len() > 1
    }

    pub fn active_root(&self) -> Option<&Root> {
        self.roots.get(self.active)
    }

    /// The index of the root equal to `path`.
    pub fn position(&self, path: &Path) -> Option<usize> {
        self.roots.iter().position(|r| same_path(&r.path, path))
    }

    /// The root containing `path` (the innermost when roots nest).
    pub fn root_of(&self, path: &Path) -> Option<usize> {
        self.roots
            .iter()
            .enumerate()
            .filter(|(_, r)| path.ancestors().any(|a| same_path(a, &r.path)))
            .max_by_key(|(_, r)| r.path.components().count())
            .map(|(i, _)| i)
    }

    /// Adds a folder at the end (not again when it is a root already); its index.  The workspace stops
    /// being the implicit single root.
    pub fn add_root(&mut self, path: impl Into<PathBuf>) -> usize {
        let path = path.into();
        if let Some(i) = self.position(&path) {
            return i;
        }
        self.roots.push(Root::new(path));
        self.implicit = false;
        self.roots.len() - 1
    }

    /// Removes root `i`; the active root stays the same root when it can (else the previous one).
    pub fn remove_root(&mut self, i: usize) -> Option<Root> {
        if i >= self.roots.len() {
            return None;
        }
        let r = self.roots.remove(i);
        if self.active > i || self.active >= self.roots.len() {
            self.active = self.active.saturating_sub(1);
        }
        if self.roots.len() <= 1 && self.file.is_none() {
            self.implicit = true;
        }
        Some(r)
    }

    /// The root a window opens on: the active one when its folder exists, else the first that does.
    pub fn startup_root(&self) -> Option<usize> {
        if self.roots.get(self.active).is_some_and(|r| !r.is_missing()) {
            Some(self.active)
        } else {
            self.roots.iter().position(|r| !r.is_missing())
        }
    }

    /// What the next start reads to bring this window back: the saved file's path, or (a workspace not saved)
    /// `roots:<active index>` and the folders, tab separated; empty for a plain single project.
    pub fn last_session_text(&self) -> String {
        if let Some(f) = &self.file {
            return f.to_string_lossy().to_string();
        }
        if !self.is_multi() {
            return String::new();
        }
        let mut s = format!("roots:{}", self.active);
        for r in &self.roots {
            s.push('\t');
            s.push_str(&r.path.to_string_lossy());
        }
        s
    }

    /// The workspace [`Workspace::last_session_text`] describes (`None`: empty, or a file that cannot be read).
    pub fn from_last_session_text(text: &str) -> Option<Workspace> {
        if let Some(rest) = text.strip_prefix("roots:") {
            let mut parts = rest.split('\t');
            let active = parts.next()?.parse::<usize>().ok()?;
            let mut ws = Workspace::empty();
            for p in parts.filter(|p| !p.is_empty()) {
                ws.add_root(PathBuf::from(p));
            }
            ws.active = active.min(ws.roots.len().saturating_sub(1));
            return (!ws.roots.is_empty()).then_some(ws);
        }
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        Workspace::load(Path::new(text)).ok()
    }

    /// Makes root `i` the active one; `false` when there is none.
    pub fn set_active(&mut self, i: usize) -> bool {
        if i < self.roots.len() {
            self.active = i;
            true
        } else {
            false
        }
    }

    /// The effective value of setting `key` for root `i`: the root's, else the workspace's.
    pub fn setting(&self, i: usize, key: &str) -> Option<&Value> {
        self.roots
            .get(i)
            .and_then(|r| r.settings.get(key))
            .or_else(|| self.settings.get(key))
    }

    // ---- reading and writing the file ------------------------------------------

    /// Reads the text of the `.code-workspace` file at `file` (its folder resolves relative paths).
    pub fn parse(text: &str, file: &Path) -> Result<Workspace, String> {
        let v: Value = serde_json::from_str(&strip_jsonc(text))
            .map_err(|e| format!("not a workspace file: {e}"))?;
        let Value::Object(mut top) = v else {
            return Err("not a workspace file: the top level is not an object".into());
        };
        let base = file.parent().map(Path::to_path_buf).unwrap_or_default();
        let legacy = top.remove(LEGACY_EXTRAS_KEY);
        let studio = match top.remove(EXTRAS_KEY).or(legacy) {
            Some(Value::Object(m)) => m,
            _ => Map::new(),
        };
        let mut ws = Workspace {
            file: Some(file.to_path_buf()),
            ..Workspace::default()
        };
        let mut studio_roots = match studio.get("roots") {
            Some(Value::Object(m)) => m.clone(),
            _ => Map::new(),
        };
        for f in top
            .remove("folders")
            .and_then(|f| {
                if let Value::Array(a) = f {
                    Some(a)
                } else {
                    None
                }
            })
            .unwrap_or_default()
        {
            let path = f
                .get("path")
                .and_then(Value::as_str)
                .filter(|p| !p.is_empty());
            let Some(p) = path else {
                ws.foreign.push(f);
                continue;
            };
            let mut root = Root::new(resolve(&base, p));
            root.written = Some(p.to_string());
            root.name = f.get("name").and_then(Value::as_str).map(str::to_string);
            if let Some(Value::Object(m)) = studio_roots
                .remove(p)
                .and_then(|r| r.get("settings").cloned())
            {
                root.settings = m.into_iter().collect();
            }
            if ws.position(&root.path).is_none() {
                ws.roots.push(root);
            }
        }
        if let Some(Value::Object(m)) = top.remove("settings") {
            ws.settings = m.into_iter().collect();
        }
        // The active root: by the path as written, else by folder name.
        if let Some(a) = studio.get("active").and_then(Value::as_str) {
            ws.active = ws
                .roots
                .iter()
                .position(|r| r.written.as_deref() == Some(a) || r.display_name() == a)
                .unwrap_or(0);
        }
        ws.extra = top;
        ws.extra_studio = studio
            .into_iter()
            .filter(|(k, _)| !matches!(k.as_str(), "version" | "active" | "roots"))
            .collect();
        Ok(ws)
    }

    pub fn load(file: &Path) -> Result<Workspace, String> {
        let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
        Workspace::parse(&text, file)
    }

    /// The text of the file for `file` (paths relative to its folder).
    pub fn to_text(&self, file: &Path) -> String {
        let base = file.parent().map(Path::to_path_buf).unwrap_or_default();
        let mut folders: Vec<Value> = Vec::new();
        let mut studio_roots = Map::new();
        for r in &self.roots {
            let written = relative_to(&base, &r.path).unwrap_or_else(|| slashes(&r.path));
            let mut f = Map::new();
            f.insert("path".into(), json!(written));
            if let Some(n) = r.name.as_ref().filter(|n| !n.trim().is_empty()) {
                f.insert("name".into(), json!(n));
            }
            folders.push(Value::Object(f));
            if !r.settings.is_empty() {
                studio_roots.insert(written, json!({ "settings": r.settings }));
            }
        }
        folders.extend(self.foreign.iter().cloned());
        let mut top = Map::new();
        top.insert("folders".into(), Value::Array(folders));
        if !self.settings.is_empty() {
            top.insert("settings".into(), json!(self.settings));
        }
        for (k, v) in &self.extra {
            top.entry(k.clone()).or_insert_with(|| v.clone());
        }
        let mut studio = Map::new();
        studio.insert("version".into(), json!(EXTRAS_VERSION));
        if let Some(r) = self.active_root().filter(|_| self.roots.len() > 1) {
            studio.insert(
                "active".into(),
                json!(relative_to(&base, &r.path).unwrap_or_else(|| slashes(&r.path))),
            );
        }
        if !studio_roots.is_empty() {
            studio.insert("roots".into(), Value::Object(studio_roots));
        }
        for (k, v) in &self.extra_studio {
            studio.entry(k.clone()).or_insert_with(|| v.clone());
        }
        top.insert(EXTRAS_KEY.into(), Value::Object(studio));
        let mut text = serde_json::to_string_pretty(&Value::Object(top)).unwrap_or_default();
        text.push('\n');
        text
    }

    /// Writes the file and remembers it (the workspace is a real one from now on).
    pub fn save(&mut self, file: &Path) -> Result<(), String> {
        if let Some(dir) = file.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        ccl::fsutil::write_atomic(file, self.to_text(file))
            .map_err(|e| format!("{}: {e}", file.display()))?;
        self.file = Some(file.to_path_buf());
        self.implicit = false;
        Ok(())
    }
}

/// `p` as a folder path: absolute as it is, else relative to `base`; `.` and `..` folded.
fn resolve(base: &Path, p: &str) -> PathBuf {
    let native = PathBuf::from(p.replace('\\', "/"));
    let joined = if native.is_absolute() || p.starts_with('/') || p.as_bytes().get(1) == Some(&b':')
    {
        PathBuf::from(p)
    } else {
        base.join(&native)
    };
    fold(&joined)
}

/// Removes `.` and resolves `..` lexically (the folder need not exist).
fn fold(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn slashes(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

/// `path` relative to `base`, with `/`, using `..` where needed; `None` when they share no start
/// (another drive) so the absolute path is written instead.
pub fn relative_to(base: &Path, path: &Path) -> Option<String> {
    let (b, p): (Vec<_>, Vec<_>) = (base.components().collect(), path.components().collect());
    if b.is_empty() || p.is_empty() {
        return None;
    }
    let same = |x: &Component, y: &Component| {
        same_path(Path::new(x.as_os_str()), Path::new(y.as_os_str()))
    };
    let common = b.iter().zip(&p).take_while(|(x, y)| same(x, y)).count();
    // The roots (`/`, `C:\`) must agree, and more than the filesystem root must be shared to use `..`.
    let rooted = |c: &[Component]| {
        c.iter()
            .filter(|c| matches!(c, Component::Prefix(_) | Component::RootDir))
            .count()
    };
    if common < rooted(&b).max(1) {
        return None;
    }
    let ups = b.len() - common;
    if ups > 0 && common <= rooted(&b) {
        return None;
    }
    let mut parts: Vec<String> = vec!["..".to_string(); ups];
    parts.extend(
        p[common..]
            .iter()
            .map(|c| c.as_os_str().to_string_lossy().to_string()),
    );
    Some(if parts.is_empty() {
        ".".into()
    } else {
        parts.join("/")
    })
}

/// `text` without `//` and `/* */` comments and without trailing commas (strings are left alone).
pub fn strip_jsonc(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let (mut i, mut in_str) = (0, false);
    while i < chars.len() {
        let c = chars[i];
        if in_str {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 1;
            } else if c == '"' {
                in_str = false;
            }
        } else if c == '"' {
            in_str = true;
            out.push(c);
        } else if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        } else if c == '/' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i += 2;
            continue;
        } else if c == ',' {
            // A trailing comma: the next significant character closes the object or array.
            let mut j = i + 1;
            loop {
                while j < chars.len() && chars[j].is_whitespace() {
                    j += 1;
                }
                if chars.get(j) == Some(&'/') && chars.get(j + 1) == Some(&'/') {
                    while j < chars.len() && chars[j] != '\n' {
                        j += 1;
                    }
                } else if chars.get(j) == Some(&'/') && chars.get(j + 1) == Some(&'*') {
                    j += 2;
                    while j + 1 < chars.len() && !(chars[j] == '*' && chars[j + 1] == '/') {
                        j += 1;
                    }
                    j += 2;
                } else {
                    break;
                }
            }
            if !matches!(chars.get(j), Some('}' | ']')) {
                out.push(c);
            }
        } else {
            out.push(c);
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn a_single_root_is_implicit_and_active() {
        let w = Workspace::single("/work/app");
        assert!(w.implicit && !w.is_multi() && w.file.is_none());
        assert_eq!(w.active_root().unwrap().path, p("/work/app"));
        assert_eq!(w.active_root().unwrap().display_name(), "app");
        assert!(Workspace::empty().active_root().is_none());
    }

    #[test]
    fn adding_a_second_folder_makes_a_workspace_and_never_twice() {
        let mut w = Workspace::single("/work/app");
        assert_eq!(w.add_root("/work/svc"), 1);
        assert_eq!(w.add_root("/work/svc"), 1, "not twice");
        assert!(w.is_multi() && !w.implicit);
        assert_eq!(w.root_of(&p("/work/svc/src/main.go")), Some(1));
        assert_eq!(w.root_of(&p("/work/other/x")), None);
        // Nested roots: the innermost wins.
        w.add_root("/work/app/vendor/lib");
        assert_eq!(w.root_of(&p("/work/app/vendor/lib/a.c")), Some(2));
        assert_eq!(w.root_of(&p("/work/app/src/a.rs")), Some(0));
    }

    #[test]
    fn removing_a_root_keeps_the_active_root_when_it_can() {
        let mut w = Workspace::single("/a");
        w.add_root("/b");
        w.add_root("/c");
        w.set_active(2);
        w.remove_root(0);
        assert_eq!(
            w.active_root().unwrap().path,
            p("/c"),
            "the active root is still /c"
        );
        w.remove_root(1);
        assert_eq!(w.active_root().unwrap().path, p("/b"));
        assert!(
            w.implicit,
            "one root left and no file: a plain single-root session"
        );
        assert!(w.remove_root(5).is_none());
    }

    #[test]
    fn reads_a_vs_code_workspace_with_comments_and_trailing_commas() {
        let text = r#"{
            // the services
            "folders": [
                { "path": "svc", "name": "Service" },
                { "path": "../lib" }, /* c++ */
                { "path": "/abs/tools" },
                { "uri": "vscode-remote://ssh-remote+box/home/x" },
            ],
            "settings": { "editor.tabSize": 2, },
            "extensions": { "recommendations": ["a.b"] },
        }"#;
        let w = Workspace::parse(text, &p("/work/ws/team.code-workspace")).unwrap();
        let paths: Vec<_> = w.roots.iter().map(|r| r.path.clone()).collect();
        assert_eq!(paths, [p("/work/ws/svc"), p("/work/lib"), p("/abs/tools")]);
        assert_eq!(w.roots[0].display_name(), "Service");
        assert_eq!(w.roots[1].display_name(), "lib");
        assert_eq!(w.settings.get("editor.tabSize"), Some(&json!(2)));
        assert_eq!(w.file, Some(p("/work/ws/team.code-workspace")));
        assert!(!w.implicit);
        // Everything unknown comes back out on a save: VS Code's own keys and the remote folder.
        let out = Workspace::parse(
            &w.to_text(&p("/work/ws/team.code-workspace")),
            &p("/work/ws/team.code-workspace"),
        )
        .unwrap();
        assert_eq!(out.roots, w.roots);
        assert!(
            w.to_text(&p("/work/ws/team.code-workspace"))
                .contains("recommendations")
        );
        assert!(
            w.to_text(&p("/work/ws/team.code-workspace"))
                .contains("ssh-remote")
        );
    }

    #[test]
    fn the_extras_round_trip_under_final_forge_and_vs_code_ignores_them() {
        let file = p("/work/ws/team.code-workspace");
        let mut w = Workspace::single("/work/ws/svc");
        w.add_root("/work/lib");
        w.roots[1].name = Some("Lib".into());
        w.roots[0]
            .settings
            .insert("rust-analyzer.checkOnSave".into(), json!(false));
        w.settings.insert("editor.tabSize".into(), json!(4));
        w.set_active(1);
        let text = w.to_text(&file);
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            v["folders"],
            json!([{ "path": "svc" }, { "path": "../lib", "name": "Lib" }])
        );
        assert_eq!(v["finalForge"]["version"], 1);
        assert_eq!(v["finalForge"]["active"], "../lib");
        assert_eq!(v["settings"]["editor.tabSize"], 4);
        let back = Workspace::parse(&text, &file).unwrap();
        assert_eq!(back.active, 1);
        assert_eq!(
            back.roots[0].settings.get("rust-analyzer.checkOnSave"),
            Some(&json!(false))
        );
        assert_eq!(back.roots[1].display_name(), "Lib");
        // Per-root overrides win over the workspace's.
        assert_eq!(
            back.setting(0, "rust-analyzer.checkOnSave"),
            Some(&json!(false))
        );
        assert_eq!(back.setting(1, "editor.tabSize"), Some(&json!(4)));
        assert_eq!(back.setting(1, "nothing"), None);
    }

    #[test]
    fn backslashes_and_dot_segments_resolve_and_a_missing_folder_stays() {
        let w = Workspace::parse(
            r#"{"folders":[{"path":".\\a\\b"},{"path":"./c/../d"}]}"#,
            &p("/w/x.code-workspace"),
        )
        .unwrap();
        assert_eq!(w.roots[0].path, p("/w/a/b"));
        assert_eq!(w.roots[1].path, p("/w/d"));
        assert!(w.roots[0].is_missing(), "kept, shown as missing");
        assert!(
            w.to_text(&p("/w/x.code-workspace")).contains("\"a/b\""),
            "written with /"
        );
    }

    #[test]
    fn the_start_root_and_the_last_session_text() {
        let mut w = Workspace::single("/nope/a");
        w.add_root("/nope/b");
        w.set_active(1);
        assert_eq!(w.startup_root(), None, "no folder exists");
        let tmp = std::env::temp_dir().join(format!("rs_roots_startup_{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        w.add_root(tmp.clone());
        assert_eq!(w.startup_root(), Some(2), "the first folder that exists");
        let text = w.last_session_text();
        assert!(text.starts_with("roots:1\t"), "{text}");
        let back = Workspace::from_last_session_text(&text).unwrap();
        assert_eq!(back.roots.len(), 3);
        assert_eq!(back.active, 1);
        assert_eq!(
            Workspace::single("/a").last_session_text(),
            "",
            "a plain project is not a workspace"
        );
        assert!(Workspace::from_last_session_text("").is_none());
        w.file = Some(PathBuf::from("/x/y.code-workspace"));
        assert_eq!(w.last_session_text(), "/x/y.code-workspace");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn bad_files_are_errors_not_panics() {
        assert!(Workspace::parse("", &p("/x")).is_err());
        assert!(Workspace::parse("[1]", &p("/x")).is_err());
        assert!(
            Workspace::parse("{\"folders\": 3}", &p("/x"))
                .unwrap()
                .roots
                .is_empty()
        );
    }

    #[test]
    fn relative_to_walks_up_with_dotdot_and_falls_back_to_none_without_a_shared_root() {
        assert_eq!(
            relative_to(&p("/w/ws"), &p("/w/ws/a/b")).as_deref(),
            Some("a/b")
        );
        assert_eq!(
            relative_to(&p("/w/ws"), &p("/w/lib")).as_deref(),
            Some("../lib")
        );
        assert_eq!(relative_to(&p("/w/ws"), &p("/w/ws")).as_deref(), Some("."));
        assert_eq!(
            relative_to(&p("/w/ws"), &p("/x/y")),
            None,
            "nothing shared but the root: absolute"
        );
    }

    #[test]
    fn jsonc_strings_keep_their_slashes_and_commas() {
        let t = strip_jsonc(r#"{"u": "http://x//y,", "a": [1, 2,], /* c */ "b": "q\"//"}"#);
        let v: Value = serde_json::from_str(&t).unwrap();
        assert_eq!(v["u"], "http://x//y,");
        assert_eq!(v["a"], json!([1, 2]));
        assert_eq!(v["b"], "q\"//");
    }

    #[test]
    fn save_and_load_through_a_file() {
        let dir = std::env::temp_dir().join(format!("rs_roots_model_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("sub").join("my.code-workspace");
        let mut w = Workspace::single(dir.join("one"));
        w.add_root(dir.join("two"));
        w.save(&file).unwrap();
        let back = Workspace::load(&file).unwrap();
        assert_eq!(
            back.roots
                .iter()
                .map(|r| r.path.clone())
                .collect::<Vec<_>>(),
            [dir.join("one"), dir.join("two")]
        );
        assert_eq!(back.file, Some(file));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
