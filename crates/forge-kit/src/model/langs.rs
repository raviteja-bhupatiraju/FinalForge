//! The extractions of the symbol frontend ([`super::symbols`]): per
//! language, which declarations make types (classes, interfaces,
//! structs, enums, records, typeclasses, modules...), their fields and
//! methods, bases and implemented interfaces, and imports of the
//! project's own modules.  Python, TypeScript/JavaScript, Go, C/C++, Zig,
//! Nim and Haskell are read over the tree-sitter trees of the grammars
//! the code editor highlights with; Craw ([`super::craw`]) and OCaml
//! (no grammar is built in) over their text.  Each file's types keep
//! only what the language says: no inference beyond a field's written
//! (or obviously constructed) type.

use std::path::Path;

use ccl::extra::CodeLanguage as L;
use tree_sitter::Node;

use super::symbols::*;
use super::*;

fn grammar_py(_: &Path) -> Option<tree_sitter::Language> {
    L::Python.tree_sitter_language()
}
fn grammar_js(p: &Path) -> Option<tree_sitter::Language> {
    match p.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "ts" | "mts" | "cts" => L::TypeScript.tree_sitter_language(),
        "tsx" => L::Tsx.tree_sitter_language(),
        _ => L::JavaScript.tree_sitter_language(),
    }
}
fn grammar_go(_: &Path) -> Option<tree_sitter::Language> {
    L::Go.tree_sitter_language()
}
fn grammar_c(p: &Path) -> Option<tree_sitter::Language> {
    // `.h` is read as C++, which also holds C.
    if p.extension().is_some_and(|e| e == "c") {
        L::C.tree_sitter_language()
    } else {
        L::Cpp.tree_sitter_language()
    }
}
fn grammar_zig(_: &Path) -> Option<tree_sitter::Language> {
    L::Zig.tree_sitter_language()
}
fn grammar_nim(_: &Path) -> Option<tree_sitter::Language> {
    L::Nim.tree_sitter_language()
}
fn grammar_hs(_: &Path) -> Option<tree_sitter::Language> {
    L::Haskell.tree_sitter_language()
}

/// The languages the symbol frontend reads.
pub fn defs() -> &'static [LangDef] {
    static DEFS: [LangDef; 9] = [
        super::craw::CRAW,
        LangDef {
            id: "python",
            name: "Python",
            extensions: &["py", "pyi", "pyw"],
            folder_files: &["__init__"],
            module_is_dir: false,
            skip_dirs: &["build", "env", "eggs", ".eggs"],
            extract: Extract::Tree {
                grammar: grammar_py,
                run: python,
            },
        },
        LangDef {
            id: "javascript",
            name: "JavaScript/TypeScript",
            extensions: &["js", "mjs", "cjs", "jsx", "ts", "mts", "cts", "tsx"],
            folder_files: &["index"],
            module_is_dir: false,
            skip_dirs: &["build", "out", "coverage", ".next", ".nuxt"],
            extract: Extract::Tree {
                grammar: grammar_js,
                run: script,
            },
        },
        LangDef {
            id: "go",
            name: "Go",
            extensions: &["go"],
            folder_files: &[],
            module_is_dir: true,
            skip_dirs: &[],
            extract: Extract::Tree {
                grammar: grammar_go,
                run: go,
            },
        },
        LangDef {
            id: "cpp",
            name: "C/C++",
            extensions: &[
                "c", "cc", "cpp", "cxx", "c++", "h", "hh", "hpp", "hxx", "ipp", "inl", "tpp", "cu",
                "cuh",
            ],
            folder_files: &[],
            module_is_dir: false,
            skip_dirs: &["build", "out", "cmake-build-debug", "debug", "release"],
            extract: Extract::Tree {
                grammar: grammar_c,
                run: c_family,
            },
        },
        LangDef {
            id: "zig",
            name: "Zig",
            extensions: &["zig"],
            folder_files: &[],
            module_is_dir: false,
            skip_dirs: &[],
            extract: Extract::Tree {
                grammar: grammar_zig,
                run: super::zig::run,
            },
        },
        LangDef {
            id: "nim",
            name: "Nim",
            extensions: &["nim"],
            folder_files: &[],
            module_is_dir: false,
            skip_dirs: &["htmldocs"],
            extract: Extract::Tree {
                grammar: grammar_nim,
                run: super::nim::run,
            },
        },
        LangDef {
            id: "haskell",
            name: "Haskell",
            extensions: &["hs", "lhs"],
            folder_files: &[],
            module_is_dir: false,
            skip_dirs: &[],
            extract: Extract::Tree {
                grammar: grammar_hs,
                run: super::haskell::run,
            },
        },
        LangDef {
            id: "ocaml",
            name: "OCaml",
            extensions: &["ml", "mli"],
            folder_files: &[],
            module_is_dir: false,
            skip_dirs: &[],
            extract: Extract::Text(super::ocaml::extract),
        },
    ];
    &DEFS
}

#[cfg(test)]
pub fn dump(cl: L, src: &str) -> String {
    let mut p = tree_sitter::Parser::new();
    p.set_language(&cl.tree_sitter_language().unwrap()).unwrap();
    p.parse(src, None).unwrap().root_node().to_sexp()
}

// ---- helpers ------------------------------------------------------------------

fn named<'a>(n: Node<'a>) -> Vec<Node<'a>> {
    let mut c = n.walk();
    n.named_children(&mut c).collect()
}

fn all<'a>(n: Node<'a>) -> Vec<Node<'a>> {
    let mut c = n.walk();
    n.children(&mut c).collect()
}

fn by_field<'a>(n: Node<'a>, field: &str) -> Vec<Node<'a>> {
    let mut c = n.walk();
    n.children_by_field_name(field, &mut c).collect()
}

fn has_kind(n: Node, kind: &str) -> bool {
    all(n).iter().any(|c| c.kind() == kind)
}

fn first_kind<'a>(n: Node<'a>, kind: &str) -> Option<Node<'a>> {
    all(n).into_iter().find(|c| c.kind() == kind)
}

/// A method skeleton from its parts.
fn meth(
    cx: &Cx,
    name: &str,
    vis: Visibility,
    is_static: bool,
    item: Node,
    name_node: Node,
) -> Method {
    method(cx, name, vis, is_static, item, name_node)
}

fn generics_of(cx: &Cx, n: Option<Node>) -> Vec<String> {
    let Some(n) = n else { return Vec::new() };
    named(n).iter().map(|c| squash_ws(cx.text(*c))).collect()
}

// ---- Python -------------------------------------------------------------------

fn python(cx: &Cx, root: Node, out: &mut Out) {
    py_items(cx, root, out);
}

fn py_items(cx: &Cx, list: Node, out: &mut Out) {
    for c in named(list) {
        match c.kind() {
            "class_definition" => py_class(cx, c, &[], out),
            "function_definition" => {
                if let Some(name) = c.child_by_field_name("name") {
                    let m = py_method(cx, c, &[], false, name);
                    out.function(cx, m.0);
                }
            }
            "decorated_definition" => {
                let decos: Vec<String> = named(c)
                    .iter()
                    .filter(|d| d.kind() == "decorator")
                    .map(|d| cx.text(*d).trim_start_matches('@').trim().to_string())
                    .collect();
                match c.child_by_field_name("definition") {
                    Some(d) if d.kind() == "class_definition" => py_class(cx, d, &decos, out),
                    Some(d) if d.kind() == "function_definition" => {
                        if let Some(name) = d.child_by_field_name("name") {
                            let m = py_method(cx, d, &decos, false, name);
                            out.function(cx, m.0);
                        }
                    }
                    _ => {}
                }
            }
            "type_alias_statement" => {
                // `type Name[T] = rhs` (PEP 695).
                let text = cx.text(c).trim_start_matches("type").trim();
                if let Some((left, right)) = text.split_once('=') {
                    let left = left.trim();
                    let name = left.split('[').next().unwrap_or(left).trim();
                    if !name.is_empty()
                        && let Some(first) = named(c).first()
                    {
                        let mut al = Class::new(cx, name, TypeKind::Alias, "type", *first, c);
                        al.decl.vis = vis_by_underscore(name);
                        al.decl.alias_of = Some(normalize_type(right.trim()));
                        out.class(al);
                    }
                }
            }
            "import_statement" => {
                for n in named(c) {
                    let dotted = if n.kind() == "aliased_import" {
                        n.child_by_field_name("name")
                    } else {
                        Some(n)
                    };
                    if let Some(d) = dotted {
                        py_import_rooted(
                            cx,
                            out,
                            cx.text(d).split('.').map(str::to_string).collect(),
                            cx.span(c),
                        );
                    }
                }
            }
            "import_from_statement" => {
                let Some(m) = c.child_by_field_name("module_name") else {
                    continue;
                };
                let text = cx.text(m);
                let dots = text.chars().take_while(|c| *c == '.').count();
                let path: Vec<String> = text
                    .trim_start_matches('.')
                    .split('.')
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect();
                let emit = |out: &mut Out, parts: Vec<String>| {
                    if dots > 0 {
                        let mut base: Vec<String> =
                            cx.module().split("::").map(str::to_string).collect();
                        // In a package's `__init__` the module is the package: `.` is itself.
                        let is_init = cx.file.path.file_stem().is_some_and(|s| s == "__init__");
                        for _ in 0..dots - is_init as usize {
                            if base.len() > 1 {
                                base.pop();
                            }
                        }
                        base.extend(parts);
                        out.import(cx, base, cx.span(c));
                    } else {
                        py_import_rooted(cx, out, parts, cx.span(c));
                    }
                };
                let names: Vec<Node> = by_field(c, "name");
                if names.is_empty() {
                    emit(out, path.clone());
                }
                for n in names {
                    let n = if n.kind() == "aliased_import" {
                        n.child_by_field_name("name").unwrap_or(n)
                    } else {
                        n
                    };
                    let mut parts = path.clone();
                    parts.push(cx.text(n).to_string());
                    emit(out, parts);
                }
            }
            "if_statement" | "try_statement" | "with_statement" | "else_clause" | "elif_clause"
            | "except_clause" | "finally_clause" | "block" | "for_statement"
            | "while_statement" => py_items(cx, c, out),
            _ => {}
        }
    }
}

/// Whether the value builds what it holds: `Engine()`, `field(default_factory=...)`.
fn py_constructs(cx: &Cx, v: Node) -> bool {
    if v.kind() != "call" {
        return false;
    }
    let Some(f) = v.child_by_field_name("function") else {
        return false;
    };
    if simple_name(cx.text(f)) == "field" {
        return cx.text(v).contains("default_factory");
    }
    simple_name(cx.text(f))
        .chars()
        .next()
        .is_some_and(char::is_uppercase)
}

/// A single annotated reference (`Point`, `Optional[Point]`) is borrowed, not
/// owned: only containers and what the class constructs are its parts.
fn py_borrow(ty: &str) -> String {
    let t = ty.trim();
    if let Some(i) = t.strip_prefix("Option<").and_then(|r| r.strip_suffix('>')) {
        return format!("Option<{}>", py_borrow(i));
    }
    let head = t.split('<').next().unwrap_or(t);
    let named =
        t.chars().next().is_some_and(char::is_uppercase) && !t.contains(['(', '[', ' ', ',']);
    let holder = matches!(
        head,
        "Vec"
            | "HashMap"
            | "Union"
            | "Rc"
            | "Weak"
            | "Box"
            | "Callable"
            | "variant"
            | "Literal"
            | "Any"
            | "Self"
            | "Never"
            | "NoReturn"
    );
    if named && !holder && (!t.contains('<') || t.ends_with('>')) {
        format!("&{t}")
    } else {
        t.to_string()
    }
}

fn py_borrow_field(c: &mut Class, name: &str) {
    if let Some(f) = c.decl.fields.iter_mut().find(|f| f.name == name) {
        f.ty = py_borrow(&f.ty);
    }
}

/// The top-level modules of Python's standard library.
const PY_STD: &[&str] = &[
    "abc",
    "argparse",
    "array",
    "ast",
    "asyncio",
    "base64",
    "bisect",
    "builtins",
    "calendar",
    "cmath",
    "cmd",
    "codecs",
    "collections",
    "colorsys",
    "concurrent",
    "configparser",
    "contextlib",
    "contextvars",
    "copy",
    "csv",
    "ctypes",
    "dataclasses",
    "datetime",
    "decimal",
    "difflib",
    "dis",
    "email",
    "enum",
    "errno",
    "fcntl",
    "filecmp",
    "fnmatch",
    "fractions",
    "functools",
    "gc",
    "getopt",
    "getpass",
    "gettext",
    "glob",
    "graphlib",
    "gzip",
    "hashlib",
    "heapq",
    "hmac",
    "html",
    "http",
    "imaplib",
    "importlib",
    "inspect",
    "io",
    "ipaddress",
    "itertools",
    "json",
    "keyword",
    "linecache",
    "locale",
    "logging",
    "lzma",
    "math",
    "mimetypes",
    "multiprocessing",
    "numbers",
    "operator",
    "os",
    "pathlib",
    "pickle",
    "pkgutil",
    "platform",
    "plistlib",
    "pprint",
    "profile",
    "queue",
    "random",
    "re",
    "readline",
    "reprlib",
    "sched",
    "secrets",
    "select",
    "selectors",
    "shelve",
    "shlex",
    "shutil",
    "signal",
    "site",
    "smtplib",
    "socket",
    "socketserver",
    "sqlite3",
    "ssl",
    "stat",
    "statistics",
    "string",
    "struct",
    "subprocess",
    "sys",
    "sysconfig",
    "tarfile",
    "tempfile",
    "textwrap",
    "threading",
    "time",
    "timeit",
    "tkinter",
    "token",
    "tokenize",
    "tomllib",
    "trace",
    "traceback",
    "tracemalloc",
    "types",
    "typing",
    "unicodedata",
    "unittest",
    "urllib",
    "uuid",
    "venv",
    "warnings",
    "weakref",
    "webbrowser",
    "xml",
    "zipfile",
    "zipimport",
    "zlib",
    "zoneinfo",
];

/// An absolute import of a Python module.  A name of the standard library
/// (`io`, `json`) is the project's only where the project has it at its
/// import root, never a same-named subpackage of some folder above the file.
fn py_import_rooted(cx: &Cx, out: &mut Out, parts: Vec<String>, span: Span) {
    let std = parts.first().is_some_and(|p| PY_STD.contains(&p.as_str()));
    out.import_rooted_upto(cx, parts, span, if std { 1 } else { usize::MAX });
}

/// The type a Python value constructs (`Engine()`), else empty.
fn py_value_type(cx: &Cx, v: Node) -> String {
    // A literal's type.
    match v.kind() {
        "true" | "false" => return "bool".into(),
        "integer" => return "int".into(),
        "float" => return "float".into(),
        "string" | "concatenated_string" => return "str".into(),
        "list" | "list_comprehension" => return "list".into(),
        "dictionary" | "dictionary_comprehension" => return "dict".into(),
        "set" | "set_comprehension" => return "set".into(),
        _ => {}
    }
    if v.kind() == "call"
        && let Some(f) = v.child_by_field_name("function")
    {
        let n = simple_name(cx.text(f));
        if n.chars().next().is_some_and(char::is_uppercase) {
            return n;
        }
    }
    String::new()
}

fn py_class(cx: &Cx, n: Node, decos: &[String], out: &mut Out) {
    let Some(name_node) = n.child_by_field_name("name") else {
        return;
    };
    let plain = cx.text(name_node);
    let qualified = out.class_name(plain, ".");
    let name = qualified.as_str();
    let mut c = Class::new(cx, name, TypeKind::Struct, "class", name_node, n);
    c.decl.vis = vis_by_underscore(plain);
    c.decl.generics = Vec::new();
    // `class Stack[T]:` (PEP 695).
    if let Some(tp) = n.child_by_field_name("type_parameters") {
        c.decl.generics = split_args(cx.text(tp).trim_start_matches('[').trim_end_matches(']'));
    }
    let mut enum_like = false;
    for d in decos {
        if d.starts_with("dataclass") || d.contains(".dataclass") {
            c.decl.label = "dataclass".into();
        }
    }
    if let Some(sup) = n.child_by_field_name("superclasses") {
        for b in named(sup) {
            let t = cx.text(b);
            if b.kind() == "keyword_argument" {
                if t.contains("ABCMeta") {
                    c.decl.is_abstract = true;
                }
                continue;
            }
            match simple_name(t).as_str() {
                "Enum" | "IntEnum" | "StrEnum" | "Flag" | "IntFlag" => {
                    enum_like = true;
                }
                "Protocol" => {
                    c.decl.kind = Some(TypeKind::Trait);
                    c.decl.label = "protocol".into();
                    // Satisfied by any class with its methods, also without naming it.
                    c.decl.attrs.push("structural-names".into());
                    if let Some(i) = t.find('[') {
                        c.decl
                            .generics
                            .push(t[i + 1..].trim_end_matches(']').to_string());
                    }
                }
                "ABC" => c.decl.is_abstract = true,
                "NamedTuple" => c.decl.label = "namedtuple".into(),
                "TypedDict" => c.decl.label = "typeddict".into(),
                "Generic" | "object" | "" => {
                    if let Some(i) = t.find('[') {
                        c.decl
                            .generics
                            .push(t[i + 1..].trim_end_matches(']').to_string());
                    }
                }
                _ => c.extends(t),
            }
        }
    }
    if enum_like {
        c.decl.kind = Some(TypeKind::Enum);
        c.decl.label = String::new();
    }
    if let Some(body) = n.child_by_field_name("body") {
        let outer = out.owner.replace(plain.to_string());
        for m in named(body) {
            py_member(cx, m, &[], &mut c, enum_like, out);
        }
        out.owner = outer;
    }
    if c.decl.kind() != TypeKind::Trait && c.methods.iter().any(|m| m.is_abstract) {
        c.decl.is_abstract = true;
    }
    if c.decl.is_abstract && c.decl.label == "class" {
        c.decl.label = "abstract class".into();
    }
    out.class(c);
}

fn py_member(cx: &Cx, m: Node, decos: &[String], c: &mut Class, enum_like: bool, out: &mut Out) {
    match m.kind() {
        "expression_statement" => {
            let Some(a) = named(m).into_iter().find(|x| x.kind() == "assignment") else {
                return;
            };
            let Some(left) = a
                .child_by_field_name("left")
                .filter(|l| l.kind() == "identifier")
            else {
                return;
            };
            let name = cx.text(left);
            // `__slots__`, `__all__`...: the class's machinery, not its data.
            if name.starts_with("__")
                && name.ends_with("__")
                && a.child_by_field_name("type").is_none()
            {
                return;
            }
            if enum_like {
                c.decl.variants.push(Variant {
                    name: name.to_string(),
                    fields: Vec::new(),
                    tuple: false,
                    discriminant: a
                        .child_by_field_name("right")
                        .map(|r| cx.text(r).to_string()),
                    span: cx.span(m),
                    doc: String::new(),
                });
                return;
            }
            let right = a.child_by_field_name("right");
            let (ty, borrowed) = match a.child_by_field_name("type") {
                Some(t) => (
                    cx.text(t).trim_matches('"').to_string(),
                    !right.is_some_and(|r| py_constructs(cx, r)),
                ),
                None => (
                    right.map(|r| py_value_type(cx, r)).unwrap_or_default(),
                    false,
                ),
            };
            c.field(name, &ty, vis_by_underscore(name), cx.span(m));
            if borrowed {
                py_borrow_field(c, name);
            }
        }
        "function_definition" => {
            let Some(name_node) = m.child_by_field_name("name") else {
                return;
            };
            // `@overload` signatures stand for the implementation that follows.
            if decos
                .iter()
                .any(|d| d == "overload" || d.ends_with(".overload"))
            {
                return;
            }
            let (meth, props) = py_method(cx, m, decos, true, name_node);
            if props {
                let ty = meth.ret.clone().unwrap_or_default();
                if !c.decl.fields.iter().any(|f| f.name == meth.name) {
                    c.decl.fields.push(Field {
                        name: meth.name.clone(),
                        ty: py_borrow(&normalize_type(&ty)),
                        vis: meth.vis.clone(),
                        span: meth.span,
                        doc: "property".into(),
                    });
                }
                return;
            }
            if meth.name == "__init__" || cx.text(m).contains("self.") {
                py_self_fields(cx, m, &meth, c);
            }
            c.method(meth);
        }
        "decorated_definition" => {
            let decos: Vec<String> = named(m)
                .iter()
                .filter(|d| d.kind() == "decorator")
                .map(|d| cx.text(*d).trim_start_matches('@').trim().to_string())
                .collect();
            if let Some(d) = m.child_by_field_name("definition") {
                if d.kind() == "class_definition" {
                    py_class(cx, d, &decos, out);
                } else {
                    py_member(cx, d, &decos, c, enum_like, out);
                }
            }
        }
        "class_definition" => py_class(cx, m, &[], out),
        _ => {}
    }
}

/// The fields a method assigns to `self`.
fn py_self_fields(cx: &Cx, def: Node, meth: &Method, c: &mut Class) {
    let Some(body) = def.child_by_field_name("body") else {
        return;
    };
    let mut stack = vec![body];
    while let Some(x) = stack.pop() {
        if matches!(
            x.kind(),
            "function_definition" | "class_definition" | "lambda"
        ) {
            continue;
        }
        if x.kind() == "assignment"
            && let Some(l) = x
                .child_by_field_name("left")
                .filter(|l| l.kind() == "attribute")
            && l.child_by_field_name("object")
                .is_some_and(|o| cx.text(o) == "self")
            && let Some(attr) = l.child_by_field_name("attribute")
        {
            let name = cx.text(attr);
            // A value handed in or only annotated is a reference to something
            // owned elsewhere; one the class builds itself is its part.
            let (ty, borrowed) = match (
                x.child_by_field_name("type"),
                x.child_by_field_name("right"),
            ) {
                (Some(t), r) => (
                    cx.text(t).trim_matches('"').to_string(),
                    !r.is_some_and(|r| py_constructs(cx, r)),
                ),
                (None, Some(r)) if r.kind() == "identifier" => (
                    meth.params
                        .iter()
                        .find(|p| p.name == cx.text(r))
                        .map(|p| p.ty.clone())
                        .unwrap_or_default(),
                    true,
                ),
                (None, Some(r)) => (py_value_type(cx, r), false),
                _ => (String::new(), false),
            };
            c.field(name, &ty, vis_by_underscore(name), cx.span(x));
            if borrowed {
                py_borrow_field(c, name);
            }
        }
        stack.extend(named(x).into_iter().rev());
    }
}

/// A function or method; also whether it is a `@property`.
fn py_method(
    cx: &Cx,
    n: Node,
    decos: &[String],
    in_class: bool,
    name_node: Node,
) -> (Method, bool) {
    let name = cx.text(name_node);
    let has = |d: &str| {
        decos
            .iter()
            .any(|x| x == d || x.ends_with(&format!(".{d}")))
    };
    let mut m = meth(cx, name, vis_by_underscore(name), !in_class, n, name_node);
    m.ret = n
        .child_by_field_name("return_type")
        .map(|r| normalize_type(cx.text(r).trim_matches('"').trim_matches('\'')))
        .filter(|r| !r.is_empty() && r != "None");
    m.is_abstract = has("abstractmethod") || has("abstractproperty");
    m.is_async = cx.text(n).starts_with("async");
    let mut first = in_class;
    if let Some(ps) = n.child_by_field_name("parameters") {
        for p in named(ps) {
            let (pn, pt) = match p.kind() {
                "identifier" => (cx.text(p).to_string(), String::new()),
                "typed_parameter" => (
                    named(p)
                        .first()
                        .map(|x| cx.text(*x).trim_start_matches('*').to_string())
                        .unwrap_or_default(),
                    p.child_by_field_name("type")
                        .map(|t| cx.text(t).trim_matches('"').to_string())
                        .unwrap_or_default(),
                ),
                "default_parameter" => (
                    p.child_by_field_name("name")
                        .map(|x| cx.text(x).to_string())
                        .unwrap_or_default(),
                    String::new(),
                ),
                "typed_default_parameter" => (
                    p.child_by_field_name("name")
                        .map(|x| cx.text(x).to_string())
                        .unwrap_or_default(),
                    p.child_by_field_name("type")
                        .map(|t| cx.text(t).trim_matches('"').to_string())
                        .unwrap_or_default(),
                ),
                "list_splat_pattern" | "dictionary_splat_pattern" => {
                    (cx.text(p).to_string(), String::new())
                }
                _ => continue,
            };
            if first {
                first = false;
                if matches!(pn.as_str(), "self" | "cls") {
                    if pn == "cls" || has("classmethod") {
                        m.receiver = None;
                    }
                    continue;
                }
                m.receiver = None;
            }
            m.params.push(Param {
                name: pn,
                ty: normalize_type(&pt),
            });
        }
    }
    if in_class && has("staticmethod") {
        m.receiver = None;
    }
    m.has_body = !m.is_abstract;
    let prop = has("property")
        || has("abstractproperty")
        || has("cached_property")
        || decos
            .iter()
            .any(|d| d.ends_with(".setter") || d.ends_with(".getter"));
    (m, prop)
}

// ---- JavaScript / TypeScript ----------------------------------------------------

fn script(cx: &Cx, root: Node, out: &mut Out) {
    js_items(cx, root, out);
}

fn js_items(cx: &Cx, list: Node, out: &mut Out) {
    for c in named(list) {
        match c.kind() {
            "export_statement" => {
                if let Some(d) = c.child_by_field_name("declaration") {
                    js_decl(cx, d, out);
                }
                if let Some(s) = c.child_by_field_name("source") {
                    js_import(cx, cx.text(s), c, out);
                }
            }
            "import_statement" => {
                if let Some(s) = c.child_by_field_name("source") {
                    js_import(cx, cx.text(s), c, out);
                }
            }
            "ambient_declaration" => js_items(cx, c, out),
            "namespace_declaration" | "internal_module" | "module" => {
                for b in named(c) {
                    if b.kind() == "statement_block" {
                        js_items(cx, b, out);
                    } else {
                        js_decl(cx, b, out);
                    }
                }
            }
            _ => js_decl(cx, c, out),
        }
    }
}

fn js_import(cx: &Cx, src: &str, node: Node, out: &mut Out) {
    let s = src.trim_matches(['"', '\'', '`']);
    if s.starts_with('.')
        && let Some(segs) = cx.relative_module(s)
    {
        out.import(cx, segs, cx.span(node));
    }
}

fn js_decl(cx: &Cx, d: Node, out: &mut Out) {
    match d.kind() {
        "class_declaration" | "abstract_class_declaration" | "class" => js_class(cx, d, out),
        "interface_declaration" => js_interface(cx, d, out),
        // `export namespace X { ... }`: the types of the namespace.
        "namespace_declaration" | "internal_module" | "module" => {
            for b in named(d) {
                if b.kind() == "statement_block" {
                    js_items(cx, b, out);
                }
            }
        }
        "enum_declaration" => {
            let Some(name) = d.child_by_field_name("name") else {
                return;
            };
            let mut c = Class::new(cx, cx.text(name), TypeKind::Enum, "enum", name, d);
            if let Some(b) = d.child_by_field_name("body") {
                for v in named(b) {
                    let (vn, val) = if v.kind() == "enum_assignment" {
                        (
                            v.child_by_field_name("name"),
                            v.child_by_field_name("value")
                                .map(|x| cx.text(x).to_string()),
                        )
                    } else {
                        (Some(v), None)
                    };
                    if let Some(vn) = vn {
                        c.decl.variants.push(Variant {
                            name: cx.text(vn).to_string(),
                            discriminant: val,
                            span: cx.span(v),
                            ..Default::default()
                        });
                    }
                }
            }
            out.class(c);
        }
        "type_alias_declaration" => {
            let Some(name) = d.child_by_field_name("name") else {
                return;
            };
            let value = d.child_by_field_name("value");
            match value {
                Some(v) if v.kind() == "object_type" => {
                    let mut c = Class::new(cx, cx.text(name), TypeKind::Struct, "type", name, d);
                    js_members(cx, v, &mut c);
                    out.class(c);
                }
                Some(v) => {
                    let mut c = Class::new(cx, cx.text(name), TypeKind::Alias, "type", name, d);
                    c.decl.alias_of = Some(squash_ws(cx.text(v)));
                    out.class(c);
                }
                None => {}
            }
        }
        "function_declaration" | "generator_function_declaration" => {
            if let Some(name) = d.child_by_field_name("name") {
                out.function(
                    cx,
                    meth(cx, cx.text(name), Visibility::Public, true, d, name),
                );
            }
        }
        "lexical_declaration" | "variable_declaration" => {
            // `const Foo = class { ... }` / `const Foo = class extends Base {}`
            for v in named(d) {
                if let (Some(n), Some(val)) = (
                    v.child_by_field_name("name"),
                    v.child_by_field_name("value"),
                ) && val.kind() == "class"
                {
                    let mut c = Class::new(cx, cx.text(n), TypeKind::Struct, "class", n, v);
                    js_heritage(cx, val, &mut c);
                    if let Some(b) = val.child_by_field_name("body") {
                        js_members(cx, b, &mut c);
                    }
                    out.class(c);
                }
            }
        }
        _ => {}
    }
}

fn js_heritage(cx: &Cx, n: Node, c: &mut Class) {
    for h in named(n)
        .into_iter()
        .filter(|h| h.kind() == "class_heritage")
    {
        for part in named(h) {
            match part.kind() {
                "extends_clause" => {
                    for v in by_field(part, "value") {
                        c.extends(cx.text(v));
                    }
                }
                "implements_clause" => {
                    for t in named(part) {
                        c.implement(cx.text(t));
                    }
                }
                // JavaScript: `extends Base`.
                _ => c.extends(cx.text(part)),
            }
        }
    }
}

fn js_class(cx: &Cx, n: Node, out: &mut Out) {
    let Some(name) = n.child_by_field_name("name") else {
        return;
    };
    let is_abstract = n.kind() == "abstract_class_declaration";
    let mut c = Class::new(
        cx,
        cx.text(name),
        TypeKind::Struct,
        if is_abstract {
            "abstract class"
        } else {
            "class"
        },
        name,
        n,
    );
    c.decl.is_abstract = is_abstract;
    c.decl.generics = generics_of(cx, n.child_by_field_name("type_parameters"));
    js_heritage(cx, n, &mut c);
    if let Some(b) = n.child_by_field_name("body") {
        js_members(cx, b, &mut c);
    }
    out.class(c);
}

fn js_interface(cx: &Cx, n: Node, out: &mut Out) {
    let Some(name) = n.child_by_field_name("name") else {
        return;
    };
    let mut c = Class::new(cx, cx.text(name), TypeKind::Trait, "interface", name, n);
    c.decl.generics = generics_of(cx, n.child_by_field_name("type_parameters"));
    for e in named(n)
        .into_iter()
        .filter(|e| e.kind() == "extends_type_clause" || e.kind() == "extends_clause")
    {
        for t in named(e) {
            c.extends(cx.text(t));
        }
    }
    if let Some(b) = n.child_by_field_name("body") {
        js_members(cx, b, &mut c);
    }
    out.class(c);
}

fn js_vis(cx: &Cx, m: Node, name: &str) -> Visibility {
    if name.starts_with('#') {
        return Visibility::Private;
    }
    match first_kind(m, "accessibility_modifier").map(|a| cx.text(a)) {
        Some("private") => Visibility::Private,
        Some("protected") => Visibility::Restricted("protected".into()),
        _ => Visibility::Public,
    }
}

fn js_type(cx: &Cx, n: Node, field: &str) -> String {
    n.child_by_field_name(field)
        .map(|t| cx.text(t).trim_start_matches(':').trim().to_string())
        .unwrap_or_default()
}

/// The type a field's initializer shows: `new Foo()` is `Foo`, a literal its primitive.
fn js_value_type(cx: &Cx, v: Node) -> String {
    match v.kind() {
        "new_expression" => v
            .child_by_field_name("constructor")
            .map(|k| cx.text(k).to_string())
            .unwrap_or_default(),
        "number" => "number".into(),
        "string" | "template_string" => "string".into(),
        "true" | "false" => "boolean".into(),
        "array" => "Array".into(),
        _ => String::new(),
    }
}

/// `this.x = value;` statements of a constructor declare the fields `x`.
fn js_this_fields(cx: &Cx, body: Node, c: &mut Class) {
    for st in named(body) {
        if st.kind() != "expression_statement" {
            continue;
        }
        let Some(a) = named(st)
            .into_iter()
            .find(|x| x.kind() == "assignment_expression")
        else {
            continue;
        };
        let (Some(l), Some(r)) = (
            a.child_by_field_name("left"),
            a.child_by_field_name("right"),
        ) else {
            continue;
        };
        if l.kind() != "member_expression" {
            continue;
        }
        let is_this = l
            .child_by_field_name("object")
            .is_some_and(|o| o.kind() == "this");
        let prop = l.child_by_field_name("property").map(|p| cx.text(p));
        if let (true, Some(p)) = (is_this, prop) {
            let ty = js_value_type(cx, r);
            let name = p.trim_start_matches('#');
            // A field declared without a type (`#owner;`) learns it from the assignment.
            if let Some(f) = c.decl.fields.iter_mut().find(|f| f.name == name) {
                if f.ty.is_empty() && !ty.is_empty() {
                    f.ty = normalize_type(&ty);
                }
            } else {
                c.field(name, &ty, js_vis(cx, l, p), cx.span(st));
            }
        }
    }
}

fn js_members(cx: &Cx, body: Node, c: &mut Class) {
    for m in named(body) {
        let name_node = m
            .child_by_field_name("name")
            .or_else(|| m.child_by_field_name("property"));
        let name = name_node.map(|n| cx.text(n)).unwrap_or("");
        let is_static = all(m).iter().any(|k| k.kind() == "static");
        match m.kind() {
            "public_field_definition" | "field_definition" | "property_signature" => {
                let ty = js_type(cx, m, "type");
                let ty = if ty.is_empty() {
                    m.child_by_field_name("value")
                        .map(|v| js_value_type(cx, v))
                        .unwrap_or_default()
                } else {
                    ty
                };
                let ty = if ty.is_empty()
                    && name_node.is_some_and(|n| n.kind() == "property_identifier")
                    && m.child_by_field_name("value").is_none()
                {
                    String::new()
                } else {
                    ty
                };
                let optional = all(m).iter().any(|k| k.kind() == "?");
                let ty = if optional && !ty.is_empty() {
                    format!("{ty}?")
                } else {
                    ty
                };
                c.field(
                    name.trim_start_matches('#'),
                    &ty,
                    js_vis(cx, m, name),
                    cx.span(m),
                );
            }
            "method_definition" | "method_signature" | "abstract_method_signature" => {
                let Some(nn) = name_node else { continue };
                if name == "constructor" {
                    // `constructor(private x: T)`: parameter properties are fields.
                    if let Some(ps) = m.child_by_field_name("parameters") {
                        for p in named(ps) {
                            if p.kind().ends_with("parameter")
                                && has_kind(p, "accessibility_modifier")
                            {
                                let pn = p
                                    .child_by_field_name("pattern")
                                    .map(|x| cx.text(x))
                                    .unwrap_or("");
                                let ty = js_type(cx, p, "type");
                                let ty = if !ty.is_empty() && all(p).iter().any(|k| k.kind() == "?")
                                {
                                    format!("{ty}?")
                                } else {
                                    ty
                                };
                                c.field(pn, &ty, js_vis(cx, p, pn), cx.span(p));
                            }
                        }
                    }
                }
                if name == "constructor"
                    && let Some(body) = m.child_by_field_name("body")
                {
                    js_this_fields(cx, body, c);
                }
                let is_get = all(m).iter().any(|k| k.kind() == "get");
                let is_set = all(m).iter().any(|k| k.kind() == "set");
                if is_get || is_set {
                    c.field(
                        name,
                        &js_type(cx, m, "return_type"),
                        js_vis(cx, m, name),
                        cx.span(m),
                    );
                    continue;
                }
                let mut me = meth(
                    cx,
                    name.trim_start_matches('#'),
                    js_vis(cx, m, name),
                    is_static,
                    m,
                    nn,
                );
                me.is_abstract = m.kind() == "abstract_method_signature"
                    || (m.kind() == "method_signature" && c.decl.kind() == TypeKind::Trait);
                me.has_body = m.kind() == "method_definition";
                me.ret = Some(js_type(cx, m, "return_type")).filter(|r| !r.is_empty());
                me.is_async = all(m).iter().any(|k| k.kind() == "async");
                if let Some(ps) = m.child_by_field_name("parameters") {
                    for p in named(ps) {
                        let pn = p
                            .child_by_field_name("pattern")
                            .or_else(|| p.child_by_field_name("name"))
                            .map(|x| cx.text(x))
                            .unwrap_or_else(|| cx.text(p));
                        me.params.push(Param {
                            name: pn.to_string(),
                            ty: normalize_type(&js_type(cx, p, "type")),
                        });
                    }
                }
                if c.decl.kind() == TypeKind::Trait {
                    me.vis = Visibility::Public;
                }
                // Overloads: one row per name (the implementation when there is one).
                let same = |x: &Method| x.name == me.name && x.is_static() == me.is_static();
                if c.methods.iter().any(&same) || c.decl.methods.iter().any(&same) {
                    if me.has_body {
                        c.methods.retain(|x| !same(x));
                        c.decl.methods.retain(|x| !same(x));
                        c.method(me);
                    }
                    continue;
                }
                c.method(me);
            }
            "call_signature" | "index_signature" | "construct_signature" => {}
            _ => {}
        }
    }
}

// ---- Go -----------------------------------------------------------------------------

/// The top-level packages of Go's standard library: types written
/// `pkg.Name` with one of them are never the project's own.
const GO_STD: &[&str] = &[
    "archive",
    "bufio",
    "bytes",
    "cmp",
    "compress",
    "container",
    "context",
    "crypto",
    "database",
    "debug",
    "embed",
    "encoding",
    "errors",
    "expvar",
    "flag",
    "fmt",
    "go",
    "hash",
    "html",
    "image",
    "index",
    "io",
    "iter",
    "log",
    "maps",
    "math",
    "mime",
    "net",
    "os",
    "path",
    "plugin",
    "reflect",
    "regexp",
    "runtime",
    "slices",
    "sort",
    "strconv",
    "strings",
    "structs",
    "sync",
    "syscall",
    "testing",
    "text",
    "time",
    "unicode",
    "unique",
    "unsafe",
];

/// Writes the standard library's `io.Closer` as `std::Closer`, so it is
/// not taken for a project type of the same name.
fn go_std_types(std_names: &[String], t: &str) -> String {
    if !t.contains('.') {
        return t.to_string();
    }
    let cs: Vec<char> = t.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < cs.len() {
        if cs[i].is_alphabetic() || cs[i] == '_' {
            let start = i;
            while i < cs.len() && (cs[i].is_alphanumeric() || cs[i] == '_') {
                i += 1;
            }
            let word: String = cs[start..i].iter().collect();
            if cs.get(i) == Some(&'.') && cs.get(i + 1).is_some_and(|c| c.is_alphabetic()) {
                // `io.Closer` is the standard library's; `core.Plugin` the package core's.
                out.push_str(if std_names.contains(&word) {
                    "std"
                } else {
                    &word
                });
                out.push_str("::");
                i += 1;
            } else {
                out.push_str(&word);
            }
        } else {
            out.push(cs[i]);
            i += 1;
        }
    }
    out
}

fn go(cx: &Cx, root: Node, out: &mut Out) {
    if cx.file.path.to_string_lossy().ends_with("_test.go") {
        return;
    }
    // The names the file's standard-library imports are known by.
    let mut std_names: Vec<String> = Vec::new();
    for c in named(root)
        .into_iter()
        .filter(|c| c.kind() == "import_declaration")
    {
        let mut stack = vec![c];
        while let Some(x) = stack.pop() {
            if x.kind() == "import_spec"
                && let Some(p) = x.child_by_field_name("path")
            {
                let path = cx.text(p).trim_matches('"').to_string();
                if GO_STD.contains(&path.split('/').next().unwrap_or("")) {
                    let alias = x
                        .child_by_field_name("name")
                        .map(|n| cx.text(n).to_string());
                    std_names.push(
                        alias.unwrap_or_else(|| {
                            path.rsplit('/').next().unwrap_or(&path).to_string()
                        }),
                    );
                }
            } else {
                stack.extend(named(x));
            }
        }
    }
    let std_names = std_names;
    // `const ( A Kind = iota; B; C )`: the constants of each named type.
    let mut consts: Vec<(String, Vec<(String, Span)>)> = Vec::new();
    for c in named(root) {
        match c.kind() {
            "import_declaration" => {
                let mut specs = Vec::new();
                let mut stack = vec![c];
                while let Some(x) = stack.pop() {
                    if x.kind() == "import_spec" {
                        specs.push(x);
                    } else {
                        stack.extend(named(x));
                    }
                }
                for s in specs {
                    if let Some(p) = s.child_by_field_name("path") {
                        let path = cx.text(p).trim_matches('"').to_string();
                        let parts: Vec<&str> = path.split('/').collect();
                        // The project's packages are folders: the longest tail that is one.
                        for k in 1..=parts.len().min(4) {
                            let mut segs = vec![cx.file.crate_name.clone()];
                            segs.extend(
                                parts[parts.len() - k..]
                                    .iter()
                                    .map(|p| p.replace(['.', '-'], "_")),
                            );
                            out.import(cx, segs, cx.span(c));
                        }
                    }
                }
            }
            "type_declaration" => {
                for spec in named(c)
                    .into_iter()
                    .filter(|s| s.kind() == "type_spec" || s.kind() == "type_alias")
                {
                    go_type(cx, spec, &std_names, out);
                }
            }
            "const_declaration" => {
                let mut cur: Option<String> = None;
                for spec in named(c).into_iter().filter(|s| s.kind() == "const_spec") {
                    match spec.child_by_field_name("type") {
                        Some(t) => cur = Some(simple_name(cx.text(t))),
                        None if spec.child_by_field_name("value").is_some() => cur = None,
                        None => {}
                    }
                    if let Some(ty) = &cur {
                        for n in by_field(spec, "name") {
                            match consts.iter_mut().find(|(t, _)| t == ty) {
                                Some((_, v)) => v.push((cx.text(n).to_string(), cx.span(spec))),
                                None => consts.push((
                                    ty.clone(),
                                    vec![(cx.text(n).to_string(), cx.span(spec))],
                                )),
                            }
                        }
                    }
                }
            }
            "method_declaration" => {
                let (Some(name), Some(recv)) = (
                    c.child_by_field_name("name"),
                    c.child_by_field_name("receiver"),
                ) else {
                    continue;
                };
                let Some(rp) = named(recv).into_iter().next() else {
                    continue;
                };
                let rty = rp
                    .child_by_field_name("type")
                    .map(|t| cx.text(t))
                    .unwrap_or("");
                let ty_name = simple_name(rty);
                let mut m = meth(
                    cx,
                    cx.text(name),
                    vis_by_case(cx.text(name)),
                    false,
                    c,
                    name,
                );
                m.ret = c
                    .child_by_field_name("result")
                    .map(|r| go_result(&std_names, cx.text(r)));
                go_params(cx, c, &std_names, &mut m);
                out.methods_of(cx, &ty_name, vec![m], cx.span(c));
            }
            "function_declaration" => {
                if let Some(name) = c.child_by_field_name("name") {
                    let mut m = meth(cx, cx.text(name), vis_by_case(cx.text(name)), true, c, name);
                    m.ret = c
                        .child_by_field_name("result")
                        .map(|r| go_result(&std_names, cx.text(r)));
                    go_params(cx, c, &std_names, &mut m);
                    out.function(cx, m);
                }
            }
            _ => {}
        }
    }
    // A named type with constants is an enumeration.
    for (ty, names) in consts {
        if let Some(t) = out
            .fm
            .types
            .iter_mut()
            .find(|t| t.name == ty && t.kind() == TypeKind::Alias)
        {
            t.kind = Some(TypeKind::Enum);
            t.label = "enum".into();
            t.variants = names
                .into_iter()
                .map(|(name, span)| Variant {
                    name,
                    span,
                    ..Default::default()
                })
                .collect();
        }
    }
}

/// A Go result list `(Plugin, error)` or single type, its types normalized.
fn go_result(std_names: &[String], text: &str) -> String {
    let t = squash_ws(text);
    let one = |x: &str| normalize_qualified_type(&go_std_types(std_names, x));
    match t.strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
        Some(inner) => {
            let items: Vec<String> = split_args(inner)
                .iter()
                .map(|it| {
                    // `n int`: a named result.
                    let ty = match it.split_once(' ') {
                        Some((n, r)) if !n.contains(['[', '*', '.', '<', '(']) => r.trim(),
                        _ => it.as_str(),
                    };
                    one(ty)
                })
                .collect();
            format!("({})", items.join(", "))
        }
        None => one(&t),
    }
}

fn go_params(cx: &Cx, n: Node, std_names: &[String], m: &mut Method) {
    if let Some(ps) = n.child_by_field_name("parameters") {
        for p in named(ps) {
            let ty = p
                .child_by_field_name("type")
                .map(|t| normalize_qualified_type(&go_std_types(std_names, cx.text(t))))
                .unwrap_or_default();
            let names = by_field(p, "name");
            if names.is_empty() {
                m.params.push(Param {
                    name: "_".into(),
                    ty: ty.clone(),
                });
            }
            for nm in names {
                m.params.push(Param {
                    name: cx.text(nm).to_string(),
                    ty: ty.clone(),
                });
            }
        }
    }
}

fn go_type(cx: &Cx, spec: Node, std_names: &[String], out: &mut Out) {
    let (Some(name_node), Some(ty)) = (
        spec.child_by_field_name("name"),
        spec.child_by_field_name("type"),
    ) else {
        return;
    };
    let name = cx.text(name_node);
    match ty.kind() {
        "struct_type" => {
            let mut c = Class::new(cx, name, TypeKind::Struct, "struct", name_node, spec);
            c.qualified = true;
            c.decl.vis = vis_by_case(name);
            c.decl.generics = generics_of(cx, spec.child_by_field_name("type_parameters"));
            for fl in named(ty) {
                for f in named(fl)
                    .into_iter()
                    .filter(|f| f.kind() == "field_declaration")
                {
                    let fty = f
                        .child_by_field_name("type")
                        .map(|t| go_std_types(std_names, cx.text(t)))
                        .unwrap_or_default();
                    let fty = fty.as_str();
                    let names = by_field(f, "name");
                    if names.is_empty() {
                        // An embedded type: the struct is a kind of it.
                        if let Some(x) = fty.trim_start_matches('*').strip_prefix("std::") {
                            let x = format!("std::{}", simple_name(x));
                            if !c.decl.supertraits.contains(&x) {
                                c.decl.supertraits.push(x);
                            }
                        } else {
                            let x = fty.trim_start_matches('*');
                            let x = x.split('[').next().unwrap_or(x).trim().to_string();
                            if !x.is_empty() && !c.decl.supertraits.contains(&x) {
                                c.decl.supertraits.push(x);
                            }
                        }
                    }
                    for n in names {
                        c.field(cx.text(n), fty, vis_by_case(cx.text(n)), cx.span(f));
                    }
                }
            }
            out.class(c);
        }
        "interface_type" => {
            let mut c = Class::new(cx, name, TypeKind::Trait, "interface", name_node, spec);
            c.decl.vis = vis_by_case(name);
            c.decl.generics = generics_of(cx, spec.child_by_field_name("type_parameters"));
            // Satisfied by any type with its methods.
            c.decl.attrs.push("structural".into());
            for e in named(ty) {
                match e.kind() {
                    "method_elem" | "method_spec" => {
                        if let Some(n) = e.child_by_field_name("name") {
                            let mut m = meth(cx, cx.text(n), vis_by_case(cx.text(n)), false, e, n);
                            m.is_abstract = true;
                            m.has_body = false;
                            m.ret = e
                                .child_by_field_name("result")
                                .map(|r| go_result(std_names, cx.text(r)));
                            go_params(cx, e, std_names, &mut m);
                            c.method(m);
                        }
                    }
                    "type_elem" | "constraint_elem" => {
                        // An embedded interface; a union of types (`~int | ~string`) is a constraint.
                        let t = go_std_types(std_names, cx.text(e));
                        if !t.contains(['|', '~', ',']) {
                            match t.strip_prefix("std::") {
                                Some(x) => {
                                    let x = format!("std::{}", simple_name(x));
                                    if !c.decl.supertraits.contains(&x) {
                                        c.decl.supertraits.push(x);
                                    }
                                }
                                None => {
                                    let x = t.split('[').next().unwrap_or(&t).trim().to_string();
                                    if !x.is_empty() && !c.decl.supertraits.contains(&x) {
                                        c.decl.supertraits.push(x);
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            out.class(c);
        }
        _ => {
            let mut c = Class::new(cx, name, TypeKind::Alias, "type", name_node, spec);
            c.decl.vis = vis_by_case(name);
            // `map[string]Shape`, `[]Shape`: written as the other relations read
            // types, so the alias depends on `Shape`.
            let text = squash_ws(cx.text(ty));
            c.decl.alias_of = Some(
                if matches!(
                    ty.kind(),
                    "map_type" | "slice_type" | "array_type" | "pointer_type" | "channel_type"
                ) && !text.contains(['{', '('])
                {
                    normalize_qualified_type(&go_std_types(std_names, &text))
                } else {
                    text
                },
            );
            // `type Topic string` defines a new type; only `type A = B` is another name.
            if spec.kind() == "type_spec" {
                c.decl.attrs.push("defined".into());
            }
            out.class(c);
        }
    }
}

// ---- C and C++ --------------------------------------------------------------------------

fn c_family(cx: &Cx, root: Node, out: &mut Out) {
    // Macros in front of names and between members (`class EXPORT Foo`, `Q_OBJECT`,
    // `signals:`) are not C++ to the grammar: blank them (keeping every offset) and read again.
    if let Some(clean) = c_sanitize(cx.src) {
        let mut parser = tree_sitter::Parser::new();
        if let Some(lang) = grammar_c(&cx.file.path)
            && parser.set_language(&lang).is_ok()
            && let Some(tree) = parser.parse(&clean, None)
        {
            let cx2 = Cx::new(cx.file, &clean);
            let root2 = tree.root_node();
            out.fm.has_errors = root2.has_error() && error_ratio(root2) > 0.03;
            c_items(&cx2, root2, out, 0);
            return;
        }
    }
    c_items(cx, root, out, 0);
}

/// `src` with the macros that hide declarations blanked, or `None` when it has none.
fn c_sanitize(src: &str) -> Option<String> {
    use regex::Regex;
    use std::sync::OnceLock;
    struct Res {
        key: Regex,
        line: Regex,
        qt: Regex,
    }
    static RES: OnceLock<Res> = OnceLock::new();
    let r = RES.get_or_init(|| Res {
        // `class EXPORT Foo`, `struct __declspec(dllexport) Bar`, `class ALIGN(16) Baz`.
        key: Regex::new(
            r"\b(?:class|struct|union)\s+((?:(?:[A-Z_][A-Z0-9_]+|__\w+)(?:\([^()\n]*\))?[ \t]+)+)([A-Za-z_]\w*)\s*(?:final\s*)?[:{]",
        )
        .unwrap(),
        // A line holding only a macro call without `;`: `Q_OBJECT`, `Q_PROPERTY(int x READ x)`.
        line: Regex::new(
            r"(?m)^[ \t]*(?:Q_OBJECT|Q_GADGET|Q_NAMESPACE|[A-Z][A-Z0-9_]{2,}\((?:[^()\n]|\([^()\n]*\))*\))[ \t]*$",
        )
        .unwrap(),
        // `public slots:`, `signals:`, `Q_SIGNALS:`.
        qt: Regex::new(r"\b(?:(?:public|protected|private)[ \t]+(?:slots|Q_SLOTS)|signals|Q_SIGNALS|Q_SLOTS)[ \t]*:").unwrap(),
    });
    let blank = |s: &str| -> String {
        s.chars()
            .map(|c| if c == '\n' { '\n' } else { ' ' })
            .collect()
    };
    let mut changed = false;
    let mut text = src.to_string();
    // One edit: the bytes to replace and what to put there.
    type Edit = (usize, usize, String);
    let step = |text: &mut String, re: &Regex, f: &dyn Fn(&regex::Captures) -> Option<Edit>| {
        let mut edits: Vec<Edit> = Vec::new();
        for c in re.captures_iter(text) {
            if let Some(e) = f(&c) {
                edits.push(e);
            }
        }
        let any = !edits.is_empty();
        for (a, b, with) in edits.into_iter().rev() {
            text.replace_range(a..b, &with);
        }
        any
    };
    changed |= step(&mut text, &r.key, &|c| {
        let (g1, name) = (c.get(1)?, c.get(2)?);
        // `class FOO final {` is a class named FOO.
        if matches!(name.as_str(), "final" | "alignas") {
            return None;
        }
        Some((g1.start(), g1.end(), blank(g1.as_str())))
    });
    changed |= step(&mut text, &r.line, &|c| {
        let m = c.get(0)?;
        Some((m.start(), m.end(), blank(m.as_str())))
    });
    changed |= step(&mut text, &r.qt, &|c| {
        let m = c.get(0)?;
        let mut w = "public:".to_string();
        while w.len() < m.as_str().len() {
            w.push(' ');
        }
        Some((m.start(), m.end(), w))
    });
    changed.then_some(text)
}

/// How deep nested namespaces/`#if`s/templates are followed (a guard
/// against a stack overflow on pathological input).
const C_MAX_DEPTH: usize = 64;

fn c_items(cx: &Cx, list: Node, out: &mut Out, depth: usize) {
    if depth > C_MAX_DEPTH {
        return;
    }
    for c in named(list) {
        match c.kind() {
            "preproc_include" => {
                if let Some(p) = c.child_by_field_name("path")
                    && matches!(p.kind(), "string_literal" | "system_lib_string")
                {
                    c_include(cx, cx.text(p), cx.span(c), out);
                }
            }
            "namespace_definition"
            | "linkage_specification"
            | "declaration_list"
            | "preproc_ifdef"
            | "preproc_if"
            | "preproc_else"
            | "preproc_elif" => {
                let target = c.child_by_field_name("body").unwrap_or(c);
                // A namespace owns its types: they are titled `ns::Name` (the
                // scene groups by file module, so the namespace is in the name).
                let ns = (c.kind() == "namespace_definition")
                    .then(|| {
                        c.child_by_field_name("name")
                            .map(|n| cx.text(n).trim().to_string())
                    })
                    .flatten()
                    .filter(|n| !n.is_empty())
                    .map(|n| match &out.ns {
                        Some(o) => format!("{o}::{n}"),
                        None => n,
                    });
                let outer = ns.map(|n| out.ns.replace(n));
                c_items(cx, target, out, depth + 1);
                if let Some(o) = outer {
                    out.ns = o;
                }
            }
            "template_declaration" => c_items(cx, c, out, depth + 1),
            "class_specifier" | "struct_specifier" | "union_specifier" | "enum_specifier" => {
                c_type(cx, c, None, out);
            }
            "type_definition" => {
                // `typedef struct {..} Name;` / `typedef struct Foo Foo;` / `typedef std::vector<X> Xs;`
                let Some(t) = c.child_by_field_name("type") else {
                    continue;
                };
                let d = c_declarator(c.child_by_field_name("declarator"));
                let alias = d.name.map(|n| cx.text(n).to_string());
                if matches!(
                    t.kind(),
                    "struct_specifier" | "union_specifier" | "enum_specifier" | "class_specifier"
                ) && t.child_by_field_name("body").is_some()
                {
                    let tag = t
                        .child_by_field_name("name")
                        .map(|n| cx.text(n).to_string());
                    match (&tag, &alias) {
                        (None, _) => c_type(cx, t, alias.as_deref(), out),
                        (Some(tg), Some(a)) if tg != a => {
                            c_type(cx, t, None, out);
                            if d.pointer == 0 && !d.array {
                                c_alias(cx, a, tg, d.name.unwrap_or(c), c, out);
                            }
                        }
                        _ => c_type(cx, t, None, out),
                    }
                } else if let (Some(a), Some(an)) = (&alias, d.name)
                    && d.func.is_none()
                    && d.pointer == 0
                    && !d.array
                {
                    c_alias(cx, a, cx.text(t), an, c, out);
                }
            }
            "alias_declaration" => {
                // `using ShapePtr = std::shared_ptr<Shape>;`
                if let (Some(n), Some(t)) =
                    (c.child_by_field_name("name"), c.child_by_field_name("type"))
                {
                    c_alias(cx, cx.text(n), cx.text(t), n, c, out);
                }
            }
            "declaration" | "field_declaration" => {
                // `struct Foo {..} var;`
                if let Some(t) = c.child_by_field_name("type").filter(|t| {
                    matches!(
                        t.kind(),
                        "struct_specifier"
                            | "union_specifier"
                            | "enum_specifier"
                            | "class_specifier"
                    ) && t.child_by_field_name("body").is_some()
                }) {
                    c_type(cx, t, None, out);
                }
            }
            "function_definition" => {
                if let Some((m, scope)) = c_function(cx, c, true, &Visibility::Public) {
                    match scope {
                        Some(s) => out.methods_of(cx, &s, vec![m], cx.span(c)),
                        None => out.function(cx, m),
                    }
                }
            }
            _ => {}
        }
    }
}

/// An `#include`: the header may be named from the including file's folder, from the
/// project's top or from an `include` folder at either (the compiler's include paths).
fn c_include(cx: &Cx, text: &str, span: Span, out: &mut Out) {
    let rel = text.trim_matches(['"', '<', '>']);
    let clean = |p: &str| p.replace(['.', '-', ' '], "_");
    let parts: Vec<String> = rel
        .split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .map(|p| {
            clean(
                Path::new(p)
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .as_deref()
                    .filter(|_| p.contains('.') && !p.starts_with('.'))
                    .unwrap_or(p),
            )
        })
        .collect();
    if parts.is_empty() {
        return;
    }
    // `../x.h` is only named from the including file's folder.
    let rooted = !parts.iter().any(|p| p == "__");
    let own: Vec<&str> = cx.module().split("::").collect();
    let mut paths: Vec<Vec<String>> = Vec::new();
    if !text.starts_with('<')
        && let Some(r) = cx.relative_module(text)
    {
        paths.push(r);
    }
    for k in 1..own.len().max(2) {
        for prefix in [None, Some("include")].into_iter().filter(|_| rooted) {
            let mut segs: Vec<String> = own[..k].iter().map(|s| s.to_string()).collect();
            segs.extend(prefix.map(str::to_string));
            segs.extend(parts.iter().cloned());
            if !paths.contains(&segs) {
                paths.push(segs);
            }
        }
    }
    out.fm.uses.push(UseDecl {
        module: cx.module().to_string(),
        paths: paths
            .into_iter()
            .filter(|p| p.len() >= 2)
            .map(|segments| UsePath {
                segments,
                alias: None,
                glob: false,
            })
            .collect(),
        vis: Visibility::Private,
        span,
    });
}

/// Words of the types that need no box of their own as an alias target.
const C_PRIMITIVES: &[&str] = &[
    "int",
    "char",
    "short",
    "long",
    "unsigned",
    "signed",
    "float",
    "double",
    "void",
    "bool",
    "size_t",
    "ssize_t",
    "ptrdiff_t",
    "intptr_t",
    "uintptr_t",
    "wchar_t",
    "char8_t",
    "char16_t",
    "char32_t",
    "int8_t",
    "int16_t",
    "int32_t",
    "int64_t",
    "uint8_t",
    "uint16_t",
    "uint32_t",
    "uint64_t",
    "const",
    "volatile",
    "std",
    "uint",
    "byte",
    "_Bool",
    "time_t",
    "off_t",
];

/// A `typedef` or `using` alias of a type that names something of the project's own.
fn c_alias(cx: &Cx, name: &str, target: &str, name_node: Node, item: Node, out: &mut Out) {
    let words: Vec<&str> = target
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .collect();
    if name.is_empty() || words.is_empty() || words.iter().all(|w| C_PRIMITIVES.contains(w)) {
        return;
    }
    let to = normalize_type(&squash_ws(target));
    // `typedef struct foo foo;` names nothing new.
    if to == name {
        return;
    }
    let mut al = Class::new(
        cx,
        &out.qualify(name),
        TypeKind::Alias,
        "type",
        name_node,
        item,
    );
    al.decl.alias_of = Some(to);
    out.class(al);
}

/// The declared name, and what the declarator wraps it in.
struct Decl<'a> {
    name: Option<Node<'a>>,
    pointer: usize,
    /// Of `pointer`, how many are references (`T&`, `T&&`).
    refs: usize,
    array: bool,
    func: Option<Node<'a>>,
    /// `void (*name)(int)`: a pointer to a function, which is data, not a method.
    fnptr: bool,
}

fn c_declarator<'a>(d: Option<Node<'a>>) -> Decl<'a> {
    let mut r = Decl {
        name: None,
        pointer: 0,
        refs: 0,
        array: false,
        func: None,
        fnptr: false,
    };
    let mut cur = d;
    while let Some(x) = cur {
        match x.kind() {
            "pointer_declarator"
            | "reference_declarator"
            | "abstract_pointer_declarator"
            | "abstract_reference_declarator"
            | "rvalue_reference_declarator" => {
                r.pointer += 1;
                r.refs += x.kind().contains("reference") as usize;
                cur = x.child_by_field_name("declarator").or_else(|| {
                    named(x)
                        .first()
                        .copied()
                        .filter(|f| !matches!(f.kind(), "type_qualifier" | "ms_pointer_modifier"))
                });
            }
            // `Args... args`: the pack's name.
            "variadic_declarator" => cur = named(x).first().copied(),
            "array_declarator" => {
                r.array = true;
                cur = x.child_by_field_name("declarator");
            }
            "function_declarator" => {
                if r.func.is_none() {
                    r.func = Some(x);
                }
                cur = x.child_by_field_name("declarator");
            }
            "parenthesized_declarator" => {
                if r.func.is_some() {
                    r.fnptr = true;
                }
                cur = named(x).first().copied()
            }
            "init_declarator" => cur = x.child_by_field_name("declarator"),
            _ => {
                r.name = Some(x);
                cur = None;
            }
        }
    }
    r
}

fn c_type_text(cx: &Cx, ty: Option<Node>, d: &Decl) -> String {
    // `enum Button { Left, Right } button;`: the type is `Button`.
    let mut t = match ty {
        Some(t)
            if t.child_by_field_name("body").is_some()
                && t.child_by_field_name("name").is_some() =>
        {
            cx.field(t, "name").unwrap_or_default().to_string()
        }
        Some(t) => squash_ws(cx.text(t)),
        None => String::new(),
    };
    for _ in 0..d.pointer {
        t = format!("&{t}");
    }
    if d.array {
        t = format!("Vec<{}>", normalize_type(&t));
    }
    t
}

/// A function or method declaration/definition: the method and, for `A::f`, the class.
fn c_function(
    cx: &Cx,
    n: Node,
    has_body: bool,
    default_vis: &Visibility,
) -> Option<(Method, Option<String>)> {
    let d = c_declarator(n.child_by_field_name("declarator"));
    let f = d.func?;
    let name_node = d.name?;
    let full = cx.text(name_node);
    let (scope, name) = match name_node.kind() {
        "qualified_identifier" => {
            let parts: Vec<&str> = full.split("::").collect();
            (
                parts
                    .len()
                    .checked_sub(2)
                    .map(|i| parts[i].split('<').next().unwrap_or(parts[i]).to_string()),
                parts.last().copied().unwrap_or(full).to_string(),
            )
        }
        _ => (None, full.to_string()),
    };
    let text = cx.text(n);
    let head = &text[..text.find('(').unwrap_or(text.len())];
    let is_static = all(n)
        .iter()
        .any(|k| k.kind() == "storage_class_specifier" && cx.text(*k) == "static");
    let mut m = meth(
        cx,
        &name,
        default_vis.clone(),
        is_static || scope.is_none() && !has_body && false,
        n,
        name_node,
    );
    m.receiver = if is_static
        || (scope.is_none()
            && !text.starts_with("virtual")
            && !head.contains("virtual")
            && scope_is_free(n))
    {
        None
    } else {
        Some("this".into())
    };
    m.has_body = has_body;
    m.is_abstract = n
        .child_by_field_name("default_value")
        .is_some_and(|v| cx.text(v) == "0");
    m.ret = n
        .child_by_field_name("type")
        .map(|t| {
            c_type_text(
                cx,
                Some(t),
                &Decl {
                    name: None,
                    // A reference parameter or result is the type (no pointer claim).
                    pointer: d.pointer.saturating_sub(d.refs),
                    refs: 0,
                    array: false,
                    func: None,
                    fnptr: false,
                },
            )
        })
        .filter(|r| !r.is_empty() && r != "void")
        .map(|r| normalize_type(&r));
    m.is_const = cx.text(f).contains(") const");
    if let Some(ps) = f.child_by_field_name("parameters") {
        for p in named(ps) {
            if !matches!(
                p.kind(),
                "parameter_declaration"
                    | "optional_parameter_declaration"
                    | "variadic_parameter_declaration"
            ) {
                continue;
            }
            let pd = c_declarator(p.child_by_field_name("declarator"));
            let by_value = Decl {
                name: pd.name,
                pointer: pd.pointer.saturating_sub(pd.refs),
                refs: 0,
                array: pd.array,
                func: pd.func,
                fnptr: pd.fnptr,
            };
            let ty = c_type_text(cx, p.child_by_field_name("type"), &by_value);
            if ty == "void" && pd.name.is_none() {
                continue;
            }
            m.params.push(Param {
                name: pd
                    .name
                    .map(|x| cx.text(x).to_string())
                    .unwrap_or_else(|| "_".into()),
                ty: normalize_type(&ty),
            });
        }
    }
    Some((m, scope))
}

/// Whether the function sits outside a class (so a free function has no receiver).
fn scope_is_free(n: Node) -> bool {
    let mut p = n.parent();
    // A member template sits in a `template_declaration` inside the class body.
    if let Some(t) = p.filter(|x| x.kind() == "template_declaration") {
        p = t.parent();
    }
    p.is_none_or(|p| !matches!(p.kind(), "field_declaration_list"))
}

fn c_type(cx: &Cx, n: Node, alias: Option<&str>, out: &mut Out) {
    let name_node = n.child_by_field_name("name");
    let name = match (alias, name_node) {
        (Some(a), _) => a.to_string(),
        // `class Manager::Impl {..}` defines the nested `Impl`.
        (None, Some(x)) => cx
            .text(x)
            .rsplit("::")
            .next()
            .unwrap_or("")
            .trim()
            .to_string(),
        _ => return,
    };
    let plain = name.clone();
    let name = if out.owner.is_none() {
        out.qualify(&name)
    } else if alias.is_some() {
        name
    } else {
        out.class_name(&name, "::")
    };
    // `Buffer<T*, 0>` specializes the template `Buffer`: not a type of its own.
    if name_node.is_some_and(|x| x.kind() == "template_type") {
        return;
    }
    let name_node = name_node.unwrap_or(n);
    let is_class = n.kind() == "class_specifier";
    let (kind, label) = match n.kind() {
        "enum_specifier" => (TypeKind::Enum, "enum"),
        "union_specifier" => (TypeKind::Union, "union"),
        "class_specifier" => (TypeKind::Struct, "class"),
        _ => (TypeKind::Struct, "struct"),
    };
    let Some(body) = n.child_by_field_name("body") else {
        return;
    };
    let label = if kind == TypeKind::Enum
        && n.children(&mut n.walk())
            .any(|k| matches!(k.kind(), "class" | "struct"))
    {
        "enum class"
    } else {
        label
    };
    let mut c = Class::new(cx, &name, kind, label, name_node, n);
    if kind == TypeKind::Enum {
        for e in named(body).into_iter().filter(|e| e.kind() == "enumerator") {
            if let Some(en) = e.child_by_field_name("name") {
                c.decl.variants.push(Variant {
                    name: cx.text(en).to_string(),
                    discriminant: e
                        .child_by_field_name("value")
                        .map(|v| cx.text(v).to_string()),
                    span: cx.span(e),
                    ..Default::default()
                });
            }
        }
        out.class(c);
        return;
    }
    if let Some(p) = n.parent().filter(|p| p.kind() == "template_declaration") {
        c.decl.generics = generics_of(cx, p.child_by_field_name("parameters"));
    }
    for b in named(n)
        .into_iter()
        .filter(|b| b.kind() == "base_class_clause")
    {
        // `class D : private A, protected B`: the specifier before a base
        // (kept as an attribute, the diagram labels such an edge).
        let mut access = "";
        for t in named(b) {
            if t.kind() == "access_specifier" {
                access = match cx.text(t).trim() {
                    "private" => "private",
                    "protected" => "protected",
                    _ => "",
                };
                continue;
            }
            c.extends(cx.text(t));
            if !access.is_empty() {
                c.decl
                    .attrs
                    .push(format!("{access}-base:{}", simple_name(cx.text(t))));
            }
            access = "";
        }
    }
    let mut vis = if is_class {
        Visibility::Private
    } else {
        Visibility::Public
    };
    let mut virtuals = 0;
    let mut pure = 0;
    let mut nested = Vec::new();
    for m in named(body) {
        match m.kind() {
            "access_specifier" => {
                vis = match cx.text(m).trim_end_matches(':').trim() {
                    "public" => Visibility::Public,
                    "protected" => Visibility::Restricted("protected".into()),
                    _ => Visibility::Private,
                };
            }
            "field_declaration" | "declaration" => {
                let d = c_declarator(m.child_by_field_name("declarator"));
                if d.fnptr {
                    // `void (*callback)(int)`: a field holding a function.
                    if let Some(n) = d.name {
                        c.field(cx.text(n), "fn", vis.clone(), cx.span(m));
                    }
                } else if d.func.is_some() {
                    if let Some((mut me, _)) = c_function(cx, m, false, &vis) {
                        let virt = cx.text(m).trim_start().starts_with("virtual")
                            || all(m).iter().any(|k| k.kind() == "virtual");
                        virtuals += virt as usize;
                        pure += me.is_abstract as usize;
                        me.has_body = false;
                        if me.name.starts_with('~') || me.name == plain {
                            me.ret = None;
                        }
                        c.method(me);
                    }
                } else if let Some(fnode) = d.name {
                    let ty = c_type_text(cx, m.child_by_field_name("type"), &d);
                    if let Some(t) = m.child_by_field_name("type").filter(|t| {
                        matches!(
                            t.kind(),
                            "struct_specifier"
                                | "union_specifier"
                                | "enum_specifier"
                                | "class_specifier"
                        ) && t.child_by_field_name("body").is_some()
                    }) {
                        nested.push(t);
                    }
                    c.field(cx.text(fnode), &ty, vis.clone(), cx.span(m));
                    // `unsigned char r, g, b;`
                    for more in by_field(m, "declarator").into_iter().skip(1) {
                        let dd = c_declarator(Some(more));
                        if let Some(nn) = dd.name {
                            let t2 = c_type_text(cx, m.child_by_field_name("type"), &dd);
                            c.field(cx.text(nn), &t2, vis.clone(), cx.span(m));
                        }
                    }
                } else if let Some(t) = m
                    .child_by_field_name("type")
                    .filter(|t| t.child_by_field_name("body").is_some())
                {
                    nested.push(t);
                }
            }
            "function_definition" => {
                if let Some((me, _)) = c_function(cx, m, true, &vis) {
                    let mut me = me;
                    if me.name.starts_with('~') || me.name == plain {
                        me.ret = None;
                    }
                    if cx.text(m).trim_start().starts_with("virtual") {
                        virtuals += 1;
                    }
                    c.method(me);
                }
            }
            "template_declaration" => {
                for x in named(m) {
                    match x.kind() {
                        "function_definition" | "declaration" | "field_declaration" => {
                            if let Some((me, _)) =
                                c_function(cx, x, x.kind() == "function_definition", &vis)
                            {
                                c.method(me);
                            }
                        }
                        "class_specifier" | "struct_specifier" => nested.push(x),
                        _ => {}
                    }
                }
            }
            "class_specifier" | "struct_specifier" | "union_specifier" | "enum_specifier" => {
                nested.push(m)
            }
            _ => {}
        }
    }
    let _ = virtuals;
    if pure > 0 {
        c.decl.is_abstract = true;
        // Only pure virtual members and no data: an interface.
        if c.decl.fields.is_empty()
            && c.methods
                .iter()
                .all(|m| m.is_abstract || m.name.starts_with('~'))
        {
            c.decl.kind = Some(TypeKind::Trait);
            c.decl.label = "interface".into();
            let ms = std::mem::take(&mut c.methods);
            c.decl.methods = ms;
        } else {
            c.decl.label = "abstract class".into();
        }
    }
    out.class(c);
    let outer = out.owner.replace(name.clone());
    for t in nested {
        c_type(cx, t, None, out);
    }
    out.owner = outer;
}
