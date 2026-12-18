//! `AppStorage`: path-addressed, typed application settings with
//! property persistence.
//!
//! JVCL's app storage is a component with a tree of string values addressed
//! by `Section/Key` paths, concrete back-ends (INI, registry, XML, ...),
//! `SubStorages` that mount other storages at a path, and
//! `ReadPersistent`/`WritePersistent` which walk RTTI.  CCL keeps the path
//! model and the typed accessors, expresses back-ends as the
//! [`StorageBackend`] trait, mounts back-ends (not components) at prefixes,
//! and walks [`crate::reflect::Reflect`] instead of RTTI.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::app::App;
use crate::component::{Component, ComponentBase};
use crate::event::Event;
use crate::reflect::{PropKind, Reflect, Value};
use crate::strings::Strings;

/// A key/value tree.  Paths use `/` as separator; the last segment is the
/// value name, the rest is the folder.
pub trait StorageBackend {
    fn read_value(&self, path: &str) -> Option<String>;
    fn write_value(&mut self, path: &str, value: &str);
    fn delete_value(&mut self, path: &str);
    fn delete_subtree(&mut self, path: &str);
    fn value_exists(&self, path: &str) -> bool {
        self.read_value(path).is_some()
    }
    fn path_exists(&self, path: &str) -> bool;
    /// Direct sub-folders of `path`.
    fn folders(&self, path: &str) -> Vec<String>;
    /// Value names directly under `path`.
    fn values(&self, path: &str) -> Vec<String>;
    /// Persist (`Flush`).
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
    /// Re-read from the medium (`Reload`).
    fn reload(&mut self) -> std::io::Result<()> {
        Ok(())
    }
    fn is_read_only(&self) -> bool {
        false
    }
}

fn norm(path: &str) -> String {
    path.split('/')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("/")
}

fn split_key(path: &str) -> (String, String) {
    let p = norm(path);
    match p.rsplit_once('/') {
        Some((folder, key)) => (folder.to_string(), key.to_string()),
        None => (String::new(), p),
    }
}

/// In-memory storage (`AppStorage` with no medium).
#[derive(Debug, Default, Clone)]
pub struct MemoryStorage {
    map: BTreeMap<String, String>,
}

impl MemoryStorage {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn entries(&self) -> impl Iterator<Item = (&String, &String)> {
        self.map.iter()
    }
    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

impl StorageBackend for MemoryStorage {
    fn read_value(&self, path: &str) -> Option<String> {
        self.map.get(&norm(path)).cloned()
    }
    fn write_value(&mut self, path: &str, value: &str) {
        self.map.insert(norm(path), value.to_string());
    }
    fn delete_value(&mut self, path: &str) {
        self.map.remove(&norm(path));
    }
    fn delete_subtree(&mut self, path: &str) {
        let p = norm(path);
        if p.is_empty() {
            self.map.clear();
        } else {
            let prefix = format!("{p}/");
            self.map.retain(|k, _| !k.starts_with(&prefix) && *k != p);
        }
    }
    fn path_exists(&self, path: &str) -> bool {
        let p = norm(path);
        if p.is_empty() {
            return true;
        }
        let prefix = format!("{p}/");
        self.map.keys().any(|k| k.starts_with(&prefix))
    }
    fn folders(&self, path: &str) -> Vec<String> {
        let p = norm(path);
        let prefix = if p.is_empty() {
            String::new()
        } else {
            format!("{p}/")
        };
        let mut out: Vec<String> = Vec::new();
        for k in self.map.keys() {
            if let Some(rest) = k.strip_prefix(&prefix)
                && let Some((folder, _)) = rest.split_once('/')
                && !out.iter().any(|f| f == folder)
            {
                out.push(folder.to_string());
            }
        }
        out
    }
    fn values(&self, path: &str) -> Vec<String> {
        let p = norm(path);
        let prefix = if p.is_empty() {
            String::new()
        } else {
            format!("{p}/")
        };
        self.map
            .keys()
            .filter_map(|k| k.strip_prefix(&prefix))
            .filter(|rest| !rest.contains('/'))
            .map(|s| s.to_string())
            .collect()
    }
}

/// INI-file storage (`TAppIniFileStorage`): the folder path becomes the
/// section, the value name the key.
#[derive(Debug)]
pub struct IniStorage {
    pub file: PathBuf,
    mem: MemoryStorage,
    read_only: bool,
}

impl IniStorage {
    /// Opens (and reads, if present) `file`.
    pub fn open(file: impl Into<PathBuf>) -> std::io::Result<Self> {
        let mut s = IniStorage {
            file: file.into(),
            mem: MemoryStorage::new(),
            read_only: false,
        };
        s.reload()?;
        Ok(s)
    }
    pub fn read_only(mut self, v: bool) -> Self {
        self.read_only = v;
        self
    }
    /// Renders the INI text.
    pub fn to_ini_string(&self) -> String {
        let mut sections: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
        for (k, v) in self.mem.entries() {
            let (folder, key) = split_key(k);
            sections.entry(folder).or_default().push((key, v.clone()));
        }
        let mut out = String::new();
        for (section, entries) in sections {
            if !section.is_empty() || !out.is_empty() {
                out.push_str(&format!("[{section}]\n"));
            }
            for (k, v) in entries {
                out.push_str(&format!(
                    "{}={}\n",
                    ini_escape_key(&k),
                    ini_escape_value(&v)
                ));
            }
        }
        out
    }
    /// Parses INI text.
    pub fn from_ini_string(text: &str) -> MemoryStorage {
        let mut mem = MemoryStorage::new();
        let mut section = String::new();
        for line in text.lines() {
            let l = line.trim();
            if l.is_empty() || l.starts_with(';') || l.starts_with('#') {
                continue;
            }
            if let Some(s) = l.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                section = s.trim().to_string();
                continue;
            }
            // The value is taken as written, not trimmed; a key never
            // contains a raw '=' (see `ini_escape_key`).
            if let Some((k, v)) = line.trim_start().split_once('=') {
                let k = ini_unescape_key(k.trim());
                let path = if section.is_empty() {
                    k
                } else {
                    format!("{section}/{k}")
                };
                mem.write_value(&path, &ini_unescape_value(v));
            }
        }
        mem
    }
}

/// A key as written to an INI file: a backslash, `=`, a line break, and a
/// leading `;`, `#` or `[` (which would make the line a comment or a
/// section) or a blank at either end (which would be lost) are written as
/// `\xHH`.
fn ini_escape_key(k: &str) -> String {
    let n = k.chars().count();
    let mut out = String::new();
    for (i, c) in k.chars().enumerate() {
        let edge = (i == 0 && matches!(c, ';' | '#' | '['))
            || ((i == 0 || i + 1 == n) && c.is_whitespace());
        if edge || matches!(c, '\\' | '=' | '\n' | '\r') {
            out.push_str(&format!("\\x{:02X}", c as u32));
        } else {
            out.push(c);
        }
    }
    out
}

/// Reverses [`ini_escape_key`]; any other backslash is kept.
fn ini_unescape_key(k: &str) -> String {
    let mut out = String::new();
    let mut rest = k;
    while let Some(i) = rest.find("\\x") {
        out.push_str(&rest[..i]);
        match rest
            .get(i + 2..i + 4)
            .and_then(|h| u32::from_str_radix(h, 16).ok())
            .and_then(char::from_u32)
        {
            Some(c) => {
                out.push(c);
                rest = &rest[i + 4..];
            }
            None => {
                out.push('\\');
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// A value as written to an INI file.  A plain value is written as it is;
/// one with a backslash, a line break, a leading quote or blanks at either
/// end is quoted, with `\\`, `\n`, `\r` and `\"` escapes.
fn ini_escape_value(v: &str) -> String {
    let needs = v.contains(['\\', '\n', '\r'])
        || v.starts_with('"')
        || v.starts_with(char::is_whitespace)
        || v.ends_with(char::is_whitespace);
    if !needs {
        return v.to_string();
    }
    let mut out = String::from('"');
    for c in v.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '"' => out.push_str("\\\""),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Reverses [`ini_escape_value`].  An unquoted value (also any value in a
/// file written before values were quoted) is returned as written,
/// backslashes and all.
fn ini_unescape_value(v: &str) -> String {
    let t = v.trim();
    match t.strip_prefix('"').and_then(|t| t.strip_suffix('"')) {
        Some(inner) if t.len() >= 2 => unescape_backslashes(inner),
        _ => v.to_string(),
    }
}

/// Resolves `\\`, `\n`, `\r` and `\"`; an unknown escape is kept as written.
fn unescape_backslashes(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let esc = match chars.peek() {
            Some('\\') => '\\',
            Some('n') => '\n',
            Some('r') => '\r',
            Some('"') => '"',
            _ => {
                out.push('\\');
                continue;
            }
        };
        out.push(esc);
        chars.next();
    }
    out
}

impl StorageBackend for IniStorage {
    fn read_value(&self, path: &str) -> Option<String> {
        self.mem.read_value(path)
    }
    fn write_value(&mut self, path: &str, value: &str) {
        self.mem.write_value(path, value);
    }
    fn delete_value(&mut self, path: &str) {
        self.mem.delete_value(path);
    }
    fn delete_subtree(&mut self, path: &str) {
        self.mem.delete_subtree(path);
    }
    fn path_exists(&self, path: &str) -> bool {
        self.mem.path_exists(path)
    }
    fn folders(&self, path: &str) -> Vec<String> {
        self.mem.folders(path)
    }
    fn values(&self, path: &str) -> Vec<String> {
        self.mem.values(path)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        if self.read_only {
            return Ok(());
        }
        crate::fsutil::write_atomic(&self.file, self.to_ini_string().as_bytes())
    }
    fn reload(&mut self) -> std::io::Result<()> {
        match std::fs::read_to_string(&self.file) {
            Ok(text) => {
                self.mem = Self::from_ini_string(&text);
                Ok(())
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        }
    }
    fn is_read_only(&self) -> bool {
        self.read_only
    }
}

/// `TAppStorageOptions`.
#[derive(Clone, Debug)]
pub struct StorageOptions {
    pub boolean_as_string: bool,
    pub boolean_true: String,
    pub boolean_false: String,
    pub default_if_read_convert_error: bool,
    pub store_string_list_as_single_string: bool,
}

impl Default for StorageOptions {
    fn default() -> Self {
        StorageOptions {
            boolean_as_string: true,
            boolean_true: "TRUE".into(),
            boolean_false: "FALSE".into(),
            default_if_read_convert_error: true,
            store_string_list_as_single_string: false,
        }
    }
}

/// Implemented by objects that know how to persist themselves
/// (`IAppStorageHandler`).
pub trait AppStorageHandler {
    fn read_from_app_storage(&mut self, storage: &AppStorage, base_path: &str);
    fn write_to_app_storage(&self, storage: &mut AppStorage, base_path: &str);
}

#[derive(Clone, Debug)]
pub struct StorageErrorArgs {
    pub message: String,
}

/// `AppStorage` as a component.
pub struct AppStorage {
    pub(crate) base: ComponentBase,
    backend: Box<dyn StorageBackend>,
    mounts: Vec<(String, Box<dyn StorageBackend>)>,
    pub(crate) root: String,
    pub(crate) auto_flush: bool,
    pub(crate) read_only: bool,
    pub(crate) options: StorageOptions,
    update_count: u32,
    pub on_error: Event<StorageErrorArgs>,
}

impl std::fmt::Debug for AppStorage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "AppStorage(root={:?}, mounts={})",
            self.root,
            self.mounts.len()
        )
    }
}

impl Default for AppStorage {
    fn default() -> Self {
        AppStorage {
            base: ComponentBase::default(),
            backend: Box::new(MemoryStorage::new()),
            mounts: Vec::new(),
            root: String::new(),
            auto_flush: false,
            read_only: false,
            options: StorageOptions::default(),
            update_count: 0,
            on_error: Event::new(),
        }
    }
}

impl AppStorage {
    pub fn with_backend(backend: Box<dyn StorageBackend>) -> Self {
        AppStorage {
            backend,
            ..Default::default()
        }
    }
    pub fn set_backend(&mut self, backend: Box<dyn StorageBackend>) {
        self.backend = backend;
    }
    pub fn backend(&self) -> &dyn StorageBackend {
        self.backend.as_ref()
    }
    crate::property! {
        /// `Root`: path prefix prepended to every relative storage path.
        root, set_root: String;
        /// `AutoFlush`: write changes to the back-end after every write.
        auto_flush, set_auto_flush: bool;
        /// `ReadOnly`: ignore all writes.
        read_only, set_read_only: bool;
    }
    /// `StorageOptions`: value conversion options (booleans, string lists).
    pub fn options(&self) -> &StorageOptions {
        &self.options
    }
    /// `StorageOptions`: mutable access to the value conversion options.
    pub fn options_mut(&mut self) -> &mut StorageOptions {
        &mut self.options
    }
    /// `StorageOptions`: replaces the value conversion options.
    pub fn set_options(&mut self, options: StorageOptions) {
        self.options = options;
    }
    /// Mounts another back-end at `prefix` (`SubStorages`).
    pub fn mount(&mut self, prefix: &str, backend: Box<dyn StorageBackend>) {
        self.mounts.push((norm(prefix), backend));
        self.mounts.sort_by_key(|m| std::cmp::Reverse(m.0.len()));
    }

    /// `ConcatPaths`.
    pub fn concat_paths(parts: &[&str]) -> String {
        norm(&parts.join("/"))
    }

    fn resolve(&self, path: &str) -> (usize, String) {
        let full = norm(&format!("{}/{}", self.root, path));
        for (i, (prefix, _)) in self.mounts.iter().enumerate() {
            if full == *prefix || full.starts_with(&format!("{prefix}/")) {
                return (i, full[prefix.len()..].trim_start_matches('/').to_string());
            }
        }
        (usize::MAX, full)
    }
    fn be(&self, i: usize) -> &dyn StorageBackend {
        if i == usize::MAX {
            self.backend.as_ref()
        } else {
            self.mounts[i].1.as_ref()
        }
    }
    fn be_mut(&mut self, i: usize) -> &mut dyn StorageBackend {
        if i == usize::MAX {
            self.backend.as_mut()
        } else {
            self.mounts[i].1.as_mut()
        }
    }
    fn after_write(&mut self) {
        if self.auto_flush && self.update_count == 0 {
            let _ = self.flush();
        }
    }

    // ---- raw access -------------------------------------------------------

    pub fn value_stored(&self, path: &str) -> bool {
        let (i, p) = self.resolve(path);
        self.be(i).value_exists(&p)
    }
    pub fn path_exists(&self, path: &str) -> bool {
        let (i, p) = self.resolve(path);
        self.be(i).path_exists(&p)
    }
    pub fn delete_value(&mut self, path: &str) {
        if self.read_only {
            return;
        }
        let (i, p) = self.resolve(path);
        self.be_mut(i).delete_value(&p);
        self.after_write();
    }
    pub fn delete_sub_tree(&mut self, path: &str) {
        if self.read_only {
            return;
        }
        let (i, p) = self.resolve(path);
        self.be_mut(i).delete_subtree(&p);
        self.after_write();
    }
    pub fn folders(&self, path: &str) -> Vec<String> {
        let (i, p) = self.resolve(path);
        self.be(i).folders(&p)
    }
    pub fn values(&self, path: &str) -> Vec<String> {
        let (i, p) = self.resolve(path);
        self.be(i).values(&p)
    }

    // ---- typed access -----------------------------------------------------

    pub fn read_string(&self, path: &str, default: &str) -> String {
        let (i, p) = self.resolve(path);
        self.be(i)
            .read_value(&p)
            .unwrap_or_else(|| default.to_string())
    }
    pub fn write_string(&mut self, path: &str, value: &str) {
        if self.read_only {
            return;
        }
        let (i, p) = self.resolve(path);
        self.be_mut(i).write_value(&p, value);
        self.after_write();
    }
    pub fn read_integer(&self, path: &str, default: i64) -> i64 {
        let (i, p) = self.resolve(path);
        match self.be(i).read_value(&p) {
            Some(s) => s.trim().parse().unwrap_or(default),
            None => default,
        }
    }
    pub fn write_integer(&mut self, path: &str, value: i64) {
        self.write_string(path, &value.to_string());
    }
    pub fn read_float(&self, path: &str, default: f64) -> f64 {
        let (i, p) = self.resolve(path);
        match self.be(i).read_value(&p) {
            Some(s) => s.trim().parse().unwrap_or(default),
            None => default,
        }
    }
    pub fn write_float(&mut self, path: &str, value: f64) {
        self.write_string(path, &value.to_string());
    }
    pub fn read_boolean(&self, path: &str, default: bool) -> bool {
        let (i, p) = self.resolve(path);
        match self.be(i).read_value(&p) {
            Some(s) => {
                let s = s.trim();
                if s.eq_ignore_ascii_case(&self.options.boolean_true)
                    || s == "1"
                    || s.eq_ignore_ascii_case("true")
                {
                    true
                } else if s.eq_ignore_ascii_case(&self.options.boolean_false)
                    || s == "0"
                    || s.eq_ignore_ascii_case("false")
                {
                    false
                } else {
                    default
                }
            }
            None => default,
        }
    }
    pub fn write_boolean(&mut self, path: &str, value: bool) {
        let s = if self.options.boolean_as_string {
            if value {
                self.options.boolean_true.clone()
            } else {
                self.options.boolean_false.clone()
            }
        } else if value {
            "1".into()
        } else {
            "0".into()
        };
        self.write_string(path, &s);
    }
    /// `ReadStringList`: items are stored as `path/Count` and `path/ItemN`.
    pub fn read_string_list(&self, path: &str, list: &mut Strings, clear_first: bool) -> usize {
        if clear_first {
            list.clear();
        }
        if self.options.store_string_list_as_single_string {
            let s = self.read_string(path, "");
            if !s.is_empty() {
                // Items are joined by `\n`; a backslash in an item is `\\`.
                // (Any other backslash, as in older files, is kept.)
                let mut item = String::new();
                let mut chars = s.chars().peekable();
                while let Some(c) = chars.next() {
                    match (c, chars.peek()) {
                        ('\\', Some('\\')) => {
                            item.push('\\');
                            chars.next();
                        }
                        ('\\', Some('n')) => {
                            list.add(std::mem::take(&mut item));
                            chars.next();
                        }
                        (c, _) => item.push(c),
                    }
                }
                list.add(item);
            }
            return list.count();
        }
        let n = self.read_integer(&format!("{path}/Count"), 0).max(0) as usize;
        for i in 0..n {
            list.add(self.read_string(&format!("{path}/Item{i}"), ""));
        }
        n
    }
    pub fn write_string_list(&mut self, path: &str, list: &Strings) {
        if self.options.store_string_list_as_single_string {
            let items: Vec<String> = list.iter().map(|s| s.replace('\\', "\\\\")).collect();
            self.write_string(path, &items.join("\\n"));
            return;
        }
        self.delete_sub_tree(path);
        self.write_integer(&format!("{path}/Count"), list.count() as i64);
        for (i, s) in list.iter().enumerate() {
            self.write_string(&format!("{path}/Item{i}"), s);
        }
    }

    /// Reads a reflected value, converting from the stored text according
    /// to the property kind.
    pub fn read_value(&self, path: &str, kind: PropKind, default: Value) -> Value {
        if !self.value_stored(path) && !(kind == PropKind::Strings && self.path_exists(path)) {
            return default;
        }
        let text = self.read_string(path, "");
        let parsed = match kind {
            PropKind::Bool => Some(Value::Bool(self.read_boolean(path, false))),
            PropKind::Int => text.trim().parse::<i64>().ok().map(Value::Int),
            PropKind::Float => text.trim().parse::<f64>().ok().map(Value::Float),
            PropKind::Str | PropKind::ShortCut => Some(Value::Str(text.clone())),
            PropKind::Ident => Some(Value::Ident(text.clone())),
            PropKind::Set => Some(Value::Str(text.clone())),
            PropKind::Color => crate::types::Color::from_rfm(&text).map(Value::Color),
            PropKind::Strings => {
                let mut l = Strings::new();
                self.read_string_list(path, &mut l, true);
                Some(Value::List(l.to_vec()))
            }
            _ => None,
        };
        match parsed {
            Some(v) => v,
            None if self.options.default_if_read_convert_error => default,
            None => Value::Str(text),
        }
    }
    pub fn write_value(&mut self, path: &str, value: &Value) {
        match value {
            Value::Bool(b) => self.write_boolean(path, *b),
            Value::List(l) => self.write_string_list(path, &Strings::from(l.clone())),
            Value::Nil | Value::Ref(_) | Value::Method(_) | Value::Items(_) => {}
            other => self.write_string(path, &other.to_text()),
        }
    }

    // ---- persistence of reflected objects --------------------------------

    /// `WritePersistent`: stores every stored property of `obj` under
    /// `path`, recursing into sub-objects when `recursive`.
    pub fn write_persistent(&mut self, path: &str, obj: &dyn Reflect, recursive: bool) {
        for p in obj.prop_list() {
            if !p.stored {
                continue;
            }
            let sub = format!("{path}/{}", p.name);
            match p.kind {
                PropKind::Object => {
                    if recursive && let Some(s) = obj.sub_object(p.name) {
                        self.write_persistent(&sub, s, true);
                    }
                }
                PropKind::Event | PropKind::Ref | PropKind::Collection => {}
                _ => {
                    if let Some(v) = obj.get_prop(p.name) {
                        self.write_value(&sub, &v);
                    }
                }
            }
        }
    }
    /// `ReadPersistent`: the inverse of [`AppStorage::write_persistent`].
    pub fn read_persistent(&self, path: &str, obj: &mut dyn Reflect, recursive: bool) {
        for p in obj.prop_list() {
            if !p.stored {
                continue;
            }
            let sub = format!("{path}/{}", p.name);
            match p.kind {
                PropKind::Object => {
                    if recursive && let Some(s) = obj.sub_object_mut(p.name) {
                        self.read_persistent(&sub, s, true);
                    }
                }
                PropKind::Event | PropKind::Ref | PropKind::Collection => {}
                _ => {
                    if self.value_stored(&sub)
                        || (p.kind == PropKind::Strings && self.path_exists(&sub))
                    {
                        let v = self.read_value(&sub, p.kind, Value::Nil);
                        if !v.is_nil() {
                            let _ = obj.set_prop(p.name, v);
                        }
                    }
                }
            }
        }
    }
    /// `WriteProperty`: one property of `obj` (dotted paths allowed).
    pub fn write_property(&mut self, path: &str, obj: &dyn Reflect, prop: &str) {
        if let Some(v) = obj.get_path(prop) {
            self.write_value(path, &v);
        }
    }
    pub fn read_property(&self, path: &str, obj: &mut dyn Reflect, prop: &str) -> bool {
        let leaf = prop.rsplit('.').next().unwrap_or(prop);
        let holder: Option<&dyn Reflect> = match prop.rsplit_once('.') {
            Some((head, _)) => {
                let mut cur: Option<&dyn Reflect> = Some(&*obj);
                for seg in head.split('.') {
                    cur = cur.and_then(|c| c.sub_object(seg));
                }
                cur
            }
            None => Some(&*obj),
        };
        let Some(kind) = holder.and_then(|h| h.prop_info(leaf)).map(|i| i.kind) else {
            return false;
        };
        if !self.value_stored(path) && !(kind == PropKind::Strings && self.path_exists(path)) {
            return false;
        }
        let v = self.read_value(path, kind, Value::Nil);
        if v.is_nil() {
            return false;
        }
        obj.set_path(prop, v).is_ok()
    }

    // ---- life cycle -------------------------------------------------------

    pub fn begin_update(&mut self) {
        self.update_count += 1;
    }
    pub fn end_update(&mut self) {
        if self.update_count > 0 {
            self.update_count -= 1;
            if self.update_count == 0 {
                self.after_write();
            }
        }
    }
    pub fn is_updating(&self) -> bool {
        self.update_count > 0
    }
    pub fn flush(&mut self) -> std::io::Result<()> {
        self.backend.flush()?;
        for (_, m) in &mut self.mounts {
            m.flush()?;
        }
        Ok(())
    }
    pub fn reload(&mut self) -> std::io::Result<()> {
        self.backend.reload()?;
        for (_, m) in &mut self.mounts {
            m.reload()?;
        }
        Ok(())
    }
    pub fn report_error(&mut self, app: &mut App, message: impl Into<String>) {
        let mut args = StorageErrorArgs {
            message: message.into(),
        };
        crate::fire!(self.on_error, app, self, &mut args);
    }
}

crate::impl_component!(AppStorage, class = "AppStorage", base = base);

impl Component for AppStorage {
    fn before_destruction(&mut self, _app: &mut App) {
        let _ = self.flush();
    }
}

crate::published! {
    impl AppStorage {
        @base base;
        #[meta(editor = "folder")] Root: Str (root, set_root);
        AutoFlush: Bool (auto_flush, set_auto_flush);
        ReadOnly: Bool (read_only, set_read_only);
        OnError: Event (on_error);
    }
}

/// The [`AppStorage`] of component `id`: an `AppStorage` or one of the
/// file storages (`IniFileStorage`, `XMLStorage`, `JSONStorage`).  What a
/// `FormStorage`, `MRUManager` or `DSADialog` writes through.
pub fn app_storage(app: &App, id: crate::component::ComponentId) -> Option<&AppStorage> {
    let c = app.get_dyn(id)?;
    if let Some(s) = c.downcast_ref::<AppStorage>() {
        return Some(s);
    }
    #[cfg(feature = "file-storage")]
    {
        c.as_any()
            .downcast_ref::<IniFileStorage>()
            .map(|s| &s.storage)
            .or_else(|| {
                c.as_any()
                    .downcast_ref::<super::xmlstorage::XmlStorage>()
                    .map(|s| &s.storage)
            })
            .or_else(|| {
                c.as_any()
                    .downcast_ref::<super::jsonstorage::JsonStorage>()
                    .map(|s| &s.storage)
            })
    }
    #[cfg(not(feature = "file-storage"))]
    None
}

/// Mutable [`app_storage`].
pub fn app_storage_mut(
    app: &mut App,
    id: crate::component::ComponentId,
) -> Option<&mut AppStorage> {
    let c = app.get_dyn_mut(id)?;
    if c.as_any().is::<AppStorage>() {
        return c.as_any_mut().downcast_mut::<AppStorage>();
    }
    #[cfg(not(feature = "file-storage"))]
    return None;
    #[cfg(feature = "file-storage")]
    if c.as_any().is::<IniFileStorage>() {
        return c
            .as_any_mut()
            .downcast_mut::<IniFileStorage>()
            .map(|s| &mut s.storage);
    }
    #[cfg(feature = "file-storage")]
    if c.as_any().is::<super::xmlstorage::XmlStorage>() {
        return c
            .as_any_mut()
            .downcast_mut::<super::xmlstorage::XmlStorage>()
            .map(|s| &mut s.storage);
    }
    #[cfg(feature = "file-storage")]
    return c
        .as_any_mut()
        .downcast_mut::<super::jsonstorage::JsonStorage>()
        .map(|s| &mut s.storage);
}

// ---- TIniFile ----------------------------------------------------------------------

/// `TIniFile` / `TMemIniFile`: an INI file read and written by section and
/// key.  Changes are written by `update_file` (and when dropped).
#[derive(Debug)]
pub struct IniFile {
    ini: IniStorage,
    dirty: bool,
}

impl IniFile {
    /// Opens `file` (a missing file is an empty one).
    pub fn new(file: impl Into<PathBuf>) -> std::io::Result<Self> {
        Ok(IniFile {
            ini: IniStorage::open(file)?,
            dirty: false,
        })
    }
    /// `FileName`.
    pub fn file_name(&self) -> &std::path::Path {
        &self.ini.file
    }
    /// A section `A/B` is the folder `A/B`, which the INI text writes as
    /// `[A/B]` again.
    fn key(section: &str, ident: &str) -> String {
        format!("{section}/{ident}")
    }
    pub fn read_string(&self, section: &str, ident: &str, default: &str) -> String {
        self.ini
            .read_value(&Self::key(section, ident))
            .unwrap_or_else(|| default.to_string())
    }
    pub fn write_string(&mut self, section: &str, ident: &str, value: &str) {
        self.ini.write_value(&Self::key(section, ident), value);
        self.dirty = true;
    }
    pub fn read_integer(&self, section: &str, ident: &str, default: i64) -> i64 {
        self.read_string(section, ident, "")
            .trim()
            .parse()
            .unwrap_or(default)
    }
    pub fn write_integer(&mut self, section: &str, ident: &str, value: i64) {
        self.write_string(section, ident, &value.to_string());
    }
    pub fn read_float(&self, section: &str, ident: &str, default: f64) -> f64 {
        self.read_string(section, ident, "")
            .trim()
            .parse()
            .unwrap_or(default)
    }
    pub fn write_float(&mut self, section: &str, ident: &str, value: f64) {
        self.write_string(section, ident, &value.to_string());
    }
    /// `ReadBool`: `1`/`0` (and `true`/`false`).
    pub fn read_bool(&self, section: &str, ident: &str, default: bool) -> bool {
        match self
            .read_string(section, ident, "")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "1" | "true" | "yes" => true,
            "0" | "false" | "no" => false,
            _ => default,
        }
    }
    pub fn write_bool(&mut self, section: &str, ident: &str, value: bool) {
        self.write_string(section, ident, if value { "1" } else { "0" });
    }
    pub fn section_exists(&self, section: &str) -> bool {
        !self.read_section(section).is_empty()
    }
    pub fn value_exists(&self, section: &str, ident: &str) -> bool {
        self.ini.read_value(&Self::key(section, ident)).is_some()
    }
    /// `ReadSection`: the keys of `section`.
    pub fn read_section(&self, section: &str) -> Vec<String> {
        let prefix = format!("{}/", norm(section));
        let prefix = if prefix == "/" { String::new() } else { prefix };
        self.ini
            .mem
            .entries()
            .filter_map(|(k, _)| k.strip_prefix(&prefix))
            .filter(|k| !k.contains('/'))
            .map(str::to_string)
            .collect()
    }
    /// `ReadSectionValues`: `key=value` lines of `section`.
    pub fn read_section_values(&self, section: &str) -> Vec<String> {
        self.read_section(section)
            .into_iter()
            .map(|k| {
                let v = self.read_string(section, &k, "");
                format!("{k}={v}")
            })
            .collect()
    }
    /// `ReadSections`: every section name.
    pub fn read_sections(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for (k, _) in self.ini.mem.entries() {
            let s = k.rsplit_once('/').map_or("", |(s, _)| s).to_string();
            if !out.contains(&s) {
                out.push(s);
            }
        }
        out
    }
    pub fn erase_section(&mut self, section: &str) {
        for k in self.read_section(section) {
            self.delete_key(section, &k);
        }
    }
    pub fn delete_key(&mut self, section: &str, ident: &str) {
        self.ini.delete_value(&Self::key(section, ident));
        self.dirty = true;
    }
    /// `UpdateFile`: writes the changes.
    pub fn update_file(&mut self) -> std::io::Result<()> {
        self.dirty = false;
        self.ini.flush()
    }
}

impl Drop for IniFile {
    fn drop(&mut self) {
        if self.dirty {
            let _ = self.ini.flush();
        }
    }
}

// ---- configuration folders -----------------------------------------------------------

/// The program's name: the executable's file name without extension.
pub fn application_name() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "ccl".into())
}

/// `GetAppConfigDir(Global)`: the folder for the program's settings
/// (`%APPDATA%\App`, `~/.config/App`; global: `%PROGRAMDATA%\App`,
/// `/etc/App`).  Not created.
pub fn get_app_config_dir(global: bool) -> PathBuf {
    let name = application_name();
    #[cfg(windows)]
    {
        let var = if global { "PROGRAMDATA" } else { "APPDATA" };
        let base = std::env::var_os(var)
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        base.join(name)
    }
    #[cfg(not(windows))]
    {
        if global {
            return PathBuf::from("/etc").join(name);
        }
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(std::env::temp_dir);
        base.join(name)
    }
}

/// `GetAppConfigFile(Global, SubDir)`: `App.cfg` in the configuration
/// folder (`sub_dir`) or beside it.
pub fn get_app_config_file(global: bool, sub_dir: bool) -> PathBuf {
    let dir = get_app_config_dir(global);
    let file = format!("{}.cfg", application_name());
    if sub_dir {
        dir.join(file)
    } else {
        dir.parent()
            .map(|p| p.join(&file))
            .unwrap_or_else(|| PathBuf::from(file))
    }
}

crate::ccl_enum! {
    /// Where a file storage's `FileName` is (`Location`).
    #[derive(Default)]
    pub enum FileLocation {
        /// `FileName` as given (relative to the working folder).
        #[default]
        Custom => "flCustom",
        /// In [`get_app_config_dir`].
        UserFolder => "flUserFolder",
        /// Beside the executable.
        ExeFile => "flExeFile",
        /// In the temporary folder.
        Temp => "flTemp",
    }
}

/// The full path of a storage file `name` at `location` (empty name:
/// `App.ext`).
pub fn storage_file_path(location: FileLocation, name: &str, ext: &str) -> PathBuf {
    let name = if name.is_empty() {
        format!("{}.{ext}", application_name())
    } else {
        name.to_string()
    };
    match location {
        FileLocation::Custom => PathBuf::from(name),
        FileLocation::UserFolder => get_app_config_dir(false).join(name),
        FileLocation::ExeFile => std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join(&name)))
            .unwrap_or_else(|| PathBuf::from(name)),
        FileLocation::Temp => std::env::temp_dir().join(name),
    }
}

/// A storage component kept in a file: an [`AppStorage`] (the `storage`
/// field) with `FileName` and `Location`.  The
/// file is read when the form is loaded (or by `open`) and written by
/// `flush` (with `AutoFlush` after every write) and when the component is
/// freed.
#[cfg(feature = "file-storage")]
macro_rules! file_storage_component {
    ($(#[$m:meta])* $ty:ident, $class:literal, $ext:literal, $backend:path) => {
        $(#[$m])*
        #[derive(Debug, Default)]
        pub struct $ty {
            pub storage: $crate::extra::appstorage::AppStorage,
            pub(crate) file_name: String,
            pub(crate) location: $crate::extra::appstorage::FileLocation,
        }

        impl $ty {
            /// `FileName`: the file (empty: `App.ext`), placed by `Location`.
            pub fn file_name(&self) -> &str {
                &self.file_name
            }
            pub fn set_file_name(&mut self, v: impl Into<String>) {
                self.file_name = v.into();
            }
            /// `Location`: where `FileName` is.
            pub fn location(&self) -> $crate::extra::appstorage::FileLocation {
                self.location
            }
            pub fn set_location(&mut self, v: $crate::extra::appstorage::FileLocation) {
                self.location = v;
            }
            /// The file's full path.
            pub fn full_file_name(&self) -> std::path::PathBuf {
                $crate::extra::appstorage::storage_file_path(self.location, &self.file_name, $ext)
            }
            /// Reads the file (a missing one is empty); later writes go
            /// there.  Its folder is created.
            pub fn open(&mut self) -> std::io::Result<()> {
                let path = self.full_file_name();
                if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
                    let _ = std::fs::create_dir_all(dir);
                }
                let backend = <$backend>::open(path)?;
                self.storage.set_backend(Box::new(backend));
                Ok(())
            }
        }

        $crate::impl_component!($ty, class = $class, base = storage.base);

        impl $crate::component::Component for $ty {
            fn loaded(&mut self, app: &mut $crate::app::App) {
                if self.storage.base.is_designing() {
                    return;
                }
                if let Err(e) = self.open() {
                    let msg = format!("{}: {e}", self.full_file_name().display());
                    self.storage.report_error(app, msg);
                }
            }
            fn before_destruction(&mut self, _app: &mut $crate::app::App) {
                let _ = self.storage.flush();
            }
        }

        $crate::published! {
            impl $ty {
                @base storage;
                #[meta(editor = "file")] FileName: Str { get(s) s.file_name.clone(); set(s, v) s.file_name = v; }
                Location: Ident { get(s) s.location; set(s, v) s.location = v; }
            }
        }
    };
}
#[cfg(feature = "file-storage")]
pub(crate) use file_storage_component;

#[cfg(feature = "file-storage")]
file_storage_component! {
    /// `IniFileStorage` (`TJvAppIniFileStorage`): settings in an INI file.
    IniFileStorage, "IniFileStorage", "ini", IniStorage
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Font;

    #[test]
    fn memory_paths() {
        let mut s = AppStorage::default();
        s.write_integer("Form/Left", 10);
        s.write_boolean("Form/Visible", true);
        s.write_string("Form/Sub/Name", "x");
        assert_eq!(s.read_integer("Form/Left", 0), 10);
        assert!(s.read_boolean("Form/Visible", false));
        assert_eq!(s.folders("Form"), vec!["Sub"]);
        assert_eq!(s.values("Form"), vec!["Left", "Visible"]);
        s.delete_sub_tree("Form/Sub");
        assert!(!s.value_stored("Form/Sub/Name"));
    }

    #[test]
    fn persistent_roundtrip() {
        let mut s = AppStorage::default();
        let mut f = Font {
            name: "Mono".into(),
            size: 11,
            ..Default::default()
        };
        f.style.include(crate::types::FontStyle::Bold);
        s.write_persistent("Font", &f, true);
        let mut g = Font::default();
        s.read_persistent("Font", &mut g, true);
        assert_eq!(f, g);
    }

    #[test]
    fn ini_text() {
        let mut m = IniStorage {
            file: PathBuf::from("/nonexistent"),
            mem: MemoryStorage::new(),
            read_only: true,
        };
        m.write_value("Main/Left", "5");
        m.write_value("Main/Caption", "Hello world");
        m.write_value("Top", "1");
        let text = m.to_ini_string();
        let back = IniStorage::from_ini_string(&text);
        assert_eq!(
            back.read_value("Main/Caption").as_deref(),
            Some("Hello world")
        );
        assert_eq!(back.read_value("Top").as_deref(), Some("1"));
    }

    #[test]
    fn a_mounted_backend_takes_its_prefix_and_the_rest_stays_in_the_main_one() {
        let mut s = AppStorage::default();
        s.mount("Users", Box::new(MemoryStorage::new()));
        s.write_string("Users/bob/Name", "Bob");
        s.write_string("App/Name", "CCL");
        assert_eq!(s.read_string("Users/bob/Name", ""), "Bob");
        assert!(s.backend().read_value("Users/bob/Name").is_none());
        assert_eq!(s.backend().read_value("App/Name").as_deref(), Some("CCL"));
    }
}
