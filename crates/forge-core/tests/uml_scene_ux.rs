//! What the class and module diagrams do for a reader who is not reading
//! Rust: the modules of a `src/` project, mutual dependencies that mean
//! something, summaries of unions and aliases, noise and notation of the
//! project's own language, supertraits outside the project, parallel
//! relations as one line, loops, the compact layout and module names.

use std::path::PathBuf;

use ccl::graphics::MonospaceMetrics;
use ccl::types::{Rect, Size};
use forge_core::designer::uml::diagram::LayoutMode;
use forge_core::designer::uml::modules::{MAX_MODULES, default_modules};
use forge_core::designer::uml::scene::{EdgeKind, Scene, class_scene, module_scene};
use forge_core::designer::uml::view::mark_color;
use forge_core::designer::uml::{DiagramDoc, DiagramKind, insight};
use forge_core::model::rust::RustFrontend;
use forge_core::model::{Model, ProjectModel, symbols};

fn metrics() -> MonospaceMetrics {
    MonospaceMetrics {
        cell: Size::new(7, 15),
    }
}

fn files_in(name: &str, files: &[(&str, &str)]) -> (PathBuf, Vec<PathBuf>) {
    let dir = std::env::temp_dir()
        .join(format!("umlux-{}-{name}", std::process::id()))
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    let mut all = Vec::new();
    for (p, text) in files {
        let path = dir.join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        all.push(path);
    }
    (dir, all)
}

fn project(name: &str, files: &[(&str, &str)], lang: &str) -> ProjectModel {
    let (dir, all) = files_in(name, files);
    ProjectModel::scan(&dir, symbols::frontend(lang).unwrap(), &all)
}

fn rust_project(name: &str, files: &[(&str, &str)]) -> ProjectModel {
    let (dir, all) = files_in(name, files);
    ProjectModel::scan(&dir, Box::new(RustFrontend), &all)
}

fn class_doc(m: &Model, lang: &str) -> DiagramDoc {
    let mut doc = DiagramDoc::new(DiagramKind::Class, "all");
    doc.lang = lang.into();
    for t in &m.types {
        doc.add(&t.id);
    }
    doc
}

fn node<'a>(s: &'a Scene, name: &str) -> &'a forge_core::designer::uml::scene::Node {
    s.nodes
        .iter()
        .find(|n| n.key.rsplit("::").next() == Some(name))
        .unwrap_or_else(|| panic!("no node {name}"))
}

fn rows(s: &Scene, name: &str, k: usize) -> Vec<String> {
    node(s, name)
        .compartments
        .get(k)
        .map(|c| c.iter().map(|r| r.text.clone()).collect())
        .unwrap_or_default()
}

fn modules_doc(m: &Model, krate: &str, lang: &str) -> DiagramDoc {
    let mut d = DiagramDoc::new(
        DiagramKind::Modules,
        if krate.is_empty() { "all" } else { krate },
    );
    d.lang = lang.into();
    d.auto_scope = true;
    d.elements = default_modules(m, krate).elements;
    d
}

fn overlap(a: Rect, b: Rect) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

// ---- 1. Module Dependencies of projects whose files sit in src/ ----------

const PY_FILES: &[(&str, &str)] = &[
    (
        "src/app.py",
        "from src import util\nfrom src.store import Store\n\nclass App:\n    def __init__(self):\n        self.store = Store()\n\n    def run(self):\n        util.helper()\n",
    ),
    ("src/util.py", "def helper():\n    return 1\n"),
    (
        "src/store.py",
        "from src.util import helper\n\nclass Store:\n    def __init__(self):\n        self.items = []\n\n    def add(self, x):\n        helper()\n",
    ),
];

#[test]
fn a_python_project_with_a_src_folder_draws_its_modules_and_imports() {
    let pm = project("srcpy", PY_FILES, "python");
    let m = &pm.model;
    let choice = default_modules(m, &m.modules[0].crate_name);
    assert!(
        choice.elements.len() >= 3,
        "{choice:?} of {:?}",
        m.modules.iter().map(|m| &m.path).collect::<Vec<_>>()
    );
    let doc = modules_doc(m, &m.modules[0].crate_name, "python");
    let s = module_scene(m, &doc, &metrics());
    let titles: Vec<&str> = s.nodes.iter().map(|n| n.title.as_str()).collect();
    for want in ["app", "util", "store"] {
        assert!(titles.contains(&want), "{titles:?}");
    }
    assert!(
        !s.edges.is_empty(),
        "the imports of app and store are drawn: {:?}",
        m.module_deps
    );
    let scope = insight::other_scope(m, &doc, &s).one_line();
    assert!(scope.contains("3 modules"), "{scope}");
}

#[test]
fn a_rust_crates_root_and_its_modules_are_drawn_and_mutual_use_is_marked_meaningfully() {
    let pm = rust_project(
        "cratey",
        &[
            ("Cargo.toml", "[package]\nname = \"cratey\"\n"),
            (
                "src/lib.rs",
                "pub mod a;\npub mod b;\npub mod c;\nuse crate::a::A;\npub fn root() -> A { A }\n",
            ),
            (
                "src/a.rs",
                "use crate::b::B;\npub struct A;\npub fn f(_b: B) {}\n",
            ),
            (
                "src/b.rs",
                "use crate::a::A;\npub struct B;\npub fn g(_a: A) {}\n",
            ),
            ("src/c.rs", "use crate::b::B;\npub struct C { pub b: B }\n"),
        ],
    );
    let m = &pm.model;
    let doc = modules_doc(m, "cratey", "rust");
    assert!(
        doc.elements.contains(&"cratey".to_string()),
        "the crate root is drawn: {:?}",
        doc.elements
    );
    let s = module_scene(m, &doc, &metrics());
    let key = |i: usize| s.nodes[i].key.rsplit("::").next().unwrap().to_string();
    let red: Vec<(String, String)> = s
        .edges
        .iter()
        .filter(|e| e.alert)
        .map(|e| (key(e.from), key(e.to)))
        .collect();
    // a <-> b import each other; c only uses b; the root only uses a.
    assert_eq!(red.len(), 2, "{red:?}");
    assert!(
        red.iter()
            .all(|(f, t)| ["a", "b"].contains(&f.as_str()) && ["a", "b"].contains(&t.as_str())),
        "{red:?}"
    );
    assert!(
        s.edges
            .iter()
            .any(|e| !e.alert && key(e.from) == "c" && key(e.to) == "b")
    );
    // The tooltip says what the mark means; the option hides it.
    let i = s.edges.iter().position(|e| e.alert).unwrap();
    assert!(
        s.edge_tip(i).contains("Mutual dependency"),
        "{}",
        s.edge_tip(i)
    );
    let mut off = doc.clone();
    off.options.mark_cycles = false;
    let s2 = module_scene(m, &off, &metrics());
    assert!(s2.edges.iter().all(|e| !e.alert) && s2.nodes.iter().all(|n| !n.alert));
    assert!(
        insight::other_scope(m, &off, &s2)
            .one_line()
            .contains("not marked")
    );
    let line = insight::other_scope(m, &doc, &s).one_line();
    assert!(line.contains("import each other"), "{line}");
}

#[test]
fn a_long_tangle_of_modules_marks_only_the_pairs_that_import_each_other() {
    let n = 10;
    let mut files: Vec<(String, String)> =
        vec![("Cargo.toml".into(), "[package]\nname = \"tangle\"\n".into())];
    let mut lib = String::new();
    for i in 0..n {
        lib.push_str(&format!("pub mod m{i};\n"));
        let mut text = format!(
            "use crate::m{}::T{};\npub struct T{i};\npub fn f{i}(_x: T{}) {{}}\n",
            (i + 1) % n,
            (i + 1) % n,
            (i + 1) % n
        );
        if i == 1 {
            text.push_str("use crate::m0::T0;\npub fn back(_x: T0) {}\n");
        }
        files.push((format!("src/m{i}.rs"), text));
    }
    files.push(("src/lib.rs".into(), lib));
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let pm = rust_project("tangle", &refs);
    let doc = modules_doc(&pm.model, "tangle", "rust");
    let s = module_scene(&pm.model, &doc, &metrics());
    let key = |i: usize| s.nodes[i].key.rsplit("::").next().unwrap().to_string();
    let mut red: Vec<(String, String)> = s
        .edges
        .iter()
        .filter(|e| e.alert)
        .map(|e| (key(e.from), key(e.to)))
        .collect();
    red.sort();
    assert_eq!(
        red,
        [
            ("m0".to_string(), "m1".to_string()),
            ("m1".to_string(), "m0".to_string())
        ],
        "{red:?}"
    );
    assert_eq!(s.nodes.iter().filter(|n| n.alert).count(), 2);
}

#[test]
fn more_than_sixty_modules_are_grouped_into_folders() {
    let mut files: Vec<(String, String)> =
        vec![("Cargo.toml".into(), "[package]\nname = \"big\"\n".into())];
    let mut lib = String::new();
    for g in 0..8 {
        lib.push_str(&format!("pub mod g{g};\n"));
        let mut modrs = String::new();
        for i in 0..10 {
            modrs.push_str(&format!("pub mod m{i};\n"));
            files.push((
                format!("src/g{g}/m{i}.rs"),
                format!("pub struct T{g}x{i};\n"),
            ));
        }
        files.push((format!("src/g{g}/mod.rs"), modrs));
    }
    files.push(("src/lib.rs".into(), lib));
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let pm = rust_project("big", &refs);
    let choice = default_modules(&pm.model, "big");
    assert!(choice.real > MAX_MODULES, "{}", choice.real);
    assert!(
        choice.elements.len() <= MAX_MODULES,
        "{}",
        choice.elements.len()
    );
    assert!(choice.folders > 0);
    let doc = modules_doc(&pm.model, "big", "rust");
    let s = module_scene(&pm.model, &doc, &metrics());
    let line = insight::other_scope(&pm.model, &doc, &s).one_line();
    assert!(line.contains("grouped"), "{line}");
}

// ---- 2. summaries of modules made of unions, aliases ---------------------

#[test]
fn a_module_of_unions_and_aliases_says_so() {
    let pm = project(
        "zigmod",
        &[
            (
                "src/main.zig",
                "const Shape = union(enum) { circle: f32, square: f32 };\nconst Err = error{ Bad, Worse };\nconst Id = u32;\n",
            ),
            ("src/other.zig", "pub fn f() void {}\n"),
        ],
        "zig",
    );
    let m = &pm.model;
    let doc = modules_doc(m, &m.modules[0].crate_name, "zig");
    let s = module_scene(m, &doc, &metrics());
    let main = s.nodes.iter().find(|n| n.title == "main").expect("main");
    let summary = &main.compartments[0][0].text;
    assert!(!summary.contains("no items"), "{summary}");
    assert!(summary.contains("union"), "{summary}");
    let listed: Vec<&str> = main
        .compartments
        .get(1)
        .map(|c| c.iter().map(|r| r.text.as_str()).collect())
        .unwrap_or_default();
    assert!(listed.contains(&"Shape"), "{listed:?}");
}

// ---- 3. noise by language ---------------------------------------------

#[test]
fn hide_noise_is_haskells_and_pythons_own() {
    let hs = project(
        "hsn",
        &[(
            "src/Shapes.hs",
            "module Shapes where\n\ndata Color = Red | Green deriving (Show, Eq, Ord, Enum)\ndata Tree a = Leaf | Node (Tree a) a (Tree a) deriving (Show, Functor, Foldable, Traversable)\n",
        )],
        "haskell",
    );
    let mut doc = class_doc(&hs.model, "haskell");
    let s = class_scene(&hs.model, &doc, &metrics());
    for n in &s.nodes {
        let tags = n.tags.clone().unwrap_or_default();
        assert!(
            !tags.contains("Show") && !tags.contains("Eq") && !tags.contains("Functor"),
            "{}: {tags}",
            n.title
        );
    }
    doc.options.hide_noise = false;
    let s = class_scene(&hs.model, &doc, &metrics());
    assert!(
        s.nodes
            .iter()
            .any(|n| n.tags.clone().unwrap_or_default().contains("Show")),
        "shown when asked: {:?}",
        s.nodes.iter().map(|n| &n.tags).collect::<Vec<_>>()
    );

    let py = project(
        "pyn",
        &[(
            "shop.py",
            "from abc import ABC\n\nclass Base(ABC):\n    pass\n\nclass Plain(object):\n    pass\n\nclass Thing(Base, Exception):\n    pass\n",
        )],
        "python",
    );
    let doc = class_doc(&py.model, "python");
    let s = class_scene(&py.model, &doc, &metrics());
    let tags = |n: &str| node(&s, n).tags.clone().unwrap_or_default();
    assert!(
        !tags("Base").contains("ABC") && !tags("Plain").contains("object"),
        "{:?} {:?}",
        tags("Base"),
        tags("Plain")
    );
    assert!(tags("Thing").contains("Exception"), "{}", tags("Thing"));
}

// ---- 4. typeclass supertraits outside the project ---------------------

#[test]
fn a_typeclass_box_names_its_supertraits_from_outside() {
    let pm = project(
        "hsc",
        &[(
            "src/Shapes.hs",
            "module Shapes where\n\nclass (Num a, Shape2 a) => Shape a where\n  area :: a -> Double\n\nclass Shape2 a where\n  name :: a -> String\n",
        )],
        "haskell",
    );
    let doc = class_doc(&pm.model, "haskell");
    let s = class_scene(&pm.model, &doc, &metrics());
    let tags = node(&s, "Shape").tags.clone().unwrap_or_default();
    assert!(tags.contains("extends Num"), "{tags}");
    assert!(
        !tags.contains("Shape2"),
        "the project's own supertraits are drawn as lines: {tags}"
    );
}

// ---- 5. parallel relations, loops -------------------------------------

const PARALLEL: &str = "pub struct Point;\npub struct Op { pub origin: Point, pub target: Point, pub via_point: Point, pub extra: Vec<Point> }
pub struct Pair { pub a: Point, pub b: Point }\npub struct Tree { pub left: Option<Box<Tree>>, pub right: Option<Box<Tree>> }\n";

#[test]
fn parallel_relations_are_one_line_with_a_counted_label_and_a_tooltip() {
    let pm = rust_project(
        "par",
        &[
            ("Cargo.toml", "[package]\nname = \"par\"\n"),
            ("src/lib.rs", PARALLEL),
        ],
    );
    let m = &pm.model;
    let s = class_scene(m, &class_doc(m, "rust"), &metrics());
    let op_point: Vec<_> = s
        .edges
        .iter()
        .filter(|e| s.nodes[e.from].title == "Op" && s.nodes[e.to].title == "Point")
        .collect();
    assert_eq!(
        op_point.len(),
        1,
        "four fields of one type are one line: {:?}",
        s.edges
    );
    let many = op_point[0];
    assert_eq!(many.parts.len(), 4);
    assert_eq!(
        many.label.as_deref(),
        Some("4 relations"),
        "too long to name: {:?}",
        many.label
    );
    let i = s.edges.iter().position(|e| std::ptr::eq(e, many)).unwrap();
    let tip = s.edge_tip(i);
    for role in ["origin", "target", "via_point", "extra (*)"] {
        assert!(tip.contains(role), "{tip}");
    }
    // Few and short: named.
    let pair: Vec<_> = s
        .edges
        .iter()
        .filter(|e| s.nodes[e.from].title == "Pair")
        .collect();
    assert_eq!(pair.len(), 1);
    assert_eq!(pair[0].label.as_deref(), Some("a, b"));
    // The tree's two self-references are one loop.
    let loops: Vec<_> = s.edges.iter().filter(|e| e.from == e.to).collect();
    assert_eq!(loops.len(), 1, "{loops:?}");
    assert_eq!(loops[0].label.as_deref(), Some("left, right"));
    // A loop leaves the box at its right and comes back to it, outside it.
    let routes = s.routes();
    let k = s.edges.iter().position(|e| e.from == e.to).unwrap();
    let r = s.nodes[s.edges[k].from].rect();
    assert!(
        routes[k].len() >= 5,
        "a loop with turned corners: {:?}",
        routes[k]
    );
    assert!(
        routes[k]
            .iter()
            .skip(1)
            .take(routes[k].len() - 2)
            .all(|p| p.x > r.right)
    );
    assert!(
        s.bounds().right > r.right + 20,
        "the bounds include the loop"
    );
}

#[test]
fn a_generalization_and_a_composition_between_one_pair_do_not_overlap() {
    let src = "pub struct Button;\npub struct Window { pub child: Button }\npub trait Widget {}\nimpl Widget for Window {}\nimpl Widget for Button {}\n";
    let pm = rust_project(
        "gc",
        &[
            ("Cargo.toml", "[package]\nname = \"gc\"\n"),
            ("src/lib.rs", src),
        ],
    );
    let m = &pm.model;
    let mut doc = class_doc(m, "rust");
    // Make the pair a generalization and a composition by hand.
    let mut s = class_scene(m, &doc, &metrics());
    let (w, b) = (
        s.index_of("gc::Window").unwrap(),
        s.index_of("gc::Button").unwrap(),
    );
    s.edges.push(forge_core::designer::uml::scene::Edge::new(
        w,
        b,
        EdgeKind::Generalization,
    ));
    let routes = s.routes();
    let n = s.edges.len();
    let comp = s
        .edges
        .iter()
        .position(|e| e.kind == EdgeKind::Composition)
        .unwrap();
    let gen_ = n - 1;
    // No segment of one lies on a segment of the other.
    for sa in routes[comp].windows(2) {
        for sb in routes[gen_].windows(2) {
            let same_line = (sa[0].x == sa[1].x
                && sb[0].x == sb[1].x
                && sa[0].x == sb[0].x
                && sa[0].y.max(sa[1].y).min(sb[0].y.max(sb[1].y))
                    > sa[0].y.min(sa[1].y).max(sb[0].y.min(sb[1].y)))
                || (sa[0].y == sa[1].y
                    && sb[0].y == sb[1].y
                    && sa[0].y == sb[0].y
                    && sa[0].x.max(sa[1].x).min(sb[0].x.max(sb[1].x))
                        > sa[0].x.min(sa[1].x).max(sb[0].x.min(sb[1].x)));
            assert!(
                !same_line,
                "{:?} and {:?} run along each other",
                routes[comp], routes[gen_]
            );
        }
    }
    doc.options.show_dependencies = false;
}

// ---- 6. method dependencies --------------------------------------------

#[test]
fn a_diagram_without_relations_says_when_method_dependencies_would_add_some() {
    let pm = rust_project(
        "rdeps",
        &[
            ("Cargo.toml", "[package]\nname = \"rdeps\"\n"),
            (
                "src/lib.rs",
                "pub struct Point { pub x: f32 }\npub struct Line { pub n: u8 }\nimpl Line {\n    pub fn len(&self, p: &Point) -> f32 { p.x }\n}\n",
            ),
        ],
    );
    let m = &pm.model;
    let mut doc = class_doc(m, "rust");
    let s = class_scene(m, &doc, &metrics());
    // A method that only takes the other type is not a relation of the model.
    assert!(s.edges.is_empty(), "{:?}", s.edges.len());
    let hidden = insight::hidden_dependencies(m, &doc);
    assert!(hidden > 0, "the method uses the other type");
    let line = insight::class_scope(m, &doc, &s, "module").one_line();
    assert!(line.contains("method dependencies exist"), "{line}");
    doc.options.show_dependencies = true;
    assert_eq!(insight::hidden_dependencies(m, &doc), 0);
}

// ---- 7. notation -------------------------------------------------------

#[test]
fn field_types_are_written_in_the_languages_own_notation() {
    let hs = project(
        "hsnot",
        &[(
            "src/Shapes.hs",
            "module Shapes where\n\ndata Circle = Circle { radius :: Double }\ndata Group = Group { members :: [Circle], style :: Maybe Circle, onDraw :: Circle -> IO () }\n",
        )],
        "haskell",
    );
    let s = class_scene(&hs.model, &class_doc(&hs.model, "haskell"), &metrics());
    assert_eq!(
        rows(&s, "Group", 0),
        [
            "members: [Circle]",
            "style: Maybe Circle",
            "onDraw: Circle -> IO ()"
        ]
    );
    // The same model in Rust's words when no language is told.
    let s = class_scene(&hs.model, &class_doc(&hs.model, ""), &metrics());
    assert_eq!(rows(&s, "Group", 0)[0], "members: Vec<Circle>");

    let py = project(
        "pynot",
        &[(
            "shop.py",
            "class Item:\n    pass\n\nclass Cart:\n    def __init__(self):\n        self.items: list[Item] = []\n        self.owner: Item | None = None\n",
        )],
        "python",
    );
    let s = class_scene(&py.model, &class_doc(&py.model, "python"), &metrics());
    let r = rows(&s, "Cart", 0);
    assert!(r.iter().any(|t| t.contains("list[Item]")), "{r:?}");
    assert!(
        r.iter()
            .all(|t| !t.contains("Vec<") && !t.contains("Option<")),
        "{r:?}"
    );
}

// ---- 8. big diagrams ---------------------------------------------------

fn ring_project(n: usize) -> ProjectModel {
    let mut src = String::new();
    for i in 0..n {
        src.push_str(&format!(
            "pub struct R{i} {{ pub next: Box<R{}>, pub name: String, pub value: u32 }}\n",
            (i + 1) % n
        ));
    }
    rust_project(
        "ring",
        &[
            ("Cargo.toml", "[package]\nname = \"ring\"\n"),
            ("src/lib.rs", &src),
        ],
    )
}

fn bounds_of(s: &Scene) -> (f64, f64) {
    let b = s.bounds();
    (b.width() as f64, b.height() as f64)
}

#[test]
fn a_ring_of_twelve_classes_is_wrapped_to_the_window_not_one_column() {
    let pm = ring_project(12);
    let m = &pm.model;
    let mut doc = class_doc(m, "rust");
    doc.aspect = 1.5;
    doc.options.layout = LayoutMode::Layered;
    let tall = class_scene(m, &doc, &metrics());
    let (w, h) = bounds_of(&tall);
    assert!(h > 3.0 * w, "the layered ring is a column: {w} x {h}");
    assert!(!tall.compact);
    // Auto chooses the compact layout for it.
    doc.options.layout = LayoutMode::Auto;
    let auto = class_scene(m, &doc, &metrics());
    let (w2, h2) = bounds_of(&auto);
    assert!(auto.compact);
    assert!(
        w2 / h2 > 0.8 && w2 / h2 < 3.0,
        "about the window's shape: {w2} x {h2}"
    );
    assert!(h2 < h / 2.0);
    for (i, a) in auto.nodes.iter().enumerate() {
        for b in &auto.nodes[i + 1..] {
            assert!(!overlap(a.rect(), b.rect()), "{} over {}", a.key, b.key);
        }
    }
    // A small diagram is never wrapped.
    let pm3 = ring_project(3);
    let small = class_scene(&pm3.model, &class_doc(&pm3.model, "rust"), &metrics());
    assert!(!small.compact);
    // A wide strip too: one trait with many implementations.
    let mut src = String::from("pub trait T {}\n");
    for i in 0..30 {
        src.push_str(&format!("pub struct I{i};\nimpl T for I{i} {{}}\n"));
    }
    let pm = rust_project(
        "wide",
        &[
            ("Cargo.toml", "[package]\nname = \"wide\"\n"),
            ("src/lib.rs", &src),
        ],
    );
    let mut d = class_doc(&pm.model, "rust");
    d.aspect = 1.5;
    d.options.layout = LayoutMode::Layered;
    let (w, h) = bounds_of(&class_scene(&pm.model, &d, &metrics()));
    d.options.layout = LayoutMode::Auto;
    let (w2, h2) = bounds_of(&class_scene(&pm.model, &d, &metrics()));
    assert!(w / h > 3.0 && w2 / h2 < 3.0, "{w}x{h} -> {w2}x{h2}");
}

// ---- 9. Python module names --------------------------------------------

#[test]
fn a_python_module_reads_without_the_project_prefix_or_the_repeated_file_name() {
    let pm = project(
        "py",
        &[
            (
                "shop/models/models.py",
                "class Item:\n    pass\n\nclass Order:\n    def __init__(self):\n        self.item = Item()\n",
            ),
            (
                "shop/cart.py",
                "from shop.models.models import Item\n\nclass Cart:\n    def __init__(self):\n        self.item = Item()\n",
            ),
        ],
        "python",
    );
    let doc = class_doc(&pm.model, "python");
    let s = class_scene(&pm.model, &doc, &metrics());
    let titles: Vec<&str> = s.groups.iter().map(|g| g.0.as_str()).collect();
    assert!(
        titles.contains(&"shop.models") && titles.contains(&"shop.cart"),
        "{titles:?}"
    );
    assert!(titles.iter().all(|t| !t.starts_with("py")), "{titles:?}");
    // Identity stays the full path.
    assert!(
        s.nodes
            .iter()
            .any(|n| n.key.starts_with("py::shop::models::models::")),
        "{:?}",
        s.nodes.iter().map(|n| &n.key).collect::<Vec<_>>()
    );
    // The module diagram: the caption and the path above it.
    let md = modules_doc(&pm.model, &pm.model.modules[0].crate_name, "python");
    let ms = module_scene(&pm.model, &md, &metrics());
    let n = ms
        .nodes
        .iter()
        .find(|n| n.key.ends_with("models::models"))
        .expect("models");
    assert_eq!(n.title, "models");
    assert_eq!(n.tags.as_deref(), Some("shop"));
}

// ---- 10. legend, module titles and big Go diagrams -------------------------

#[test]
fn the_protected_mark_has_its_own_color_and_legend_entry() {
    assert_ne!(mark_color('#'), mark_color('-'));
    assert_ne!(mark_color('#'), mark_color('+'));
    assert_ne!(mark_color('#'), mark_color('~'));
    let marks: Vec<&str> = insight::LEGEND_MARKS.iter().map(|m| m.0).collect();
    assert_eq!(marks, ["+", "~", "#", "-"]);
}

#[test]
fn modules_with_one_last_segment_get_the_parent_in_the_title() {
    let pm = project(
        "modtitle",
        &[
            ("a/util/u.go", "package util\nfunc A() {}\n"),
            ("b/util/u.go", "package util\nfunc B() {}\n"),
            ("c/main.go", "package main\nfunc main() {}\n"),
        ],
        "go",
    );
    let m = &pm.model;
    let mut d = DiagramDoc::new(DiagramKind::Modules, "all");
    d.lang = "go".into();
    d.auto_scope = true;
    d.elements = default_modules(m, "").elements;
    if d.elements.len() < 2 {
        d.elements = m.modules.iter().map(|x| x.path.clone()).collect();
    }
    let s = module_scene(m, &d, &metrics());
    let utils: Vec<&str> = s
        .nodes
        .iter()
        .map(|n| n.title.as_str())
        .filter(|t| t.ends_with("util"))
        .collect();
    assert_eq!(utils.len(), 2, "both util modules are drawn: {utils:?}");
    let set: std::collections::BTreeSet<&&str> = utils.iter().collect();
    assert_eq!(set.len(), utils.len(), "titles must differ: {utils:?}");
}

#[test]
fn a_big_diagram_fits_the_window_and_no_line_runs_round_the_whole_drawing() {
    let mut src = String::from("package p\n");
    for i in 0..30 {
        src.push_str(&format!(
            "type T{i} struct {{ next *T{} ; other *T{} }}\n",
            (i + 1) % 30,
            (i * 7 + 3) % 30
        ));
    }
    let pm = project("big", &[("p/p.go", &src)], "go");
    let mut doc = class_doc(&pm.model, "go");
    doc.view_size = (1100, 700);
    let s = class_scene(&pm.model, &doc, &metrics());
    let b = s.bounds();
    let zoom = ((1100 - 32) as f64 / b.width() as f64).min((700 - 32) as f64 / b.height() as f64);
    assert!(zoom >= 0.45, "fit zoom {zoom} for {b:?}");
    let wide = b.inflate(40, 40);
    for (k, r) in s.routes().iter().enumerate() {
        for p in r {
            assert!(
                p.x >= wide.left && p.x <= wide.right && p.y >= wide.top && p.y <= wide.bottom,
                "route {k} leaves the drawing: {p:?} {b:?}"
            );
        }
    }
}
