//! The Rust frontend: crates and modules from the Cargo layout, and each
//! file's declarations from tree-sitter-rust (the grammar the editor
//! highlights with), so the model needs neither a build nor rust-analyzer
//! and tolerates code that does not compile yet.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use tree_sitter::{Node, Parser};

use super::*;

/// Rust, read with tree-sitter.
#[derive(Clone, Copy, Debug, Default)]
pub struct RustFrontend;

/// A crate of the project: its name in paths, and its folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrateInfo {
    pub name: String,
    pub dir: PathBuf,
    /// `[lib] path` and the `[[bin]] path`s, when the manifest names them.
    pub lib_path: Option<PathBuf>,
    pub bin_paths: Vec<PathBuf>,
}

/// The crates of a project, from its `Cargo.toml` files.
pub fn crates(files: &[PathBuf]) -> Vec<CrateInfo> {
    let mut out = Vec::new();
    for f in files
        .iter()
        .filter(|f| f.file_name().is_some_and(|n| n == "Cargo.toml"))
    {
        let Ok(text) = std::fs::read_to_string(f) else {
            continue;
        };
        let Ok(doc) = text.parse::<toml_edit::DocumentMut>() else {
            continue;
        };
        let Some(package) = doc
            .get("package")
            .and_then(|p| p.get("name"))
            .and_then(|n| n.as_str())
        else {
            continue;
        };
        // A project template's placeholder (`$ID`), not a crate.
        let lib = doc
            .get("lib")
            .and_then(|l| l.get("name"))
            .and_then(|n| n.as_str());
        let name = lib.unwrap_or(package).replace('-', "_");
        if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let dir = f.parent().unwrap_or(Path::new("")).to_path_buf();
        let lib_path = doc
            .get("lib")
            .and_then(|l| l.get("path"))
            .and_then(|n| n.as_str())
            .map(|p| dir.join(p));
        let bin_paths = doc
            .get("bin")
            .and_then(|b| b.as_array_of_tables())
            .map(|t| {
                t.iter()
                    .filter_map(|b| b.get("path").and_then(|p| p.as_str()).map(|p| dir.join(p)))
                    .collect()
            })
            .unwrap_or_default();
        out.push(CrateInfo {
            name,
            dir,
            lib_path,
            bin_paths,
        });
    }
    // The deepest folder first, so a file belongs to its nearest crate.
    out.sort_by(|a, b| {
        b.dir
            .components()
            .count()
            .cmp(&a.dir.components().count())
            .then(a.name.cmp(&b.name))
    });
    out
}

/// The module a file of crate `c` is, by the Cargo layout (`src/a/b.rs`
/// and `src/a/b/mod.rs` are `name::a::b`); `None` outside `src`.
pub fn module_of(c: &CrateInfo, path: &Path, has_lib: bool) -> Option<String> {
    let rel = path.strip_prefix(c.dir.join("src")).ok()?;
    let parts: Vec<String> = rel
        .components()
        .map(|p| p.as_os_str().to_string_lossy().to_string())
        .collect();
    let (last, dirs) = parts.split_last()?;
    let stem = last.strip_suffix(".rs")?;
    let mut segs: Vec<String> = vec![c.name.clone()];
    segs.extend(dirs.iter().cloned());
    match (dirs.is_empty(), stem) {
        (true, "lib") => {}
        (true, "main") if !has_lib => {}
        (_, "mod") => {}
        _ => segs.push(stem.to_string()),
    }
    if segs
        .iter()
        .any(|s| s.is_empty() || s.contains(['.', '-', ' ']))
    {
        return None;
    }
    Some(segs.join("::"))
}

/// A `mod name;` a file declares: where its file is looked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModFile {
    pub name: String,
    /// `#[path = "..."]`.
    pub path_attr: Option<String>,
    /// The inline modules it is declared in (their folders count).
    pub inside: Vec<String>,
}

/// The out-of-line modules `text` declares (`mod a;`), also those nested in
/// inline modules, without `#[cfg(test)]` ones.
pub fn declared_mods(text: &str) -> Vec<ModFile> {
    let mut parser = Parser::new();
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
    mods_in(tree.root_node(), text, &mut Vec::new(), &mut out);
    out
}

fn mods_in(list: Node, src: &str, inside: &mut Vec<String>, out: &mut Vec<ModFile>) {
    let mut attrs: Vec<String> = Vec::new();
    let mut cur = list.walk();
    for c in list.named_children(&mut cur) {
        match c.kind() {
            "attribute_item" => {
                attrs.push(squash(
                    src[c.start_byte()..c.end_byte()]
                        .trim_start_matches("#[")
                        .trim_end_matches(']'),
                ));
                continue;
            }
            "line_comment" | "block_comment" => continue,
            "mod_item" if !is_cfg_test(&attrs) => {
                let Some(name) = c
                    .child_by_field_name("name")
                    .map(|n| src[n.start_byte()..n.end_byte()].to_string())
                else {
                    continue;
                };
                let path_attr = attrs.iter().find_map(|a| {
                    let rest = a
                        .strip_prefix("path")?
                        .trim_start()
                        .strip_prefix('=')?
                        .trim();
                    Some(rest.trim_matches('"').to_string())
                });
                match c.child_by_field_name("body") {
                    Some(b) => {
                        inside.push(path_attr.unwrap_or(name));
                        mods_in(b, src, inside, out);
                        inside.pop();
                    }
                    None => out.push(ModFile {
                        name,
                        path_attr,
                        inside: inside.clone(),
                    }),
                }
            }
            _ => {}
        }
        attrs.clear();
    }
}

type ModCache =
    std::sync::Mutex<HashMap<PathBuf, (Option<std::time::SystemTime>, u64, Vec<ModFile>)>>;

/// [`declared_mods`] of a file, remembered while the file does not change
/// (the model asks again at every refresh).
fn declared_mods_of(path: &Path) -> Vec<ModFile> {
    static CACHE: std::sync::OnceLock<ModCache> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let meta = std::fs::metadata(path).ok();
    let key = (
        meta.as_ref().and_then(|m| m.modified().ok()),
        meta.as_ref().map_or(0, |m| m.len()),
    );
    if let Some((t, l, v)) = cache.lock().ok().and_then(|c| c.get(path).cloned())
        && (t, l) == key
    {
        return v;
    }
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    let v = declared_mods(&String::from_utf8_lossy(&bytes));
    if let Ok(mut c) = cache.lock() {
        c.insert(path.to_path_buf(), (key.0, key.1, v.clone()));
    }
    v
}

/// `p` with `.` and `..` resolved (no file system access).
fn lexical(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            c => out.push(c.as_os_str()),
        }
    }
    out
}

fn path_key(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    if cfg!(windows) { s.to_lowercase() } else { s }
}

/// What [`walk_mods`] reads and fills.
struct ModWalk<'a> {
    known: &'a HashMap<String, PathBuf>,
    crate_name: &'a str,
    out: &'a mut Vec<SourceFile>,
    seen: &'a mut HashSet<String>,
}

/// Follows the `mod` declarations from a crate's root file, giving each
/// file the module the compiler would: `#[path]`, `mod.rs` and `name.rs`
/// layouts, modules nested in inline ones.
fn walk_mods(file: &Path, module: &str, dir_owner: bool, w: &mut ModWalk) {
    if !w.seen.insert(path_key(file)) {
        return;
    }
    w.out.push(SourceFile {
        path: file.to_path_buf(),
        crate_name: w.crate_name.to_string(),
        module: module.to_string(),
    });
    let parent = file.parent().unwrap_or(Path::new(""));
    let stem = file
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    // Where `mod x;` of this file looks: beside a root or `mod.rs`, else in a folder of the file's name.
    let base = if dir_owner {
        parent.to_path_buf()
    } else {
        parent.join(&stem)
    };
    for m in declared_mods_of(file) {
        let mut dir = base.clone();
        for seg in &m.inside {
            dir.push(seg);
        }
        let candidates: Vec<(PathBuf, bool)> = match &m.path_attr {
            Some(p) if m.inside.is_empty() => vec![(parent.join(p), true)],
            Some(p) => vec![(dir.join(p), true)],
            None => vec![
                (dir.join(format!("{}.rs", m.name)), false),
                (dir.join(&m.name).join("mod.rs"), true),
            ],
        };
        let child_module = format!(
            "{module}::{}{}",
            m.inside
                .iter()
                .map(|s| format!("{s}::"))
                .collect::<String>(),
            m.name
        );
        for (c, owner) in candidates {
            if let Some(real) = w.known.get(&path_key(&lexical(&c))).cloned() {
                walk_mods(&real, &child_module, owner, w);
                break;
            }
        }
    }
}

impl Frontend for RustFrontend {
    fn language(&self) -> &'static str {
        "Rust"
    }

    fn source_files(&self, root: &Path, files: &[PathBuf]) -> Vec<SourceFile> {
        let crates = crates(files);
        // The project's Rust files: not build output, vendored or generated code.
        let rs: Vec<&PathBuf> = files
            .iter()
            .filter(|f| {
                f.extension().is_some_and(|e| e == "rs") && !symbols::is_noise_path(root, f, &[])
            })
            .collect();
        let known: HashMap<String, PathBuf> =
            rs.iter().map(|f| (path_key(f), (*f).clone())).collect();
        let mut out: Vec<SourceFile> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        // Each crate's modules by its `mod` declarations (so `#[path]` files and
        // files of other layouts are in, with the right module)...
        for c in &crates {
            let src = c.dir.join("src");
            let has_lib =
                c.lib_path.is_some() || known.contains_key(&path_key(&src.join("lib.rs")));
            let mut roots: Vec<(PathBuf, String)> = Vec::new();
            let lib = c.lib_path.clone().unwrap_or_else(|| src.join("lib.rs"));
            if known.contains_key(&path_key(&lib)) {
                roots.push((lib, c.name.clone()));
            }
            let main = src.join("main.rs");
            if known.contains_key(&path_key(&main)) {
                roots.push((
                    main,
                    if has_lib {
                        format!("{}::main", c.name)
                    } else {
                        c.name.clone()
                    },
                ));
            }
            for b in &c.bin_paths {
                if known.contains_key(&path_key(b)) {
                    let stem = b
                        .file_stem()
                        .map(|s| s.to_string_lossy().replace('-', "_"))
                        .unwrap_or_default();
                    roots.push((b.clone(), format!("{}::bin::{stem}", c.name)));
                }
            }
            // `src/bin/*` are programs of the crate; `examples/*` are its sample programs.
            for f in &rs {
                for (dir, tag) in [
                    (src.join("bin"), "bin"),
                    (c.dir.join("examples"), "examples"),
                ] {
                    let Ok(rel) = f.strip_prefix(&dir) else {
                        continue;
                    };
                    let parts: Vec<_> = rel.components().collect();
                    let stem = f
                        .file_stem()
                        .map(|s| s.to_string_lossy().replace('-', "_"))
                        .unwrap_or_default();
                    match parts.len() {
                        1 => roots.push(((*f).clone(), format!("{}::{tag}::{stem}", c.name))),
                        2 if f.file_name().is_some_and(|n| n == "main.rs") => {
                            let d = parts[0].as_os_str().to_string_lossy().replace('-', "_");
                            roots.push(((*f).clone(), format!("{}::{tag}::{d}", c.name)));
                        }
                        _ => {}
                    }
                }
            }
            for (file, module) in roots {
                let real = known[&path_key(&file)].clone();
                walk_mods(
                    &real,
                    &module,
                    true,
                    &mut ModWalk {
                        known: &known,
                        crate_name: &c.name,
                        out: &mut out,
                        seen: &mut seen,
                    },
                );
            }
        }
        // ...then the files of `src` no declaration reached (a module being
        // written, or declared by a macro) by the Cargo layout.
        for f in rs {
            if seen.contains(&path_key(f)) {
                continue;
            }
            let Some(c) = crates.iter().find(|c| f.starts_with(c.dir.join("src"))) else {
                continue;
            };
            let has_lib = known.contains_key(&path_key(&c.dir.join("src").join("lib.rs")));
            if let Some(module) = module_of(c, f, has_lib) {
                out.push(SourceFile {
                    path: f.clone(),
                    crate_name: c.name.clone(),
                    module,
                });
            }
        }
        out.sort_by(|a, b| a.path.cmp(&b.path));
        out
    }

    fn parse(&self, file: &SourceFile, text: &str) -> FileModel {
        parse_rust(file, text)
    }

    fn codegen(&self) -> &dyn CodeGen {
        &edits::RustCodeGen
    }
}

/// A file's declarations.
pub fn parse_rust(file: &SourceFile, text: &str) -> FileModel {
    let mut fm = FileModel {
        path: file.path.clone(),
        crate_name: file.crate_name.clone(),
        module: file.module.clone(),
        ..Default::default()
    };
    let mut parser = Parser::new();
    if parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .is_err()
    {
        return fm;
    }
    let Some(tree) = parser.parse(text, None) else {
        return fm;
    };
    let root = tree.root_node();
    fm.has_errors = root.has_error();
    let env = MacroEnv {
        local: macros::collect_defs(text)
            .into_iter()
            .map(|d| (d.name.clone(), std::sync::Arc::new(d)))
            .collect(),
        path: file.path.clone(),
        krate: std::cell::OnceCell::new(),
        expansions: std::cell::Cell::new(0),
    };
    let mut r = Reader {
        src: text,
        line_starts: line_starts(text),
        env: Some(&env),
        depth: 0,
        remap: None,
    };
    r.items(root, &file.module, &mut fm);
    fm
}

/// The macros a file's invocations can be expanded with: the file's own
/// `macro_rules!`, then (read lazily) those of its crate.
struct MacroEnv {
    local: macros::MacroTable,
    path: PathBuf,
    krate: std::cell::OnceCell<std::sync::Arc<macros::MacroTable>>,
    expansions: std::cell::Cell<usize>,
}

impl MacroEnv {
    fn find(&self, name: &str) -> Option<std::sync::Arc<macros::MacroDef>> {
        if let Some(d) = self.local.get(name) {
            return Some(d.clone());
        }
        // Wrappers of other crates are never defined in this one.
        if matches!(
            name,
            "thread_local" | "lazy_static" | "bitflags" | "cfg_if" | "include" | "compile_error"
        ) {
            return None;
        }
        self.krate
            .get_or_init(|| macros::crate_macros(&self.path))
            .get(name)
            .cloned()
    }
}

/// Parses `text` as a file of module `module` (for tests and edits).
pub fn parse_text(module: &str, text: &str) -> FileModel {
    let krate = module.split("::").next().unwrap_or(module).to_string();
    parse_rust(
        &SourceFile {
            path: PathBuf::from("lib.rs"),
            crate_name: krate,
            module: module.to_string(),
        },
        text,
    )
}

fn line_starts(text: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect()
}

struct Reader<'a> {
    src: &'a str,
    line_starts: Vec<usize>,
    env: Option<&'a MacroEnv>,
    /// How many macro expansions deep this text is.
    depth: usize,
    /// Reading macro-generated text: every span is this one (the
    /// invocation in the real file).
    remap: Option<Span>,
}

/// Collapses runs of white space (a type written over several lines).
fn squash(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.chars() {
        if c.is_whitespace() {
            space = true;
        } else {
            if space
                && !out.is_empty()
                && !matches!(c, ',' | '>' | ')' | ']')
                && !out.ends_with(['<', '(', '['])
            {
                out.push(' ');
            }
            space = false;
            out.push(c);
        }
    }
    out
}

impl<'a> Reader<'a> {
    fn text(&self, n: Node) -> &'a str {
        &self.src[n.start_byte()..n.end_byte()]
    }

    fn pos(&self, byte: usize) -> Pos {
        let line = match self.line_starts.binary_search(&byte) {
            Ok(i) => i,
            Err(i) => i - 1,
        };
        let start = self.line_starts[line];
        Pos::new(line, self.src[start..byte].chars().count())
    }

    fn span(&self, n: Node) -> Span {
        self.span_bytes(n.start_byte(), n.end_byte())
    }

    fn span_bytes(&self, a: usize, b: usize) -> Span {
        if let Some(s) = self.remap {
            return s;
        }
        Span {
            start: self.pos(a),
            end: self.pos(b),
            start_byte: a,
            end_byte: b,
        }
    }

    fn field_text(&self, n: Node, field: &str) -> Option<String> {
        n.child_by_field_name(field).map(|c| squash(self.text(c)))
    }

    fn vis(&self, n: Node) -> Visibility {
        let mut cur = n.walk();
        let v = n
            .children(&mut cur)
            .find(|c| c.kind() == "visibility_modifier");
        match v.map(|v| squash(self.text(v))) {
            None => Visibility::Private,
            Some(t) if t == "pub" => Visibility::Public,
            Some(t) if t.replace(' ', "") == "pub(crate)" => Visibility::Crate,
            Some(t) => Visibility::Restricted(t),
        }
    }

    fn generics(&self, n: Node) -> Vec<String> {
        let Some(tp) = n.child_by_field_name("type_parameters") else {
            return Vec::new();
        };
        let mut cur = tp.walk();
        tp.named_children(&mut cur)
            .filter(|c| c.kind() != "attribute_item")
            .map(|c| squash(self.text(c)))
            .collect()
    }

    /// The items of a file or module body.
    fn items(&mut self, list: Node, module: &str, fm: &mut FileModel) {
        let mut attrs: Vec<String> = Vec::new();
        let mut doc = String::new();
        let mut cur = list.walk();
        let children: Vec<Node> = list.named_children(&mut cur).collect();
        for c in children {
            match c.kind() {
                "attribute_item" => {
                    let t = self.text(c);
                    attrs.push(squash(t.trim_start_matches("#[").trim_end_matches(']')));
                    continue;
                }
                "line_comment" | "block_comment" => {
                    let t = self.text(c);
                    if let Some(d) = t.strip_prefix("///").filter(|d| !d.starts_with('/')) {
                        if !doc.is_empty() {
                            doc.push('\n');
                        }
                        doc.push_str(d.strip_prefix(' ').unwrap_or(d).trim_end());
                    } else if let Some(d) = t.strip_prefix("/**").filter(|d| !d.starts_with('*')) {
                        doc.push_str(d.trim_end_matches("*/").trim());
                    }
                    continue;
                }
                "struct_item" | "union_item" | "enum_item" | "trait_item" | "type_item" => {
                    if !is_cfg_test(&attrs)
                        && let Some(t) = self.type_decl(c, module, &attrs, &doc)
                    {
                        fm.types.push(t);
                    }
                }
                "impl_item" => {
                    if !is_cfg_test(&attrs) {
                        let i = self.impl_decl(c, module);
                        self.collect_paths(c, module, fm);
                        fm.impls.push(i);
                    }
                }
                "function_item" => {
                    if !is_cfg_test(&attrs) {
                        let m = self.method(c, &doc);
                        self.collect_paths(c, module, fm);
                        fm.functions.push((module.to_string(), m));
                    }
                }
                "use_declaration" => {
                    let mut paths = Vec::new();
                    if let Some(arg) = c.child_by_field_name("argument") {
                        self.use_tree(arg, &[], &mut paths);
                    }
                    fm.uses.push(UseDecl {
                        module: module.to_string(),
                        paths,
                        vis: self.vis(c),
                        span: self.span(c),
                    });
                }
                "mod_item" => {
                    let name = self.field_text(c, "name").unwrap_or_default();
                    let path = format!("{module}::{name}");
                    let body = c.child_by_field_name("body");
                    if !is_cfg_test(&attrs) && !name.is_empty() {
                        fm.mods.push(ModDecl {
                            path: path.clone(),
                            name,
                            vis: self.vis(c),
                            inline: body.is_some(),
                            span: self.span(c),
                        });
                        if let Some(b) = body {
                            self.items(b, &path, fm);
                        }
                    }
                }
                "const_item" | "static_item" => self.collect_paths(c, module, fm),
                "macro_invocation" if !is_cfg_test(&attrs) => self.macro_items(c, module, fm),
                "expression_statement" if !is_cfg_test(&attrs) && c.named_child_count() == 1 => {
                    if let Some(m) = c.named_child(0).filter(|m| m.kind() == "macro_invocation") {
                        self.macro_items(m, module, fm);
                    }
                }
                _ => {}
            }
            attrs.clear();
            doc.clear();
        }
    }

    /// The items an item-level macro invocation stands for: the project's
    /// own `macro_rules!` macros are expanded, other macros that wrap
    /// items (`bitflags!`, `cfg_if!`) are read through; the result is
    /// parsed as Rust items whose spans are the invocation's.
    fn macro_items(&mut self, c: Node, module: &str, fm: &mut FileModel) {
        use macros::{Token, Tt};
        let Some(env) = self.env else { return };
        if self.depth >= macros::MAX_DEPTH || env.expansions.get() >= macros::MAX_EXPANSIONS {
            return;
        }
        let Some(name_node) = c.child_by_field_name("macro") else {
            return;
        };
        let name = self
            .text(name_node)
            .rsplit("::")
            .next()
            .unwrap_or("")
            .trim();
        if name.is_empty() || name == "macro_rules" {
            return;
        }
        let mut cur = c.walk();
        let Some(tree_node) = c
            .named_children(&mut cur)
            .find(|n| n.kind() == "token_tree")
        else {
            return;
        };
        let Some(Token {
            tt: Tt::Group(_, args),
            ..
        }) = macros::tokenize(self.text(tree_node)).and_then(|t| t.into_iter().next())
        else {
            return;
        };
        let tokens = match env.find(name) {
            Some(def) => macros::expand(&def, &args),
            None if name == "form" => macros::form_tokens(&args),
            None => macros::wrapper_tokens(name, &args),
        };
        let Some(tokens) = tokens else { return };
        env.expansions.set(env.expansions.get() + 1);
        let text = macros::render(&tokens);
        let mut parser = Parser::new();
        if parser
            .set_language(&tree_sitter_rust::LANGUAGE.into())
            .is_err()
        {
            return;
        }
        let Some(tree) = parser.parse(&text, None) else {
            return;
        };
        let mut sub = Reader {
            src: &text,
            line_starts: line_starts(&text),
            env: self.env,
            depth: self.depth + 1,
            remap: Some(self.span(c)),
        };
        let mut sfm = FileModel::default();
        sub.items(tree.root_node(), module, &mut sfm);
        for mut t in sfm.types {
            t.from_macro = true;
            t.body_span = None;
            if !fm
                .types
                .iter()
                .any(|x| x.name == t.name && x.module == t.module)
            {
                fm.types.push(t);
            }
        }
        for mut i in sfm.impls {
            i.body_span = None;
            fm.impls.push(i);
        }
        fm.uses.extend(sfm.uses);
        fm.functions.extend(sfm.functions);
        fm.mods.extend(sfm.mods);
        fm.path_refs.extend(sfm.path_refs);
    }

    /// Paths written out in code (`crate::a::f`, `super::B::new`): the
    /// outermost scoped paths of `n`.
    fn collect_paths(&self, n: Node, module: &str, fm: &mut FileModel) {
        let mut stack = vec![n];
        let mut seen: Vec<Vec<String>> = Vec::new();
        while let Some(x) = stack.pop() {
            match x.kind() {
                "scoped_identifier" | "scoped_type_identifier" => {
                    let segs: Vec<String> = squash(self.text(x))
                        .split("::")
                        .map(|s| s.split('<').next().unwrap_or(s).trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    if segs.len() > 1 && !seen.contains(&segs) {
                        seen.push(segs);
                    }
                    continue;
                }
                "use_declaration" | "mod_item" | "line_comment" | "block_comment"
                | "string_literal" | "raw_string_literal" => continue,
                _ => {}
            }
            let mut cur = x.walk();
            for c in x.named_children(&mut cur) {
                stack.push(c);
            }
        }
        for s in seen {
            fm.path_refs.push((module.to_string(), s));
        }
    }

    fn use_tree(&self, n: Node, prefix: &[String], out: &mut Vec<UsePath>) {
        let segs_of = |t: &str| -> Vec<String> {
            t.split("::")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        };
        match n.kind() {
            "use_as_clause" => {
                let mut segs = prefix.to_vec();
                if let Some(p) = n.child_by_field_name("path") {
                    segs.extend(segs_of(self.text(p)));
                }
                out.push(UsePath {
                    segments: segs,
                    alias: self.field_text(n, "alias"),
                    glob: false,
                });
            }
            "use_list" => {
                let mut cur = n.walk();
                for c in n.named_children(&mut cur) {
                    self.use_tree(c, prefix, out);
                }
            }
            "scoped_use_list" => {
                let mut p = prefix.to_vec();
                if let Some(path) = n.child_by_field_name("path") {
                    p.extend(segs_of(self.text(path)));
                }
                if let Some(list) = n.child_by_field_name("list") {
                    self.use_tree(list, &p, out);
                }
            }
            "use_wildcard" => {
                let mut segs = prefix.to_vec();
                segs.extend(segs_of(
                    self.text(n).trim_end_matches('*').trim_end_matches("::"),
                ));
                out.push(UsePath {
                    segments: segs,
                    alias: None,
                    glob: true,
                });
            }
            "line_comment" | "block_comment" | "attribute_item" => {}
            _ => {
                let mut segs = prefix.to_vec();
                let own = segs_of(self.text(n));
                // `use a::{self}` names `a`.
                if own.len() == 1 && own[0] == "self" && !segs.is_empty() {
                    out.push(UsePath {
                        segments: segs,
                        alias: None,
                        glob: false,
                    });
                    return;
                }
                segs.extend(own);
                out.push(UsePath {
                    segments: segs,
                    alias: None,
                    glob: false,
                });
            }
        }
    }

    fn fields(&self, body: Node) -> (Vec<Field>, bool) {
        let mut out = Vec::new();
        let mut cur = body.walk();
        if body.kind() == "ordered_field_declaration_list" {
            // `(pub A, B)`: the types are the `type` fields, each perhaps
            // after a visibility.
            let mut vis = Visibility::Private;
            let mut k = 0;
            for c in body.named_children(&mut cur) {
                match c.kind() {
                    "visibility_modifier" => {
                        let t = squash(self.text(c));
                        vis = if t == "pub" {
                            Visibility::Public
                        } else if t.replace(' ', "") == "pub(crate)" {
                            Visibility::Crate
                        } else {
                            Visibility::Restricted(t)
                        };
                    }
                    "attribute_item" | "line_comment" | "block_comment" => {}
                    _ => {
                        out.push(Field {
                            name: k.to_string(),
                            ty: squash(self.text(c)),
                            vis: std::mem::take(&mut vis),
                            span: self.span(c),
                            doc: String::new(),
                        });
                        k += 1;
                    }
                }
            }
            return (out, true);
        }
        let mut doc = String::new();
        for c in body.named_children(&mut cur) {
            match c.kind() {
                "field_declaration" => {
                    out.push(Field {
                        name: self.field_text(c, "name").unwrap_or_default(),
                        ty: self.field_text(c, "type").unwrap_or_default(),
                        vis: self.vis(c),
                        span: self.span(c),
                        doc: std::mem::take(&mut doc),
                    });
                }
                "line_comment" => {
                    if let Some(d) = self.text(c).strip_prefix("///") {
                        if !doc.is_empty() {
                            doc.push('\n');
                        }
                        doc.push_str(d.trim());
                    }
                }
                _ => {}
            }
        }
        (out, false)
    }

    fn type_decl(
        &mut self,
        n: Node,
        module: &str,
        attrs: &[String],
        doc: &str,
    ) -> Option<TypeDecl> {
        let name_node = n.child_by_field_name("name")?;
        let kind = match n.kind() {
            "struct_item" => TypeKind::Struct,
            "union_item" => TypeKind::Union,
            "enum_item" => TypeKind::Enum,
            "trait_item" => TypeKind::Trait,
            _ => TypeKind::Alias,
        };
        let mut derives = Vec::new();
        let mut other = Vec::new();
        for a in attrs {
            if let Some(inner) = a.strip_prefix("derive(").and_then(|x| x.strip_suffix(')')) {
                derives.extend(
                    inner
                        .split(',')
                        .map(|d| d.trim().rsplit("::").next().unwrap_or_default().to_string())
                        .filter(|d| !d.is_empty()),
                );
            } else if !a.starts_with("doc") {
                other.push(a.clone());
            }
        }
        let mut t = TypeDecl {
            name: self.text(name_node).trim_start_matches("r#").to_string(),
            kind: Some(kind),
            vis: self.vis(n),
            module: module.to_string(),
            generics: self.generics(n),
            derives,
            attrs: other,
            doc: doc.to_string(),
            span: self.span(n),
            name_span: self.span(name_node),
            ..Default::default()
        };
        let body = n.child_by_field_name("body");
        t.body_span = body.map(|b| self.span(b));
        match kind {
            TypeKind::Struct | TypeKind::Union => match body {
                Some(b) => {
                    let (f, tuple) = self.fields(b);
                    t.fields = f;
                    t.tuple = tuple;
                }
                None => t.unit = true,
            },
            TypeKind::Enum => {
                if let Some(b) = body {
                    let mut cur = b.walk();
                    let mut vdoc = String::new();
                    for v in b.named_children(&mut cur) {
                        if v.kind() == "line_comment" {
                            if let Some(d) = self.text(v).strip_prefix("///") {
                                if !vdoc.is_empty() {
                                    vdoc.push('\n');
                                }
                                vdoc.push_str(d.trim());
                            }
                            continue;
                        }
                        if v.kind() != "enum_variant" {
                            continue;
                        }
                        let (fields, tuple) = v
                            .child_by_field_name("body")
                            .map(|b| self.fields(b))
                            .unwrap_or_default();
                        t.variants.push(Variant {
                            name: self.field_text(v, "name").unwrap_or_default(),
                            fields,
                            tuple,
                            discriminant: self.field_text(v, "value"),
                            span: self.span(v),
                            doc: std::mem::take(&mut vdoc),
                        });
                    }
                }
            }
            TypeKind::Trait => {
                if let Some(bounds) = n.child_by_field_name("bounds") {
                    let mut cur = bounds.walk();
                    t.supertraits = bounds
                        .named_children(&mut cur)
                        .filter(|c| c.kind() != "lifetime")
                        .map(|c| squash(self.text(c)))
                        .filter(|s| !s.starts_with('?'))
                        .collect();
                }
                if let Some(b) = body {
                    let mut cur = b.walk();
                    let mut mdoc = String::new();
                    for c in b.named_children(&mut cur) {
                        match c.kind() {
                            "function_item" | "function_signature_item" => {
                                let m = self.method(c, &mdoc);
                                t.methods.push(m);
                            }
                            "associated_type" => t
                                .assoc_types
                                .push(self.field_text(c, "name").unwrap_or_default()),
                            // An associated constant: a member of the trait.
                            "const_item" => t.fields.push(Field {
                                name: self.field_text(c, "name").unwrap_or_default(),
                                ty: self.field_text(c, "type").unwrap_or_default(),
                                vis: Visibility::Public,
                                span: self.span(c),
                                doc: "const".into(),
                            }),
                            "line_comment" => {
                                if let Some(d) = self.text(c).strip_prefix("///") {
                                    if !mdoc.is_empty() {
                                        mdoc.push('\n');
                                    }
                                    mdoc.push_str(d.trim());
                                }
                                continue;
                            }
                            _ => {}
                        }
                        mdoc.clear();
                    }
                }
            }
            TypeKind::Alias => t.alias_of = self.field_text(n, "type"),
        }
        Some(t)
    }

    fn method(&self, n: Node, doc: &str) -> Method {
        let name_node = n.child_by_field_name("name");
        let mut m = Method {
            name: name_node
                .map(|x| self.text(x).to_string())
                .unwrap_or_default(),
            vis: self.vis(n),
            generics: self.field_text(n, "type_parameters").unwrap_or_default(),
            ret: self.field_text(n, "return_type"),
            has_body: n.child_by_field_name("body").is_some(),
            span: self.span(n),
            name_span: name_node.map(|x| self.span(x)).unwrap_or_default(),
            doc: doc.to_string(),
            ..Default::default()
        };
        let mut cur = n.walk();
        let mut sig_start = n.start_byte();
        for c in n.children(&mut cur) {
            if c.kind() == "visibility_modifier" {
                continue;
            }
            if c.kind() == "function_modifiers" {
                let t = self.text(c);
                m.is_async = t.contains("async");
                m.is_unsafe = t.contains("unsafe");
                m.is_const = t.contains("const");
            }
            sig_start = c.start_byte();
            break;
        }
        let sig_end = n
            .child_by_field_name("body")
            .map_or(n.end_byte(), |b| b.start_byte());
        m.signature = self.src[sig_start..sig_end]
            .trim()
            .trim_end_matches(';')
            .trim_end()
            .to_string();
        if let Some(params) = n.child_by_field_name("parameters") {
            let mut cur = params.walk();
            for p in params.named_children(&mut cur) {
                match p.kind() {
                    "self_parameter" => m.receiver = Some(squash(self.text(p))),
                    "parameter" => {
                        let pat = self.field_text(p, "pattern").unwrap_or_default();
                        let ty = self.field_text(p, "type").unwrap_or_default();
                        if pat == "self" || pat == "mut self" {
                            m.receiver = Some(format!("{pat}: {ty}"));
                        } else {
                            m.params.push(Param { name: pat, ty });
                        }
                    }
                    "variadic_parameter" => m.params.push(Param {
                        name: "...".into(),
                        ty: String::new(),
                    }),
                    "attribute_item" | "line_comment" | "block_comment" => {}
                    _ => m.params.push(Param {
                        name: "_".into(),
                        ty: squash(self.text(p)),
                    }),
                }
            }
        }
        m
    }

    fn impl_decl(&self, n: Node, module: &str) -> ImplDecl {
        let self_ty = self.field_text(n, "type").unwrap_or_default();
        let trait_ty = self.field_text(n, "trait");
        let negative = {
            let mut cur = n.walk();
            n.children(&mut cur).any(|c| c.kind() == "!")
        };
        let mut i = ImplDecl {
            self_name: typeref::base_path(&self_ty),
            trait_path: trait_ty.as_deref().map(typeref::base_path),
            self_ty,
            trait_ty,
            module: module.to_string(),
            generics: self.field_text(n, "type_parameters").unwrap_or_default(),
            negative,
            span: self.span(n),
            ..Default::default()
        };
        if let Some(b) = n.child_by_field_name("body") {
            i.body_span = Some(self.span(b));
            let mut cur = b.walk();
            let mut doc = String::new();
            let mut attrs: Vec<String> = Vec::new();
            for c in b.named_children(&mut cur) {
                match c.kind() {
                    "attribute_item" => {
                        let t = self.text(c);
                        attrs.push(squash(t.trim_start_matches("#[").trim_end_matches(']')));
                        continue;
                    }
                    "function_item" if is_cfg_test(&attrs) => {}
                    "function_item" => i.methods.push(self.method(c, &doc)),
                    "type_item" => i.assoc_types.push((
                        self.field_text(c, "name").unwrap_or_default(),
                        self.field_text(c, "type").unwrap_or_default(),
                    )),
                    "line_comment" => {
                        if let Some(d) = self.text(c).strip_prefix("///") {
                            if !doc.is_empty() {
                                doc.push('\n');
                            }
                            doc.push_str(d.trim());
                        }
                        continue;
                    }
                    _ => {}
                }
                doc.clear();
                attrs.clear();
            }
        }
        i
    }
}

fn is_cfg_test(attrs: &[String]) -> bool {
    attrs.iter().any(|a| {
        let a = a.replace(' ', "");
        a == "cfg(test)" || a.starts_with("cfg(all(test,") || a == "cfg(all(test))"
    })
}
