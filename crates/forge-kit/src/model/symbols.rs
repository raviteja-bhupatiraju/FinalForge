//! The shared layer of every frontend but Rust's: finding a project's
//! source files (its own, never build output or vendored code), turning
//! what a language-specific extraction found (classes, interfaces,
//! structs, enums with their members, bases and imports) into a
//! [`FileModel`], and normalizing the types written in fields so the
//! model's relation analysis (composition, aggregation, association) sees
//! them as it sees Rust's.
//!
//! A language supplies only an extraction: a function over its
//! tree-sitter tree (the grammars the code editor highlights with) or over
//! its text (Craw and OCaml, which have no grammar built in).  See
//! [`super::langs`] for the extractions.

use std::path::{Path, PathBuf};

use tree_sitter::{Node, Parser};

use super::*;

/// Folders that never hold a project's own sources: build output, package
/// caches, vendored copies, tool state.
pub const NOISE_DIRS: &[&str] = &[
    "target",
    ".git",
    ".hg",
    ".svn",
    "node_modules",
    "vendor",
    "third_party",
    "third-party",
    "thirdparty",
    "dist",
    "__pycache__",
    "venv",
    ".venv",
    "site-packages",
    ".tox",
    ".mypy_cache",
    ".cargo",
    ".idea",
    ".vscode",
    ".forge",
    "zig-cache",
    "zig-out",
    ".zig-cache",
    "nimcache",
    "dist-newstyle",
    ".stack-work",
    "_build",
    "_opam",
    ".bundle",
    "bower_components",
    "cmake-build-debug",
    "cmake-build-release",
];

/// Whether `path` lies in a folder below `root` that is not the project's
/// own code (`extra`: more such folder names for one language).
pub fn is_noise_path(root: &Path, path: &Path, extra: &[&str]) -> bool {
    let rel = path.strip_prefix(root).unwrap_or(path);
    let Some(dirs) = rel.parent() else {
        return false;
    };
    dirs.components().any(|c| {
        let n = c.as_os_str().to_string_lossy().to_lowercase();
        NOISE_DIRS.contains(&n.as_str()) || n.starts_with("target-") || extra.contains(&n.as_str())
    })
}

/// The name a project's top module has: its folder's, as an identifier.
pub fn project_name(root: &Path) -> String {
    let n = root
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "project".into());
    let n: String = n
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if n.is_empty() { "project".into() } else { n }
}

/// The module of a file by its place below the project: `app::models::user`
/// for `models/user.py` of project `app` (an `__init__`, `index`, `mod` or
/// `main`-less package file is its folder).
pub fn module_by_path(krate: &str, root: &Path, file: &Path, folder_files: &[&str]) -> String {
    let rel = file.strip_prefix(root).unwrap_or(file);
    let mut segs: Vec<String> = vec![krate.to_string()];
    let comps: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .collect();
    let Some((last, dirs)) = comps.split_last() else {
        return krate.to_string();
    };
    segs.extend(dirs.iter().map(|d| d.replace(['.', ' ', '-'], "_")));
    let stem = Path::new(last)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    if !folder_files.contains(&stem.as_str()) {
        segs.push(stem.replace(['.', ' ', '-'], "_"));
    }
    segs.join("::")
}

/// The type names an alias's target (in the model's notation) refers to: the alias is
/// drawn as depending on them (an association, so that it shows with the default options).
pub fn alias_uses(target: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for u in super::typeref::analyze(target) {
        if !out.contains(&u.path) {
            out.push(u.path);
        }
    }
    out
}

/// A type name from a written type: generics, qualifiers and pointer or
/// array marks off (`pkg.Base<T>` -> `Base`).
pub fn simple_name(ty: &str) -> String {
    let t = ty.trim();
    let t = t.split(['<', '[', '(']).next().unwrap_or(t);
    let t =
        t.trim_matches(|c: char| c.is_whitespace() || matches!(c, '*' | '&' | '?' | '"' | '\''));
    t.rsplit(['.', ':', '\\', '/'])
        .next()
        .unwrap_or(t)
        .trim()
        .to_string()
}

const MANY_TYPES: &[&str] = &[
    "vector",
    "array",
    "valarray",
    "forward_list",
    "unordered_set",
    "multiset",
    "span",
    "initializer_list",
    "List",
    "ArrayList",
    "LinkedList",
    "Set",
    "HashSet",
    "TreeSet",
    "SortedSet",
    "Collection",
    "Iterable",
    "IEnumerable",
    "IList",
    "ICollection",
    "ISet",
    "IReadOnlyList",
    "IReadOnlyCollection",
    "Array",
    "list",
    "set",
    "frozenset",
    "Sequence",
    "MutableSequence",
    "Iterator",
    "Deque",
    "deque",
    "Queue",
    "Stack",
    "Vector",
    "Slice",
    "tuple",
    "Tuple",
    "ReadonlyArray",
    "Seq",
    "seq",
    "Collection",
];
const MAP_TYPES: &[&str] = &[
    "map",
    "unordered_map",
    "multimap",
    "unordered_multimap",
    "Map",
    "HashMap",
    "TreeMap",
    "Dictionary",
    "IDictionary",
    "dict",
    "Dict",
    "Mapping",
    "MutableMapping",
    "OrderedDict",
    "defaultdict",
    "SortedMap",
    "ConcurrentHashMap",
    "Table",
    "Record",
    "table",
];
const OPTIONAL_TYPES: &[&str] = &[
    "optional", "Option", "Optional", "Nullable", "Maybe", "option",
];
const SHARED_TYPES: &[&str] = &["shared_ptr", "SharedPtr"];
const OWNED_TYPES: &[&str] = &[
    "Ref", "ref", "Readonly", "Lazy", "Task", "Promise", "Future", "Mutable", "var", "ptr",
];

/// A type as written in a language with `Name<Arg>`, `Name[Arg]`, `Name[]`,
/// `*Name`, `Name*`, `Name?` and `A | None` forms, in Rust's notation
/// (`Vec<Name>`, `Option<Name>`, `&Name`) for [`typeref`].
pub fn normalize_type(ty: &str) -> String {
    norm(ty, false)
}

/// [`normalize_type`] for a language that writes `pkg.Name` (Go): the package
/// qualifier is kept, as `pkg::Name`, so that the right type is found.
pub fn normalize_qualified_type(ty: &str) -> String {
    norm(ty, true)
}

fn norm(ty: &str, keep: bool) -> String {
    let t = ty.trim().trim_start_matches(':').trim();
    if t.is_empty() {
        return String::new();
    }
    // `A | None` / `A | B`: the first non-None alternative, optional.
    if let Some((alts, true)) = split_union(t, keep) {
        return alts;
    }
    // Go-like prefixes.
    if let Some(r) = t.strip_prefix("[]") {
        return format!("Vec<{}>", norm(r, keep));
    }
    // Go: `[N]T` (an array of N), channels (a reference to what they carry).
    if t.starts_with('[')
        && let Some(close) = t.find(']')
        && close > 1
        && t[1..close]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
        && (t[1..close].chars().all(|c| c.is_ascii_digit()) || &t[1..close] == "...")
        && !t[close + 1..].trim().is_empty()
    {
        let n = &t[1..close];
        let inner = norm(&t[close + 1..], keep);
        return if n == "..." {
            format!("Vec<{inner}>")
        } else {
            format!("[{inner}; {n}]")
        };
    }
    for ch in ["<-chan ", "chan<- ", "chan "] {
        if let Some(r) = t.strip_prefix(ch) {
            return format!("Chan<{}>", norm(r, keep));
        }
    }
    if let Some(r) = t.strip_prefix("map[") {
        let mut depth = 1;
        for (i, c) in r.char_indices() {
            match c {
                '[' => depth += 1,
                ']' => {
                    depth -= 1;
                    if depth == 0 {
                        return format!(
                            "HashMap<{}, {}>",
                            norm(&r[..i], keep),
                            norm(&r[i + 1..], keep)
                        );
                    }
                }
                _ => {}
            }
        }
    }
    // Haskell's `[T]`.
    if t.starts_with('[')
        && t.ends_with(']')
        && t.len() > 2
        && !t[1..].starts_with(|c: char| c.is_ascii_digit())
    {
        // TypeScript's `[A, B]` is a tuple.
        let items = split_args(&t[1..t.len() - 1]);
        if items.len() > 1 {
            return format!(
                "({})",
                items
                    .iter()
                    .map(|a| normalize_type(a))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        return format!("Vec<{}>", normalize_type(&t[1..t.len() - 1]));
    }
    if let Some(r) = t.strip_prefix('*') {
        return format!("&{}", norm(r, keep));
    }
    if let Some(r) = t.strip_prefix('&') {
        return format!("&{}", norm(r, keep));
    }
    if let Some(r) = t.strip_prefix('?') {
        return format!("Option<{}>", norm(r, keep));
    }
    if let Some(r) = t.strip_prefix("const ") {
        return norm(r, keep);
    }
    for kw in [
        "struct ",
        "class ",
        "enum ",
        "union ",
        "final ",
        "readonly ",
        "volatile ",
        "mutable ",
    ] {
        if let Some(r) = t.strip_prefix(kw) {
            return norm(r, keep);
        }
    }
    // Suffixes.
    if let Some(r) = t.strip_suffix("[]") {
        return format!("Vec<{}>", norm(r, keep));
    }
    if let Some(r) = t.strip_suffix('?') {
        return format!("Option<{}>", norm(r, keep));
    }
    if let Some(r) = t.strip_suffix('*') {
        return format!("&{}", norm(r, keep));
    }
    if let Some(r) = t.strip_suffix('&') {
        return format!("&{}", norm(r, keep));
    }
    if let Some(r) = t.strip_suffix("const") {
        return norm(r, keep);
    }
    // `Name<A, B>` / `Name[A, B]`.
    let open = t.find(['<', '[']);
    if let Some(i) = open {
        let close = if t.as_bytes()[i] == b'<' { '>' } else { ']' };
        if t.ends_with(close) {
            let name = simple_name(&t[..i]);
            let full = if keep {
                t[..i].trim().to_string()
            } else {
                name.clone()
            };
            let args = split_args(&t[i + 1..t.len() - 1]);
            let args: Vec<String> = args.iter().map(|a| norm(a, keep)).collect();
            // Annotations around the type, not a holder of it.
            if matches!(
                name.as_str(),
                "ClassVar" | "Final" | "Annotated" | "InitVar"
            ) && !args.is_empty()
            {
                return args[0].clone();
            }
            // `Literal[1, 2]` is values, not types.
            if name == "Literal" {
                return name;
            }
            if matches!(name.as_str(), "Union" | "variant") && !args.is_empty() {
                let alts: Vec<&String> = args
                    .iter()
                    .filter(|a| !matches!(a.as_str(), "None" | "std::monostate" | "monostate"))
                    .collect();
                let inner = match alts.len() {
                    1 => alts[0].clone(),
                    _ => format!(
                        "{}<{}>",
                        if name == "variant" {
                            "variant"
                        } else {
                            "Union"
                        },
                        alts.iter()
                            .map(|a| a.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                };
                return if alts.len() < args.len() {
                    format!("Option<{inner}>")
                } else {
                    inner
                };
            }
            // `tuple[A, A]` holds two, `tuple[A, ...]` any number, `tuple[A, B]` one of each.
            if matches!(name.as_str(), "tuple" | "Tuple") && !args.is_empty() {
                let raw = split_args(&t[i + 1..t.len() - 1]);
                if raw.len() == 2 && raw[1] == "..." {
                    return format!("Vec<{}>", args[0]);
                }
                if args.len() > 1 && args.iter().all(|a| *a == args[0]) {
                    return format!("[{}; {}]", args[0], args.len());
                }
                return format!("({})", args.join(", "));
            }
            // A callable holds no type but a function: no relation to what it takes or gives.
            if name == "Callable" {
                return name;
            }
            if name == "weak_ptr" {
                return format!("Weak<{}>", args.join(", "));
            }
            let wrap = if MANY_TYPES.contains(&name.as_str()) {
                "Vec"
            } else if MAP_TYPES.contains(&name.as_str()) {
                "HashMap"
            } else if OPTIONAL_TYPES.contains(&name.as_str()) {
                "Option"
            } else if SHARED_TYPES.contains(&name.as_str()) {
                "Rc"
            } else if OWNED_TYPES.contains(&name.as_str()) {
                "Box"
            } else {
                // A project's generic class: keep its name, its arguments are uses too.
                return if args.is_empty() {
                    full
                } else {
                    format!("{full}<{}>", args.join(", "))
                };
            };
            return format!("{wrap}<{}>", args.join(", "));
        }
    }
    // A standard library type keeps its mark, so it is not taken for a project type of that name.
    if t.starts_with("std::") {
        return format!("std::{}", simple_name(t));
    }
    if keep && t.contains("::") {
        return t.to_string();
    }
    simple_name(t)
}

/// `A | B | None`: its alternatives that name something (a tuple of them
/// when there are several, so every one is a relation), optional when
/// `None` is among them.
fn split_union(t: &str, keep: bool) -> Option<(String, bool)> {
    // The `|`s outside any brackets.
    let mut alts: Vec<&str> = Vec::new();
    let (mut depth, mut from) = (0i32, 0usize);
    for (i, c) in t.char_indices() {
        match c {
            '<' | '[' | '(' => depth += 1,
            '>' | ']' | ')' => depth -= 1,
            '|' if depth == 0 => {
                alts.push(t[from..i].trim());
                from = i + 1;
            }
            _ => {}
        }
    }
    if alts.is_empty() {
        return None;
    }
    alts.push(t[from..].trim());
    let none = alts
        .iter()
        .any(|a| matches!(*a, "None" | "null" | "undefined" | "nil"));
    let named: Vec<String> = alts
        .iter()
        .filter(|a| !matches!(**a, "None" | "null" | "undefined" | "nil" | ""))
        .map(|a| norm(a, keep))
        .collect();
    let inner = match named.len() {
        0 => return None,
        1 => named[0].clone(),
        _ => format!("Union<{}>", named.join(", ")),
    };
    Some((
        if none {
            format!("Option<{inner}>")
        } else {
            inner
        },
        true,
    ))
}

pub fn split_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let (mut depth, mut cur) = (0i32, String::new());
    for c in s.chars() {
        match c {
            '<' | '[' | '(' => {
                depth += 1;
                cur.push(c);
            }
            '>' | ']' | ')' => {
                depth -= 1;
                cur.push(c);
            }
            ',' if depth == 0 => out.push(std::mem::take(&mut cur).trim().to_string()),
            c => cur.push(c),
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

/// A source text with the positions the model wants: the context an
/// extraction reads it in.
pub struct Cx<'a> {
    pub src: &'a str,
    pub file: &'a SourceFile,
    line_starts: Vec<usize>,
}

impl<'a> Cx<'a> {
    pub fn new(file: &'a SourceFile, src: &'a str) -> Self {
        let line_starts = std::iter::once(0)
            .chain(src.match_indices('\n').map(|(i, _)| i + 1))
            .collect();
        Cx {
            src,
            file,
            line_starts,
        }
    }
    pub fn text(&self, n: Node) -> &'a str {
        &self.src[n.start_byte()..n.end_byte()]
    }
    pub fn pos(&self, byte: usize) -> Pos {
        let byte = byte.min(self.src.len());
        let line = match self.line_starts.binary_search(&byte) {
            Ok(i) => i,
            Err(i) => i - 1,
        };
        let start = self.line_starts[line];
        Pos::new(
            line,
            self.src.get(start..byte).map_or(0, |s| s.chars().count()),
        )
    }
    pub fn span_bytes(&self, a: usize, b: usize) -> Span {
        Span {
            start: self.pos(a),
            end: self.pos(b),
            start_byte: a,
            end_byte: b,
        }
    }
    pub fn span(&self, n: Node) -> Span {
        self.span_bytes(n.start_byte(), n.end_byte())
    }
    /// The text of a node's field.
    pub fn field(&self, n: Node, name: &str) -> Option<&'a str> {
        n.child_by_field_name(name).map(|c| self.text(c))
    }
    /// The text of the first child of kind `kind`.
    pub fn child_text(&self, n: Node, kind: &str) -> Option<&'a str> {
        let mut cur = n.walk();
        n.children(&mut cur)
            .find(|c| c.kind() == kind)
            .map(|c| self.text(c))
    }
    /// The module of the file.
    pub fn module(&self) -> &str {
        &self.file.module
    }
    /// The module a relative import path (`./a/b`, `../c`, `a/b.h`) from this file names.
    pub fn relative_module(&self, rel: &str) -> Option<Vec<String>> {
        let mut segs: Vec<String> = self.file.module.split("::").map(str::to_string).collect();
        // A file's own module name is the file; imports are from its folder.
        segs.pop();
        for part in rel.trim_matches(['"', '\'', '<', '>']).split('/') {
            match part {
                "" | "." => {}
                ".." => {
                    if segs.len() > 1 {
                        segs.pop();
                    }
                }
                p => segs.push(
                    Path::new(p)
                        .file_stem()
                        .map(|s| s.to_string_lossy().replace(['.', '-', ' '], "_"))
                        .unwrap_or_default(),
                ),
            }
        }
        Some(segs)
    }
}

/// A class-like declaration an extraction found, with its members.
pub struct Class {
    /// Field types keep their package qualifier (`pkg::Name`): Go.
    pub qualified: bool,
    pub decl: TypeDecl,
    /// Its methods (static, abstract and visibility marked on each).
    pub methods: Vec<Method>,
    /// Interfaces, protocols, traits or mixins it implements (written names).
    pub implements: Vec<String>,
}

impl Class {
    /// A class of kind `kind` shown as `label` (`class`, `interface`...),
    /// named by `name_node`, spanning `item`.
    pub fn new(
        cx: &Cx,
        name: &str,
        kind: TypeKind,
        label: &str,
        name_node: Node,
        item: Node,
    ) -> Class {
        let decl = TypeDecl {
            name: name.to_string(),
            kind: Some(kind),
            vis: Visibility::Public,
            module: cx.module().to_string(),
            label: if label == kind.stereotype() {
                String::new()
            } else {
                label.to_string()
            },
            span: cx.span(item),
            name_span: cx.span(name_node),
            ..Default::default()
        };
        Class {
            qualified: false,
            decl,
            methods: Vec::new(),
            implements: Vec::new(),
        }
    }
    /// A class from spans (for the extractions over text).
    pub fn at(
        cx: &Cx,
        name: &str,
        kind: TypeKind,
        label: &str,
        name_span: Span,
        span: Span,
    ) -> Class {
        let decl = TypeDecl {
            name: name.to_string(),
            kind: Some(kind),
            vis: Visibility::Public,
            module: cx.module().to_string(),
            label: if label == kind.stereotype() {
                String::new()
            } else {
                label.to_string()
            },
            span,
            name_span,
            ..Default::default()
        };
        Class {
            qualified: false,
            decl,
            methods: Vec::new(),
            implements: Vec::new(),
        }
    }
    /// Names a base class (a generalization).
    pub fn extends(&mut self, ty: &str) {
        let n = simple_name(ty);
        if !n.is_empty() && !self.decl.supertraits.contains(&n) {
            self.decl.supertraits.push(n);
        }
    }
    /// Names an implemented interface (a realization).
    pub fn implement(&mut self, ty: &str) {
        let n = simple_name(ty);
        if !n.is_empty() && !self.implements.contains(&n) {
            self.implements.push(n);
        }
    }
    /// A field; its type is normalized for the relations.
    pub fn field(&mut self, name: &str, ty: &str, vis: Visibility, span: Span) {
        if name.is_empty() || self.decl.fields.iter().any(|f| f.name == name) {
            return;
        }
        self.decl.fields.push(Field {
            name: name.to_string(),
            ty: if self.qualified {
                normalize_qualified_type(ty)
            } else {
                normalize_type(ty)
            },
            vis,
            span,
            doc: String::new(),
        });
    }
    pub fn method(&mut self, m: Method) {
        if m.name.is_empty() {
            return;
        }
        if self.decl.kind() == TypeKind::Trait {
            self.decl.methods.push(m);
        } else {
            self.methods.push(m);
        }
    }
}

/// What an extraction fills for one file.
pub struct Out {
    pub fm: FileModel,
    /// The class whose body is being read: a nested class of a name the file
    /// already has is written `Outer.Inner`, so no class is lost to another
    /// of its name (Django's `Meta`, a list's and a tree's `Node`).
    pub owner: Option<String>,
    /// The C++ namespace being read (`a::b`): its types are titled `a::b::Name`,
    /// so the namespace shows wherever the type does.
    pub ns: Option<String>,
}

impl Out {
    /// `name` as a type of the namespace being read (`ns::name`), or as is.
    pub fn qualify(&self, name: &str) -> String {
        match &self.ns {
            Some(n) if self.owner.is_none() => format!("{n}::{name}"),
            _ => name.to_string(),
        }
    }
    /// The name for a class called `name` here.
    pub fn class_name(&self, name: &str, sep: &str) -> String {
        match &self.owner {
            Some(o) if self.fm.types.iter().any(|t| t.name == name) => format!("{o}{sep}{name}"),
            _ => name.to_string(),
        }
    }
}

impl Out {
    fn new(file: &SourceFile) -> Out {
        Out {
            fm: FileModel {
                path: file.path.clone(),
                crate_name: file.crate_name.clone(),
                module: file.module.clone(),
                ..Default::default()
            },
            owner: None,
            ns: None,
        }
    }

    /// Adds a class: the type, an `impl` block of its methods and one per
    /// interface it implements.  A second declaration of a name in the file
    /// adds its methods (partial classes, Go and Zig methods beside their type).
    pub fn class(&mut self, c: Class) {
        let Class {
            decl,
            methods,
            implements,
            ..
        } = c;
        let module = decl.module.clone();
        let (name, span) = (decl.name.clone(), decl.span);
        if !methods.is_empty() {
            self.fm.impls.push(ImplDecl {
                self_ty: name.clone(),
                self_name: name.clone(),
                module: module.clone(),
                methods,
                span,
                ..Default::default()
            });
        }
        for i in implements {
            self.fm.impls.push(ImplDecl {
                self_ty: name.clone(),
                self_name: name.clone(),
                trait_ty: Some(i.clone()),
                trait_path: Some(i),
                module: module.clone(),
                span,
                ..Default::default()
            });
        }
        if !self
            .fm
            .types
            .iter()
            .any(|t| t.name == name && t.module == module)
        {
            self.fm.types.push(decl);
        }
    }

    /// Methods of the type `name` declared apart from it (Go receivers, C++
    /// `A::f` definitions, Zig and Nim procs, Haskell instances).
    pub fn methods_of(&mut self, cx: &Cx, name: &str, methods: Vec<Method>, span: Span) {
        if methods.is_empty() {
            return;
        }
        self.fm.impls.push(ImplDecl {
            // The namespace it is written in is where its type is looked for first.
            self_ty: self.qualify(name),
            self_name: name.to_string(),
            module: cx.module().to_string(),
            methods,
            span,
            ..Default::default()
        });
    }

    /// `type_name` implements `iface` (an `impl`, `instance` or conformance
    /// declared apart from the type).
    pub fn implements(
        &mut self,
        cx: &Cx,
        type_name: &str,
        iface: &str,
        methods: Vec<Method>,
        span: Span,
    ) {
        let i = simple_name(iface);
        if i.is_empty() {
            return;
        }
        self.fm.impls.push(ImplDecl {
            self_ty: type_name.to_string(),
            self_name: type_name.to_string(),
            trait_ty: Some(i.clone()),
            trait_path: Some(i),
            module: cx.module().to_string(),
            methods,
            span,
            ..Default::default()
        });
    }

    pub fn function(&mut self, cx: &Cx, m: Method) {
        if !m.name.is_empty() {
            self.fm.functions.push((cx.module().to_string(), m));
        }
    }

    /// An import of a project module (`segments` from the project's top).
    pub fn import(&mut self, cx: &Cx, segments: Vec<String>, span: Span) {
        if segments.len() < 2 {
            return;
        }
        self.fm.uses.push(UseDecl {
            module: cx.module().to_string(),
            paths: vec![UsePath {
                segments,
                alias: None,
                glob: false,
            }],
            vis: Visibility::Private,
            span,
        });
    }

    /// An import of `parts` (a dotted module path as written) of a project
    /// whose source root is not known: tried below each folder above the
    /// file, from the project's top down (`from util import f` in
    /// `app/src/main.py` is `app::util`, or `app::src::util`).
    pub fn import_rooted(&mut self, cx: &Cx, parts: Vec<String>, span: Span) {
        self.import_rooted_upto(cx, parts, span, usize::MAX);
    }

    /// [`Out::import_rooted`] trying the folders down to `depth` only (`1`: the
    /// project's top, the import root).
    pub fn import_rooted_upto(&mut self, cx: &Cx, parts: Vec<String>, span: Span, depth: usize) {
        if parts.is_empty() {
            return;
        }
        let own: Vec<&str> = cx.module().split("::").collect();
        let paths: Vec<UsePath> = (1..own.len().max(2).min(depth.saturating_add(1)))
            .map(|k| {
                let mut segments: Vec<String> = own[..k].iter().map(|s| s.to_string()).collect();
                segments.extend(parts.iter().cloned());
                UsePath {
                    segments,
                    alias: None,
                    glob: false,
                }
            })
            .collect();
        self.fm.uses.push(UseDecl {
            module: cx.module().to_string(),
            paths,
            vis: Visibility::Private,
            span,
        });
    }
}

/// A method for the model: `name(params): ret`.
pub fn method(
    cx: &Cx,
    name: &str,
    vis: Visibility,
    is_static: bool,
    node: Node,
    name_node: Node,
) -> Method {
    Method {
        name: name.to_string(),
        vis,
        receiver: if is_static { None } else { Some("self".into()) },
        has_body: true,
        signature: squash_ws(cx.text(node).lines().next().unwrap_or("").trim()),
        span: cx.span(node),
        name_span: cx.span(name_node),
        ..Default::default()
    }
}

/// White space runs as single spaces.
pub fn squash_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Marks a name public by a language's convention (an initial capital: Go).
pub fn vis_by_case(name: &str) -> Visibility {
    if name.chars().next().is_some_and(char::is_uppercase) {
        Visibility::Public
    } else {
        Visibility::Private
    }
}

/// Marks a name private by a leading underscore (Python, Nim `*` aside).
pub fn vis_by_underscore(name: &str) -> Visibility {
    if name.len() > 4 && name.starts_with("__") && name.ends_with("__") {
        // `__init__` and the other special names are the class's public protocol.
        Visibility::Public
    } else if name.starts_with("__") && !name.ends_with("__") {
        Visibility::Private
    } else if name.starts_with('_') {
        Visibility::Restricted("protected".into())
    } else {
        Visibility::Public
    }
}

/// How one extraction reads a file.
#[derive(Clone, Copy)]
pub enum Extract {
    /// Over the tree of the grammar `grammar(path)` picks.
    Tree {
        grammar: fn(&Path) -> Option<tree_sitter::Language>,
        run: fn(&Cx, Node, &mut Out),
    },
    /// Over the text.
    Text(fn(&Cx, &mut Out)),
}

/// A language the symbol frontend reads.
pub struct LangDef {
    pub id: &'static str,
    pub name: &'static str,
    pub extensions: &'static [&'static str],
    /// File names (without extension) that stand for their folder
    /// (`__init__`, `index`, `mod`).
    pub folder_files: &'static [&'static str],
    /// A folder is one module (Go packages), not each file.
    pub module_is_dir: bool,
    /// Folders to skip besides [`NOISE_DIRS`].
    pub skip_dirs: &'static [&'static str],
    pub extract: Extract,
}

/// The frontend of a language that only supplies an extraction.
#[derive(Clone, Copy)]
pub struct SymbolFrontend {
    pub def: &'static LangDef,
}

impl Frontend for SymbolFrontend {
    fn language(&self) -> &'static str {
        self.def.name
    }

    fn source_files(&self, root: &Path, files: &[PathBuf]) -> Vec<SourceFile> {
        let krate = project_name(root);
        let mut out: Vec<SourceFile> = files
            .iter()
            .filter(|f| {
                f.extension().is_some_and(|e| {
                    self.def
                        .extensions
                        .iter()
                        .any(|x| e.eq_ignore_ascii_case(x))
                })
            })
            .filter(|f| !is_noise_path(root, f, self.def.skip_dirs))
            .map(|f| SourceFile {
                path: f.clone(),
                crate_name: krate.clone(),
                module: if self.def.module_is_dir {
                    module_by_dir(&krate, root, f)
                } else if self.def.id == "haskell" {
                    haskell_module(&krate, f)
                        .unwrap_or_else(|| module_by_path(&krate, root, f, self.def.folder_files))
                } else {
                    module_by_path(&krate, root, f, self.def.folder_files)
                },
            })
            .collect();
        out.sort_by(|a, b| a.path.cmp(&b.path));
        if self.def.id == "cpp" {
            pair_sources_with_headers(&mut out);
        }
        out
    }

    fn parse(&self, file: &SourceFile, text: &str) -> FileModel {
        let cx = Cx::new(file, text);
        let mut out = Out::new(file);
        match self.def.extract {
            Extract::Text(run) => run(&cx, &mut out),
            Extract::Tree { grammar, run } => {
                let mut parser = Parser::new();
                let Some(lang) = grammar(&file.path) else {
                    return out.fm;
                };
                if parser.set_language(&lang).is_err() {
                    return out.fm;
                }
                let Some(tree) = parser.parse(text, None) else {
                    return out.fm;
                };
                let root = tree.root_node();
                // Only a file the grammar largely failed on is a problem: macros and newer syntax leave small ERROR nodes in good files.
                out.fm.has_errors = root.has_error() && error_ratio(root) > 0.03;
                run(&cx, root, &mut out);
            }
        }
        out.fm
    }

    fn codegen(&self) -> &dyn CodeGen {
        &ReadOnly
    }
}

/// A C/C++ source file and the header of the same name (`src/shape.cpp`,
/// `include/kit/shape.h`) are one unit: the source is in the header's module, so
/// the definitions meet their declarations and the unit is one box in the
/// module diagram.  Only when exactly one header has that name.
fn pair_sources_with_headers(files: &mut [SourceFile]) {
    let stem = |p: &Path| {
        p.file_stem()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    };
    let ext = |p: &Path| {
        p.extension()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    };
    let mut headers: std::collections::HashMap<String, Vec<String>> = Default::default();
    for f in files.iter() {
        if matches!(ext(&f.path).as_str(), "h" | "hh" | "hpp" | "hxx" | "h++") {
            headers
                .entry(stem(&f.path))
                .or_default()
                .push(f.module.clone());
        }
    }
    for f in files.iter_mut() {
        if matches!(ext(&f.path).as_str(), "c" | "cc" | "cpp" | "cxx" | "c++")
            && let Some([m]) = headers.get(&stem(&f.path)).map(Vec::as_slice)
        {
            f.module = m.clone();
        }
    }
}

/// The frontend for a language id (`python`, `go`, `cpp`...), if there is one.
pub fn frontend(id: &str) -> Option<Box<dyn Frontend>> {
    super::langs::defs()
        .iter()
        .find(|d| d.id == id)
        .map(|def| Box::new(SymbolFrontend { def }) as Box<dyn Frontend>)
}

/// The code generation of languages the diagrams only read.
pub struct ReadOnly;

impl ReadOnly {
    fn no<T>(&self) -> Result<T, String> {
        Err("Diagram edits write Rust only; this language's diagrams are read from the code. Edit the code and the diagram follows.".into())
    }
}

impl CodeGen for ReadOnly {
    fn add_field(&self, _: &str, _: &str, _: &str, _: &str, _: bool) -> Result<TextEdit, String> {
        self.no()
    }
    fn add_method(&self, _: &str, _: &str, _: &str, _: bool) -> Result<TextEdit, String> {
        self.no()
    }
    fn add_variant(&self, _: &str, _: &str, _: &str) -> Result<TextEdit, String> {
        self.no()
    }
    fn new_type(&self, _: &str, _: TypeKind, _: &str, _: bool) -> Result<TextEdit, String> {
        self.no()
    }
    fn implement_trait(&self, _: &str, _: &str, _: &str, _: &TypeDecl) -> Result<TextEdit, String> {
        self.no()
    }
    fn delete_member(&self, _: &str, _: &str, _: MemberKind, _: &str) -> Result<TextEdit, String> {
        self.no()
    }
    fn is_identifier(&self, name: &str) -> bool {
        !name.is_empty()
            && name.chars().all(|c| c.is_alphanumeric() || c == '_')
            && !name.starts_with(|c: char| c.is_ascii_digit())
    }
}

/// The module of a file whose folder is the module (a Go package).
pub fn module_by_dir(krate: &str, root: &Path, file: &Path) -> String {
    let rel = file.strip_prefix(root).unwrap_or(file);
    let mut segs: Vec<String> = vec![krate.to_string()];
    if let Some(dir) = rel.parent() {
        segs.extend(dir.components().map(|c| {
            c.as_os_str()
                .to_string_lossy()
                .replace(['.', ' ', '-'], "_")
        }));
    }
    segs.join("::")
}

/// The share of the file's bytes inside error nodes.
pub fn error_ratio(root: Node) -> f64 {
    let mut bad = 0usize;
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        if n.is_error() || n.is_missing() {
            bad += n.end_byte() - n.start_byte();
        } else if n.has_error() {
            let mut cur = n.walk();
            stack.extend(n.children(&mut cur));
        }
    }
    bad as f64 / root.end_byte().max(1) as f64
}

/// The module a Haskell file declares (`module Data.Shapes where`), below the
/// project, when the file lies at the place its name says (`.../Data/Shapes.hs`):
/// the source folders (`src`, `app`, `lib`...) of a cabal project are not part
/// of the module name, so `import Data.Shapes` finds it.  `Main` and files
/// whose header does not match their place keep the module their path gives.
pub fn haskell_module(krate: &str, file: &Path) -> Option<String> {
    use std::io::Read;
    let mut text = String::new();
    std::fs::File::open(file)
        .ok()?
        .take(64 * 1024)
        .read_to_string(&mut text)
        .ok()?;
    let name = text.lines().find_map(|l| {
        let r = l.strip_prefix("module ")?;
        Some(
            r.split(|c: char| c.is_whitespace() || c == '(')
                .next()
                .unwrap_or("")
                .to_string(),
        )
    })?;
    if name.is_empty() || name == "Main" {
        return None;
    }
    let segs: Vec<&str> = name.split('.').collect();
    let stem = file.with_extension("");
    let comps: Vec<String> = stem
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .collect();
    if comps.len() < segs.len() || comps[comps.len() - segs.len()..] != segs[..] {
        return None;
    }
    let mut out = vec![krate.to_string()];
    out.extend(segs.iter().map(|s| s.to_string()));
    Some(out.join("::"))
}
