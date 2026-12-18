//! Ground-truth tests of the Python, Go and C/C++ frontends: complex and
//! realistic multi-file projects (`tests/fixtures/uml/<lang>/<project>`)
//! whose model is written out by hand and compared as text.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::*;

fn fixture_root(lang: &str, name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/uml")
        .join(lang)
        .join(name)
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut es: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    es.sort();
    for p in es {
        if p.is_dir() {
            walk(&p, out);
        } else {
            out.push(p);
        }
    }
}

/// Reads a fixture project the way the IDE does (every file below it).
pub(super) fn scan(lang: &str, name: &str) -> ProjectModel {
    let root = fixture_root(lang, name);
    let mut files = Vec::new();
    walk(&root, &mut files);
    let fe = symbols::frontend(lang).unwrap();
    ProjectModel::scan(&root, fe, &files)
}

/// Writes ad-hoc `files` to a scratch folder and reads them.
pub(super) fn scan_files(lang: &str, name: &str, files: &[(&str, &str)]) -> Model {
    let dir = std::env::temp_dir()
        .join(format!("langfx-{}-{lang}-{name}", std::process::id()))
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    let mut all = Vec::new();
    for (p, text) in files {
        let path = dir.join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        all.push(path);
    }
    let pm = ProjectModel::scan(&dir, symbols::frontend(lang).unwrap(), &all);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    pm.model
}

fn short<'a>(id: &'a str, top: &str) -> &'a str {
    id.strip_prefix(top)
        .and_then(|r| r.strip_prefix("::"))
        .unwrap_or(id)
}

fn vis(v: &Visibility) -> char {
    match v {
        Visibility::Public => '+',
        Visibility::Private => '-',
        Visibility::Crate => '~',
        Visibility::Restricted(s) if s == "protected" => '#',
        Visibility::Restricted(_) => '~',
    }
}

fn meth_line(m: &Method) -> String {
    let mut flags = String::new();
    if m.is_static() {
        flags.push_str(" static");
    }
    if m.is_abstract {
        flags.push_str(" abstract");
    }
    if m.is_async {
        flags.push_str(" async");
    }
    format!("  {} {}{}", vis(&m.vis), m.uml(), flags)
}

/// The model as stable text: one block per type (members in source order
/// within their kind), then the relations, then the module dependencies.
pub(super) fn dump(m: &Model, top: &str) -> String {
    let mut out = Vec::new();
    let mut ids: Vec<&TypeInfo> = m.types.iter().collect();
    ids.sort_by(|a, b| a.id.cmp(&b.id));
    for t in ids {
        let d = &t.decl;
        let mut head = format!("{} <<{}>>", short(&t.id, top), d.stereotype());
        if d.is_abstract {
            head.push_str(" abstract");
        }
        if !d.generics.is_empty() {
            head.push_str(&format!(" <{}>", d.generics.join(", ")));
        }
        if let Some(a) = &d.alias_of {
            head.push_str(&format!(" = {a}"));
        }
        if !d.supertraits.is_empty() {
            head.push_str(&format!(" : {}", d.supertraits.join(", ")));
        }
        out.push(head);
        for f in &d.fields {
            out.push(format!("  {} {}: {}", vis(&f.vis), f.name, f.ty));
        }
        for v in &d.variants {
            out.push(format!("  variant {}", v.name));
        }
        for mm in &d.methods {
            out.push(meth_line(mm));
        }
        for (mm, _) in &t.methods {
            out.push(meth_line(mm));
        }
        for i in &t.impls {
            out.push(format!("  impl {}", i.trait_ty));
        }
    }
    out.push("--".into());
    let mut rels: Vec<String> = m
        .relations
        .iter()
        .map(|r| {
            format!(
                "{} -{:?}-> {}{}{}",
                short(&r.from, top),
                r.kind,
                short(&r.to, top),
                r.role
                    .as_ref()
                    .map(|x| format!(" .{x}"))
                    .unwrap_or_default(),
                r.multiplicity
                    .as_ref()
                    .map(|x| format!(" [{x}]"))
                    .unwrap_or_default(),
            )
        })
        .collect();
    rels.sort();
    out.extend(rels);
    out.push("--".into());
    let deps: BTreeSet<String> = m
        .module_deps
        .iter()
        .map(|d| format!("{} => {}", short(&d.from, top), short(&d.to, top)))
        .collect();
    out.extend(deps);
    out.join("\n")
}

/// Prints the dump of a fixture (`DUMP=1 cargo test ... dump_fixture`).
#[test]
#[ignore = "tool: prints the model dump of a fixture (FX_LANG, FX_NAME)"]
fn dump_fixture() {
    let (Ok(lang), Ok(name)) = (std::env::var("FX_LANG"), std::env::var("FX_NAME")) else {
        return;
    };
    let pm = scan(&lang, &name);
    println!("{}", dump(&pm.model, &name));
    println!("PROBLEMS {:?}", pm.problem_files());
}

/// Compares two dumps line by line, showing the difference.
pub(super) fn same(actual: &str, expected: &str) {
    let a: Vec<&str> = actual.lines().map(str::trim_end).collect();
    let e: Vec<&str> = expected.trim().lines().map(str::trim_end).collect();
    if a != e {
        let sa: BTreeSet<&str> = a.iter().copied().collect();
        let se: BTreeSet<&str> = e.iter().copied().collect();
        let extra: Vec<&&str> = sa.difference(&se).collect();
        let missing: Vec<&&str> = se.difference(&sa).collect();
        panic!(
            "model differs\nEXTRA (produced, not expected):\n{}\nMISSING (expected, not produced):\n{}\n\nFULL:\n{actual}",
            extra
                .iter()
                .map(|s| format!("  {s}"))
                .collect::<Vec<_>>()
                .join("\n"),
            missing
                .iter()
                .map(|s| format!("  {s}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
}

/// The hand-checked model of a fixture project, kept in
/// `tests/fixtures/uml/<lang>/<name>.expected` (`BLESS=1` rewrites it for review).
fn golden(lang: &str, name: &str) {
    let pm = scan(lang, name);
    assert!(pm.problem_files().is_empty(), "{:?}", pm.problem_files());
    let actual = dump(&pm.model, name);
    let path = fixture_root(lang, name).with_extension("expected");
    if std::env::var("BLESS").is_ok() {
        std::fs::write(&path, format!("{actual}\n")).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    same(&actual, &expected);
}

#[test]
fn python_kitchen_sink_model() {
    golden("python", "kitchen");
}
#[test]
fn python_event_bus_model() {
    golden("python", "eventbus");
}
#[test]
fn python_plugin_system_model() {
    golden("python", "plugins");
}
#[test]
fn python_document_visitor_model() {
    golden("python", "docmodel");
}
#[test]
fn go_kitchen_sink_model() {
    golden("go", "kitchen");
}
#[test]
fn go_pubsub_model() {
    golden("go", "pubsub");
}
#[test]
fn go_plugin_system_model() {
    golden("go", "plugins");
}
#[test]
fn cpp_kitchen_sink_model() {
    golden("cpp", "kitchen");
}
#[test]
fn cpp_signals_model() {
    golden("cpp", "signals");
}
#[test]
fn cpp_plugin_system_model() {
    golden("cpp", "plugins");
}
#[test]
fn cpp_document_visitor_model() {
    golden("cpp", "docs");
}

// ---- small, targeted ground truths ---------------------------------------------

fn has(m: &Model, from: &str, kind: RelKind, to: &str) -> bool {
    m.relations.iter().any(|r| {
        r.kind == kind
            && r.from.ends_with(&format!("::{from}"))
            && r.to.ends_with(&format!("::{to}"))
    })
}

fn find<'a>(m: &'a Model, name: &str) -> &'a TypeInfo {
    m.find_by_name(name)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("no {name}"))
}

fn field_ty(m: &Model, ty: &str, field: &str) -> String {
    find(m, ty)
        .decl
        .fields
        .iter()
        .find(|f| f.name == field)
        .map(|f| f.ty.clone())
        .unwrap_or_else(|| panic!("no {ty}.{field}"))
}

fn method_count(m: &Model, ty: &str, name: &str) -> usize {
    let t = find(m, ty);
    t.methods
        .iter()
        .map(|(x, _)| x)
        .chain(t.decl.methods.iter())
        .filter(|x| x.name == name)
        .count()
}

#[test]
fn python_protocols_are_realized_explicitly_and_by_shape() {
    let m = scan_files(
        "python",
        "proto",
        &[(
            "a.py",
            r#"from typing import Protocol
class Drawable(Protocol):
    def draw(self, c) -> None: ...
class Sized(Protocol):
    def size(self) -> int: ...
class Circle(Drawable):
    def draw(self, c): ...
class Duck:
    def draw(self, c): ...
    def other(self): ...
class Mute:
    def speak(self): ...
class Sub(Duck):
    pass
"#,
        )],
    );
    assert!(
        has(&m, "Circle", RelKind::Realization, "Drawable"),
        "an explicit protocol base realizes"
    );
    assert!(!has(&m, "Circle", RelKind::Generalization, "Drawable"));
    assert!(
        has(&m, "Duck", RelKind::Realization, "Drawable"),
        "a class with the protocol's methods realizes it"
    );
    assert!(
        has(&m, "Sub", RelKind::Realization, "Drawable"),
        "inherited methods count"
    );
    assert!(!has(&m, "Mute", RelKind::Realization, "Drawable"));
    assert!(
        !m.relations.iter().any(|r| r.to.ends_with("::Sized")),
        "nobody has size()"
    );
}

#[test]
fn python_names_types_and_members_as_written() {
    let m = scan_files(
        "python",
        "members",
        &[(
            "m.py",
            r#"from typing import ClassVar, Optional, Union, overload
class A: pass
class B: pass
class C:
    __slots__ = ()
    count: ClassVar[int] = 0
    pair: tuple[A, A]
    many: tuple[A, ...]
    either: A | B
    maybe: Optional[Union[A, B]] = None
    items: list[A] | None = None
    ok = True
    def __init__(self) -> None:
        self.n = 0
    def f(self) -> None: ...
    def g(self) -> list[A] | None: ...
    @overload
    def h(self, x: int) -> int: ...
    @overload
    def h(self, x: str) -> str: ...
    def h(self, x): ...
class Stack[T]:
    pass
type Pairs = list[A]
"#,
        )],
    );
    assert_eq!(
        field_ty(&m, "C", "count"),
        "int",
        "ClassVar is not a holder"
    );
    assert_eq!(field_ty(&m, "C", "pair"), "[A; 2]");
    assert_eq!(field_ty(&m, "C", "many"), "Vec<A>");
    assert_eq!(field_ty(&m, "C", "either"), "Union<A, B>");
    assert_eq!(field_ty(&m, "C", "maybe"), "Option<Union<A, B>>");
    assert_eq!(field_ty(&m, "C", "items"), "Option<Vec<A>>");
    assert_eq!(field_ty(&m, "C", "ok"), "bool");
    assert_eq!(field_ty(&m, "C", "n"), "int");
    assert!(
        find(&m, "C")
            .decl
            .fields
            .iter()
            .all(|f| f.name != "__slots__")
    );
    let c = find(&m, "C");
    let init = c
        .methods
        .iter()
        .find(|(x, _)| x.name == "__init__")
        .unwrap();
    assert_eq!(init.0.vis, Visibility::Public, "dunder methods are public");
    assert_eq!(init.0.ret, None, "-> None is no result");
    assert_eq!(method_count(&m, "C", "h"), 1, "overloads are one method");
    assert!(has(&m, "C", RelKind::Composition, "B"));
    assert!(has(&m, "C", RelKind::Composition, "A"));
    assert_eq!(find(&m, "Stack").decl.generics, ["T"]);
    assert_eq!(find(&m, "Pairs").decl.alias_of.as_deref(), Some("Vec<A>"));
    assert!(has(&m, "Pairs", RelKind::Dependency, "A"));
}

#[test]
fn python_relative_imports_in_a_package_init_are_its_own() {
    let m = scan_files(
        "python",
        "pk",
        &[
            (
                "pkg/__init__.py",
                "from .core import Engine\nfrom . import util\n",
            ),
            ("pkg/core.py", "class Engine:\n    pass\n"),
            (
                "pkg/util.py",
                "from .core import Engine\nfrom ..other import X\n",
            ),
        ],
    );
    let dep = |a: &str, b: &str| {
        m.module_deps
            .iter()
            .any(|d| d.from.ends_with(a) && d.to.ends_with(b))
    };
    assert!(dep("pk::pkg", "pk::pkg::core"), "{:?}", m.module_deps);
    assert!(dep("pk::pkg::util", "pk::pkg::core"));
}

#[test]
fn go_skips_tests_names_std_types_and_resolves_packages() {
    let m = scan_files(
        "go",
        "gx",
        &[
            ("go.mod", "module example.com/gx\n"),
            (
                "a/a.go",
                "package a\nimport \"io\"\ntype Closer interface { io.Closer; Flush() error }\ntype Plugin struct{}\n",
            ),
            ("a/a_test.go", "package a\ntype helper struct{}\n"),
            (
                "b/b.go",
                "package b\nimport (\n\t\"example.com/gx/a\"\n\t\"sync\"\n)\ntype Plugin struct{ p a.Plugin; mu sync.Mutex; arr [3]a.Plugin; ch chan a.Plugin }\ntype Mutex struct{}\ntype Num interface { ~int | ~int64 }\n",
            ),
        ],
    );
    assert!(
        m.find_by_name("helper").is_empty(),
        "_test.go is not the package's"
    );
    assert!(
        !has(&m, "Closer", RelKind::Generalization, "Closer"),
        "io.Closer is not the project's Closer"
    );
    // `a.Plugin` is package a's, not b's own `Plugin`.
    let rel = m
        .relations
        .iter()
        .filter(|r| r.from.ends_with("b::Plugin"))
        .collect::<Vec<_>>();
    let to_a = |role: &str| {
        rel.iter()
            .find(|r| r.to.ends_with("a::Plugin") && r.role.as_deref() == Some(role))
    };
    assert!(to_a("p").is_some(), "{rel:?}");
    assert_eq!(
        to_a("arr").and_then(|r| r.multiplicity.as_deref()),
        Some("3"),
        "{rel:?}"
    );
    assert!(to_a("ch").is_some(), "{rel:?}");
    assert!(
        !rel.iter().any(|r| r.to.ends_with("::Mutex")),
        "sync.Mutex is not b's Mutex: {rel:?}"
    );
    assert!(
        find(&m, "Num").decl.supertraits.is_empty(),
        "a constraint union is no generalization"
    );
}

#[test]
fn go_interfaces_are_satisfied_implicitly_by_method_sets() {
    let m = scan_files(
        "go",
        "impl",
        &[(
            "p/p.go",
            "package p
type Reader interface { Read(b []byte) (int, error) }
type Named interface { Name() string }
type Both interface { Reader; Named }
type Base struct{}
func (b Base) Name() string { return \"\" }
type File struct{ Base }
func (f *File) Read(b []byte) (int, error) { return 0, nil }
type Wrong struct{}
func (w Wrong) Read() {}
type Fn func()
func (f Fn) Name() string { return \"\" }
type Kind int
const (
\tA Kind = iota
\tB
\tC
)
",
        )],
    );
    assert!(
        has(&m, "File", RelKind::Realization, "Reader"),
        "pointer receivers count"
    );
    assert!(
        has(&m, "File", RelKind::Realization, "Named"),
        "promoted through the embedded Base"
    );
    assert!(has(&m, "File", RelKind::Realization, "Both"));
    assert!(
        !has(&m, "Wrong", RelKind::Realization, "Reader"),
        "Read() has another signature"
    );
    assert!(
        has(&m, "Fn", RelKind::Realization, "Named"),
        "function types have methods too"
    );
    assert!(
        has(&m, "Both", RelKind::Generalization, "Reader"),
        "an embedded interface is a generalization"
    );
    assert!(!has(&m, "Base", RelKind::Realization, "Reader"));
    let k = find(&m, "Kind");
    assert_eq!(
        k.kind(),
        TypeKind::Enum,
        "iota constants make an enumeration"
    );
    assert_eq!(
        k.decl
            .variants
            .iter()
            .map(|v| v.name.as_str())
            .collect::<Vec<_>>(),
        ["A", "B", "C"]
    );
}

#[test]
fn go_defined_types_are_types_and_embedded_interfaces_are_realized() {
    let m = scan_files(
        "go",
        "def",
        &[(
            "p/p.go",
            "package p\ntype Topic string\ntype Msg struct{ T Topic; H Handler }\ntype Handler interface{ Handle(m *Msg) }\ntype Wrap struct{ Handler }\ntype Same = Msg\ntype User struct{ m Same }\n",
        )],
    );
    assert!(
        has(&m, "Msg", RelKind::Composition, "Topic"),
        "a defined type is its own type"
    );
    assert!(
        has(&m, "Wrap", RelKind::Realization, "Handler"),
        "embedding an interface satisfies it"
    );
    assert!(
        has(&m, "User", RelKind::Composition, "Msg"),
        "a true alias is another name"
    );
}

#[test]
fn cpp_reads_declarations_behind_macros() {
    let m = scan_files(
        "cpp",
        "mac",
        &[(
            "a.h",
            "#define EXPORT
#define Q_OBJECT
class Base {};
class EXPORT Foo : public Base {
  Q_OBJECT
public:
  Foo();
signals:
  void changed();
public slots:
  void reset();
};
struct __declspec(dllexport) Bar { int x; };
struct NODE head;
",
        )],
    );
    assert!(
        has(&m, "Foo", RelKind::Generalization, "Base"),
        "{:?}",
        m.relations
    );
    assert_eq!(method_count(&m, "Foo", "changed"), 1);
    assert_eq!(method_count(&m, "Foo", "reset"), 1);
    assert_eq!(find(&m, "Bar").decl.fields.len(), 1);
}

#[test]
fn cpp_header_declarations_and_source_definitions_are_one_method() {
    let m = scan_files(
        "cpp",
        "merge",
        &[
            (
                "a.h",
                "class A {\npublic:\n  A();\n  virtual int f(int x) const = 0;\n  static int s();\nprotected:\n  void g(const std::string& s);\n  template <typename T> T as() const;\n  void over(int); void over(double);\n};\n",
            ),
            (
                "a.cpp",
                "#include \"a.h\"\nA::A() {}\nint A::f(int x) const { return 0; }\nint A::s() { return 1; }\nvoid A::g(const std::string& s) {}\nvoid A::over(int) {}\nvoid A::over(double) {}\n",
            ),
        ],
    );
    for (name, n) in [("A", 1), ("f", 1), ("s", 1), ("g", 1), ("as", 1)] {
        assert_eq!(method_count(&m, "A", name), n, "{name} once");
    }
    assert_eq!(method_count(&m, "A", "over"), 2, "overloads stay two");
    let a = find(&m, "A");
    let get = |n: &str| {
        a.methods
            .iter()
            .find(|(x, _)| x.name == n)
            .unwrap()
            .0
            .clone()
    };
    assert!(
        get("f").is_abstract,
        "the declaration's pure virtual survives its definition"
    );
    assert!(get("s").is_static());
    assert_eq!(
        get("g").vis,
        Visibility::Restricted("protected".into()),
        "the declaration's access wins"
    );
    assert!(!get("as").is_static(), "a member template is no static");
}

#[test]
fn cpp_members_typedefs_and_forward_declarations() {
    let m = scan_files(
        "cpp",
        "mem",
        &[(
            "a.h",
            "class Fwd;
struct Opt;
class Fwd { public: int x; };
struct Ops { int (*open)(const char*); void (*close)(int); Fwd* f; };
struct Color { unsigned char r, g, b; };
typedef struct node { int v; struct node* next; } node_t;
typedef struct { Fwd* f; } Anon;
typedef struct opaque opaque;
typedef unsigned long ulong;
using FwdPtr = std::shared_ptr<Fwd>;
struct Holder { FwdPtr p; node_t* n; enum Mode { A, B } mode; std::weak_ptr<Fwd> w; void take(const Fwd&); std::unique_ptr<Fwd> make(); };
",
        )],
    );
    assert_eq!(
        m.find_by_name("Fwd").len(),
        1,
        "a forward declaration is not a type"
    );
    assert!(m.find_by_name("Opt").is_empty());
    let ops = find(&m, "Ops");
    assert_eq!(
        ops.decl
            .fields
            .iter()
            .map(|f| f.name.as_str())
            .collect::<Vec<_>>(),
        ["open", "close", "f"],
        "function pointers are fields"
    );
    assert!(ops.methods.is_empty() && ops.decl.methods.is_empty());
    assert_eq!(find(&m, "Color").decl.fields.len(), 3, "r, g, b");
    assert_eq!(find(&m, "node_t").decl.alias_of.as_deref(), Some("node"));
    assert!(has(&m, "node", RelKind::Association, "node"));
    assert!(
        has(&m, "Holder", RelKind::Association, "node"),
        "through the typedef"
    );
    assert!(
        m.find_by_name("opaque").is_empty(),
        "typedef struct opaque opaque names nothing new"
    );
    assert!(
        m.find_by_name("ulong").is_empty(),
        "a typedef of a primitive is no type"
    );
    assert!(
        has(&m, "Holder", RelKind::Aggregation, "Fwd"),
        "through the using alias of shared_ptr"
    );
    assert!(
        has(&m, "Holder", RelKind::Association, "Fwd"),
        "weak_ptr and the reference parameter"
    );
    assert_eq!(field_ty(&m, "Holder", "mode"), "Mode");
    assert!(has(&m, "Anon", RelKind::Association, "Fwd"));
}

#[test]
fn cpp_includes_are_found_along_the_include_paths() {
    let m = scan_files(
        "cpp",
        "inc",
        &[
            ("include/lib/a.h", "#pragma once\nstruct A {};\n"),
            (
                "src/main.cpp",
                "#include \"lib/a.h\"\n#include <lib/a.h>\n#include <vector>\nstruct M { A a; };\n",
            ),
            ("src/sub/x.cpp", "#include \"../../include/lib/a.h\"\n"),
        ],
    );
    let dep = |a: &str, b: &str| {
        m.module_deps
            .iter()
            .any(|d| d.from.ends_with(a) && d.to.ends_with(b))
    };
    assert!(
        dep("inc::src::main", "inc::include::lib::a"),
        "{:?}",
        m.module_deps
    );
    assert!(
        dep("inc::src::sub::x", "inc::include::lib::a"),
        "{:?}",
        m.module_deps
    );
}

#[test]
fn nested_classes_of_one_name_are_all_kept() {
    let m = scan_files(
        "python",
        "nest",
        &[(
            "m.py",
            "class A:\n    class Meta:\n        ordering = 1\n    x: int\nclass B:\n    class Meta:\n        table = 'b'\n    def go(self): ...\n",
        )],
    );
    let metas: Vec<&str> = m
        .types
        .iter()
        .map(|t| t.decl.name.as_str())
        .filter(|n| n.ends_with("Meta"))
        .collect();
    assert_eq!(metas.len(), 2, "{metas:?}");
    assert!(
        metas.contains(&"Meta") && metas.contains(&"B.Meta"),
        "{metas:?}"
    );
    assert_eq!(
        find(&m, "B.Meta")
            .decl
            .fields
            .iter()
            .map(|f| f.name.as_str())
            .collect::<Vec<_>>(),
        ["table"]
    );
    let m = scan_files(
        "cpp",
        "nest",
        &[(
            "a.h",
            "class List { struct Node { int v; Node* next; }; Node* head; };\nclass Tree { struct Node { Node* l; Node* r; Tree* t; Node(); }; Node* root; };\n",
        )],
    );
    let nodes: Vec<&str> = m
        .types
        .iter()
        .map(|t| t.decl.name.as_str())
        .filter(|n| n.ends_with("Node"))
        .collect();
    assert_eq!(nodes.len(), 2, "{nodes:?}");
    let t = find(&m, "Tree::Node");
    assert_eq!(t.decl.fields.len(), 3);
    assert_eq!(method_count(&m, "Tree::Node", "Node"), 1);
    assert!(
        t.methods.iter().all(|(x, _)| x.ret.is_none()),
        "a constructor has no result"
    );
}

#[test]
fn the_implementations_of_an_interface_are_its_bases_users_and_their_subclasses() {
    let m = scan_files(
        "cpp",
        "impls",
        &[(
            "a.h",
            "class I { public: virtual void f() = 0; };\nclass A : public I { public: void f() override; };\nclass B : public A {};\nclass C { };\n",
        )],
    );
    let id = find(&m, "I").id.clone();
    let mut names: Vec<&str> = m
        .implementors(&id)
        .iter()
        .map(|t| t.decl.name.as_str())
        .collect();
    names.sort();
    assert_eq!(names, ["A", "B"], "B through A");
    assert!(has(&m, "A", RelKind::Realization, "I"));
    assert!(
        !has(&m, "B", RelKind::Realization, "I"),
        "B is drawn under A, not beside it"
    );
}

/// A project of hundreds of types is read whole, with every relation, and quickly.
#[test]
fn three_hundred_classes_per_language_keep_their_relations() {
    let (n_mod, per) = (20usize, 16usize);
    let total = n_mod * per;
    let t0 = std::time::Instant::now();
    // Python: a chain of bases in each module, a protocol and fields across modules.
    let mut py: Vec<(String, String)> = Vec::new();
    for k in 0..n_mod {
        let mut s = String::from("from typing import Protocol\n");
        if k > 0 {
            s.push_str(&format!("from .m{} import C{}_0\n", k - 1, k - 1));
        }
        s.push_str(&format!(
            "class P{k}(Protocol):\n    def run{k}(self) -> None: ...\n"
        ));
        for i in 0..per {
            let base = if i == 0 {
                String::new()
            } else {
                format!("(C{k}_{})", i - 1)
            };
            s.push_str(&format!("class C{k}_{i}{base}:\n    def __init__(self, x: int) -> None:\n        self.items: list[C{k}_0] = []\n"));
            if k > 0 && i == 0 {
                s.push_str(&format!("        self.prev: C{}_0 | None = None\n", k - 1));
            }
            s.push_str(&format!("    def run{k}(self) -> None: ...\n"));
        }
        py.push((format!("pkg/m{k}.py"), s));
    }
    let py_refs: Vec<(&str, &str)> = py.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    let m = scan_files("python", "big", &py_refs);
    assert_eq!(
        m.types.len(),
        total + n_mod,
        "{} classes and {} protocols",
        total,
        n_mod
    );
    assert!(has(&m, "C5_3", RelKind::Generalization, "C5_2"));
    assert!(has(&m, "C5_3", RelKind::Composition, "C5_0"));
    assert!(
        has(&m, "C5_0", RelKind::Association, "C4_0"),
        "an annotated reference is not owned"
    );
    assert!(
        has(&m, "C7_9", RelKind::Realization, "P7"),
        "structural realization of the module's protocol"
    );
    // Go: interfaces and structs across packages.
    let mut go: Vec<(String, String)> = vec![("go.mod".into(), "module example.com/big\n".into())];
    for k in 0..n_mod {
        let mut s = format!("package p{k}\n");
        if k > 0 {
            s.push_str(&format!("import \"example.com/big/p{}\"\n", k - 1));
        }
        s.push_str(&format!("type I{k} interface{{ Run{k}() }}\n"));
        for i in 0..per {
            s.push_str(&format!("type S{k}_{i} struct {{ items []S{k}_0\n"));
            if k > 0 && i == 0 {
                s.push_str(&format!("prev *p{}.S{}_0\n", k - 1, k - 1));
            }
            s.push_str(&format!("}}\nfunc (s *S{k}_{i}) Run{k}() {{}}\n"));
        }
        go.push((format!("p{k}/p.go"), s));
    }
    let go_refs: Vec<(&str, &str)> = go.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    let m = scan_files("go", "big", &go_refs);
    assert_eq!(m.types.len(), total + n_mod);
    assert!(has(&m, "S6_4", RelKind::Realization, "I6"));
    assert!(!has(&m, "S6_4", RelKind::Realization, "I5"));
    assert!(
        has(&m, "S6_0", RelKind::Association, "S5_0"),
        "{:?}",
        m.relations
            .iter()
            .filter(|r| r.from.ends_with("S6_0"))
            .collect::<Vec<_>>()
    );
    // C++: headers with namespaces, bases and members.
    let mut cpp: Vec<(String, String)> = Vec::new();
    for k in 0..n_mod {
        let mut s = String::from("#pragma once\n");
        if k > 0 {
            s.push_str(&format!("#include \"h{}.h\"\n", k - 1));
        }
        s.push_str(&format!(
            "namespace n{k} {{\nclass I{k} {{ public: virtual void run() = 0; }};\n"
        ));
        for i in 0..per {
            let base = if i == 0 {
                format!("public I{k}")
            } else {
                format!("public D{k}_{}", i - 1)
            };
            s.push_str(&format!("class D{k}_{i} : {base} {{ public: void run() override; std::vector<D{k}_0*> items; "));
            if k > 0 && i == 0 {
                s.push_str(&format!("std::shared_ptr<D{}_0> prev; ", k - 1));
            }
            s.push_str("};\n");
        }
        s.push_str("}\n");
        cpp.push((format!("h{k}.h"), s));
    }
    let cpp_refs: Vec<(&str, &str)> = cpp.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    let m = scan_files("cpp", "big", &cpp_refs);
    assert_eq!(m.types.len(), total + n_mod);
    assert!(has(&m, "D3_5", RelKind::Generalization, "D3_4"));
    assert!(has(&m, "D3_0", RelKind::Realization, "I3"));
    assert!(has(&m, "D3_0", RelKind::Aggregation, "D2_0"));
    let secs = t0.elapsed().as_secs_f64();
    assert!(secs < 20.0, "{secs:.1}s");
}

// ---- the class diagram's remaining model gaps ------------------------------------

#[test]
fn cpp_namespaces_title_their_types_and_keep_same_named_ones_apart() {
    let m = scan_files(
        "cpp",
        "nsq",
        &[
            (
                "shapes.h",
                "namespace a { class Shape {}; }\nnamespace b::c { class Shape {}; class Circle : public Shape { public: Shape* s; }; }\nclass Free {};\n",
            ),
            (
                "use.h",
                "#include \"shapes.h\"\nnamespace a { class User { public: Shape* s; }; }\n",
            ),
        ],
    );
    let names: BTreeSet<String> = m.types.iter().map(|t| t.decl.name.clone()).collect();
    let want: BTreeSet<String> = ["a::Shape", "b::c::Shape", "b::c::Circle", "Free", "a::User"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    assert_eq!(names, want);
    assert!(has(
        &m,
        "b::c::Circle",
        RelKind::Generalization,
        "b::c::Shape"
    ));
    assert!(has(&m, "b::c::Circle", RelKind::Association, "b::c::Shape"));
}

#[test]
fn cpp_crtp_base_is_the_base_template_never_the_derived_type() {
    let m = scan_files(
        "cpp",
        "crtp",
        &[(
            "n.h",
            "template <typename D, typename B = Root> class Impl : public B {};\nclass Root {};\nclass Inline : public Root {};\nclass Node : public Impl<Node> {};\nclass Text : public Impl<Text, Inline> {};\n",
        )],
    );
    assert_eq!(find(&m, "Node").decl.supertraits, ["Impl"]);
    assert_eq!(find(&m, "Text").decl.supertraits, ["Impl"]);
    assert!(has(&m, "Node", RelKind::Generalization, "Impl"));
    assert!(
        !m.relations.iter().any(|r| r.from == r.to),
        "{:?}",
        m.relations
    );
    assert!(!has(&m, "Node", RelKind::Generalization, "Node"));
}

#[test]
fn python_annotated_references_are_associations_and_constructed_parts_compositions() {
    let m = scan_files(
        "python",
        "own",
        &[(
            "own/m.py",
            "from dataclasses import dataclass, field\nfrom typing import Optional\nclass Engine: pass\nclass Wheel: pass\nclass Driver: pass\nclass Car:\n    engine: Engine\n    spare: Optional[Wheel] = None\n    wheels: list[Wheel] = field(default_factory=list)\n    built: Engine = field(default_factory=Engine)\n    def __init__(self, driver: Driver):\n        self.driver = driver\n        self.horn = Wheel()\n",
        )],
    );
    assert!(
        has(&m, "Car", RelKind::Association, "Engine"),
        "{:?}",
        m.relations
    );
    assert!(!has(&m, "Car", RelKind::Composition, "Driver"));
    assert!(has(&m, "Car", RelKind::Association, "Driver"));
    assert!(has(&m, "Car", RelKind::Composition, "Wheel"));
    assert!(has(&m, "Car", RelKind::Association, "Wheel"));
    assert_eq!(field_ty(&m, "Car", "spare"), "Option<&Wheel>");
    assert_eq!(field_ty(&m, "Car", "wheels"), "Vec<Wheel>");
    assert_eq!(field_ty(&m, "Car", "horn"), "Wheel");
}

#[test]
fn python_standard_library_imports_never_resolve_to_a_nested_project_package() {
    let m = scan_files(
        "python",
        "stdg",
        &[
            ("pkg/io/__init__.py", "class Buf: pass\n"),
            ("pkg/util.py", "class U: pass\n"),
            (
                "pkg/main.py",
                "from io import StringIO\nimport json\nfrom util import U\n",
            ),
        ],
    );
    let dep = |a: &str, b: &str| {
        m.module_deps
            .iter()
            .any(|d| d.from.ends_with(a) && d.to.ends_with(b))
    };
    assert!(!dep("pkg::main", "pkg::io"), "{:?}", m.module_deps);
    assert!(dep("pkg::main", "pkg::util"), "{:?}", m.module_deps);
}

#[test]
fn go_map_slice_and_pointer_aliases_depend_on_their_element_types() {
    let m = scan_files(
        "go",
        "gal",
        &[(
            "a/a.go",
            "package a\ntype Shape interface{ Area() float64 }\ntype Reg map[string]Shape\ntype Row []Shape\ntype Ref *Shape\ntype Name string\n",
        )],
    );
    assert!(
        has(&m, "Reg", RelKind::Dependency, "Shape"),
        "{:?}",
        m.relations
    );
    assert!(has(&m, "Row", RelKind::Dependency, "Shape"));
    assert!(has(&m, "Ref", RelKind::Dependency, "Shape"));
    assert!(!m.relations.iter().any(|r| r.from.ends_with("::Name")));
}
