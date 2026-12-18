//! The class and module diagrams of Zig, Nim, Haskell, OCaml, TypeScript, Go
//! and C++ projects: the scene (boxes, stereotypes, member rows, relations) against
//! what the hand-written sources say.

use std::collections::BTreeSet;
use std::path::PathBuf;

use ccl::graphics::MonospaceMetrics;
use ccl::types::Size;
use forge_core::designer::uml::notation::render_type;
use forge_core::designer::uml::scene::{EdgeKind, Scene, class_scene, module_scene};
use forge_core::designer::uml::{DiagramDoc, DiagramKind};
use forge_core::model::{Model, ProjectModel, symbols};

fn metrics() -> MonospaceMetrics {
    MonospaceMetrics {
        cell: Size::new(7, 15),
    }
}

fn project(name: &str, files: &[(&str, &str)], lang: &str) -> ProjectModel {
    let dir = std::env::temp_dir()
        .join(format!("umlscenelang-{}-{name}", std::process::id()))
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    let mut all: Vec<PathBuf> = Vec::new();
    for (p, text) in files {
        let path = dir.join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        all.push(path);
    }
    ProjectModel::scan(&dir, symbols::frontend(lang).unwrap(), &all)
}

fn class_doc(m: &Model) -> DiagramDoc {
    let mut doc = DiagramDoc::new(DiagramKind::Class, "all");
    for t in &m.types {
        doc.add(&t.id);
    }
    doc
}

fn class_doc_of(m: &Model, lang: &str) -> DiagramDoc {
    let mut doc = class_doc(m);
    doc.lang = lang.into();
    doc
}

type EdgeRow = (String, String, EdgeKind, Option<String>, Option<String>);

fn edges(s: &Scene) -> Vec<EdgeRow> {
    let short = |k: &str| k.rsplit("::").next().unwrap_or(k).to_string();
    // A merged line (several roles between two boxes) reads as its parts.
    let mut v: Vec<EdgeRow> = s
        .edges
        .iter()
        .flat_map(|e| {
            let row = |l: Option<String>, m: Option<String>| {
                (
                    short(&s.nodes[e.from].key),
                    short(&s.nodes[e.to].key),
                    e.kind,
                    l,
                    m,
                )
            };
            if e.parts.len() >= 2 {
                e.parts
                    .iter()
                    .map(|(l, m)| row(l.clone(), m.clone()))
                    .collect::<Vec<_>>()
            } else {
                vec![row(e.label.clone(), e.multiplicity.clone())]
            }
        })
        .collect();
    v.sort();
    v
}

fn has(s: &Scene, from: &str, to: &str, kind: EdgeKind, label: Option<&str>, mult: Option<&str>) {
    let all = edges(s);
    assert!(
        all.iter().any(|e| e.0 == from
            && e.1 == to
            && e.2 == kind
            && e.3.as_deref() == label
            && e.4.as_deref() == mult),
        "missing {from} {kind:?} {to} [{label:?} {mult:?}] in {all:#?}"
    );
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

/// No dangling or repeated edge, no overlapping boxes.
fn assert_sound(s: &Scene) {
    let mut seen = BTreeSet::new();
    for e in &s.edges {
        assert!(
            e.from < s.nodes.len() && e.to < s.nodes.len(),
            "dangling {e:?}"
        );
        assert!(
            seen.insert((e.from, e.to, e.kind, e.label.clone())),
            "duplicate edge {:?}",
            e
        );
    }
    for (i, a) in s.nodes.iter().enumerate() {
        assert!(a.size.cx > 0 && a.size.cy > 0, "{} has no size", a.key);
        for b in &s.nodes[i + 1..] {
            let (ra, rb) = (a.rect(), b.rect());
            assert!(
                !(ra.left < rb.right
                    && rb.left < ra.right
                    && ra.top < rb.bottom
                    && rb.top < ra.bottom),
                "boxes overlap: {} and {}",
                a.key,
                b.key
            );
        }
    }
}

#[test]
fn haskell_scene_typeclasses_instances_and_records() {
    let pm = project(
        "hs",
        &[
            (
                "src/Shapes.hs",
                "module Shapes (Shape (..), Circle (..), Group (..), Style (..)) where\n\nclass (Show a) => Shape a where\n  area :: a -> Double\n  name :: a -> String\n  describe :: a -> String\n  describe s = name s\n\ndata Style = Plain | Fancy { color :: String, width :: Int }\n\nnewtype Circle = Circle { radius :: Double } deriving (Show, Eq)\n\ndata Group = Group { members :: [Circle], style :: Maybe Style, byName :: Map String Circle, onDraw :: Circle -> IO () }\n\ninstance Shape Circle where\n  area (Circle r) = r\n  name _ = \"circle\"\n",
            ),
            (
                "app/Main.hs",
                "module Main (main) where\nimport Shapes\nmain :: IO ()\nmain = return ()\n",
            ),
        ],
        "haskell",
    );
    let m = &pm.model;
    let s = class_scene(m, &class_doc(m), &metrics());
    assert_sound(&s);
    assert_eq!(s.nodes.len(), 4);
    assert_eq!(node(&s, "Shape").stereotype.as_deref(), Some("typeclass"));
    assert_eq!(node(&s, "Shape").template.as_deref(), Some("a"));
    assert_eq!(
        rows(&s, "Shape", 0),
        [
            "area(a0: a): Double",
            "name(a0: a): String",
            "describe(a0: a): String"
        ]
    );
    let shape = node(&s, "Shape");
    // The required methods are italic; the one with a default is not.
    let italic: Vec<bool> = shape.compartments[0].iter().map(|r| r.italic).collect();
    assert_eq!(italic, [true, true, false]);
    assert_eq!(node(&s, "Circle").stereotype.as_deref(), Some("newtype"));
    assert_eq!(rows(&s, "Circle", 0), ["radius: Double"]);
    assert_eq!(
        rows(&s, "Style", 0),
        ["Plain", "Fancy { color: String, width: Int }"]
    );
    assert_eq!(
        rows(&s, "Group", 0),
        [
            "members: Vec<Circle>",
            "style: Option<Style>",
            "byName: HashMap<String, Circle>",
            "onDraw: fn(Circle) -> IO<()>"
        ]
    );
    has(&s, "Circle", "Shape", EdgeKind::Realization, None, None);
    has(
        &s,
        "Group",
        "Circle",
        EdgeKind::Composition,
        Some("members"),
        Some("*"),
    );
    has(
        &s,
        "Group",
        "Style",
        EdgeKind::Composition,
        Some("style"),
        Some("0..1"),
    );
    has(
        &s,
        "Group",
        "Circle",
        EdgeKind::Composition,
        Some("byName"),
        Some("*"),
    );
    // `Show` is the class's superclass outside the project: no edge, no box.
    // (The two roles of Group -> Circle are one line.)
    assert_eq!(s.edges.len(), 3, "{:?}", edges(&s));
    // The module diagram: Main uses Shapes.
    let mut md = DiagramDoc::new(DiagramKind::Modules, "modules");
    for mi in &m.modules {
        md.add(&mi.path);
    }
    let ms = module_scene(m, &md, &metrics());
    assert!(
        edges(&ms).iter().any(|e| e.0 == "Main" && e.1 == "Shapes"),
        "{:?}",
        edges(&ms)
    );
}

#[test]
fn zig_scene_generic_types_unions_errors_and_imports() {
    let pm = project(
        "zig",
        &[
            (
                "src/main.zig",
                "const std = @import(\"std\");\nconst geo = @import(\"geo.zig\");\npub const Err = error{ Oom, Bad };\npub const Shape = union(enum) { circle: f32, rect: Vec2, none };\npub fn Stack(comptime T: type) type {\n    return struct {\n        items: []T,\n        pub fn push(self: *@This(), v: T) !void {}\n    };\n}\npub const World = struct {\n    shapes: std.ArrayList(Shape),\n    origin: geo.Vec2,\n    next: ?*World = null,\n    stack: Stack(Entity),\n    pub fn add(self: *World, s: Shape) Err!void {}\n};\npub const Entity = struct { id: u32, pos: geo.Vec2 };\n",
            ),
            (
                "src/geo.zig",
                "pub const Vec2 = struct { x: f32 = 0, y: f32 = 0 };\n",
            ),
        ],
        "zig",
    );
    let m = &pm.model;
    let s = class_scene(m, &class_doc(m), &metrics());
    assert_sound(&s);
    assert_eq!(s.nodes.len(), 6);
    assert_eq!(node(&s, "Err").stereotype.as_deref(), Some("error set"));
    assert_eq!(rows(&s, "Err", 0), ["Oom", "Bad"]);
    assert_eq!(node(&s, "Shape").stereotype.as_deref(), Some("union(enum)"));
    assert_eq!(
        rows(&s, "Shape", 0),
        ["circle: f32", "rect: Vec2", "none: void"]
    );
    assert_eq!(node(&s, "Stack").template.as_deref(), Some("T"));
    assert_eq!(rows(&s, "Stack", 0), ["items: Vec<T>"]);
    assert_eq!(
        rows(&s, "World", 0),
        [
            "shapes: Vec<Shape>",
            "origin: Vec2",
            "next: Option<&World>",
            "stack: Stack<Entity>"
        ]
    );
    has(
        &s,
        "World",
        "Shape",
        EdgeKind::Composition,
        Some("shapes"),
        Some("*"),
    );
    has(
        &s,
        "World",
        "Vec2",
        EdgeKind::Composition,
        Some("origin"),
        Some("1"),
    );
    has(
        &s,
        "World",
        "World",
        EdgeKind::Association,
        Some("next"),
        Some("0..1"),
    );
    has(
        &s,
        "World",
        "Stack",
        EdgeKind::Composition,
        Some("stack"),
        Some("1"),
    );
    has(
        &s,
        "World",
        "Entity",
        EdgeKind::Composition,
        Some("stack"),
        Some("1"),
    );
    has(
        &s,
        "Entity",
        "Vec2",
        EdgeKind::Composition,
        Some("pos"),
        Some("1"),
    );
    has(
        &s,
        "Shape",
        "Vec2",
        EdgeKind::Composition,
        Some("rect"),
        Some("1"),
    );
    // Signatures are dependencies: drawn only when asked for.
    assert!(!edges(&s).iter().any(|e| e.2 == EdgeKind::Dependency));
    let mut with_deps = class_doc(m);
    with_deps.options.show_dependencies = true;
    let sd = class_scene(m, &with_deps, &metrics());
    has(&sd, "World", "Err", EdgeKind::Dependency, None, None);
    let mut md = DiagramDoc::new(DiagramKind::Modules, "modules");
    for mi in &m.modules {
        md.add(&mi.path);
    }
    let ms = module_scene(m, &md, &metrics());
    assert!(
        edges(&ms).iter().any(|e| e.0 == "main" && e.1 == "geo"),
        "{:?}",
        edges(&ms)
    );
}

#[test]
fn nim_scene_inheritance_variants_and_methods() {
    let pm = project(
        "nim",
        &[
            (
                "src/shapes.nim",
                "import ./geometry\ntype\n  Shape* = ref object of RootObj\n    name*: string\n    origin: Point\n    kids: seq[Shape]\n  Circle* = ref object of Shape\n    radius*: float\n  Kind = enum\n    kA, kB\n  Node = object\n    case kind: Kind\n    of kA: n: int\n    of kB: p: Point\nmethod area*(s: Shape): float {.base.} = 0.0\nmethod area*(c: Circle): float = 1.0\n",
            ),
            (
                "src/geometry.nim",
                "type Point* = object\n  x*, y*: float\n",
            ),
        ],
        "nim",
    );
    let m = &pm.model;
    let s = class_scene(m, &class_doc(m), &metrics());
    assert_sound(&s);
    assert_eq!(s.nodes.len(), 5);
    assert_eq!(node(&s, "Circle").stereotype.as_deref(), Some("ref object"));
    assert_eq!(
        rows(&s, "Shape", 0),
        ["name: string", "origin: Point", "kids: Vec<Shape>"]
    );
    assert_eq!(rows(&s, "Shape", 1), ["area(): float"]);
    assert_eq!(rows(&s, "Circle", 1), ["area(): float"]);
    assert_eq!(rows(&s, "Node", 0), ["kind: Kind", "n: int", "p: Point"]);
    has(&s, "Circle", "Shape", EdgeKind::Generalization, None, None);
    has(
        &s,
        "Shape",
        "Point",
        EdgeKind::Composition,
        Some("origin"),
        Some("1"),
    );
    has(
        &s,
        "Shape",
        "Shape",
        EdgeKind::Composition,
        Some("kids"),
        Some("*"),
    );
    has(
        &s,
        "Node",
        "Point",
        EdgeKind::Composition,
        Some("p"),
        Some("1"),
    );
    has(
        &s,
        "Node",
        "Kind",
        EdgeKind::Composition,
        Some("kind"),
        Some("1"),
    );
}

#[test]
fn ocaml_scene_modules_functors_signatures_and_classes() {
    let pm = project(
        "ml",
        &[(
            "lib/shapes.ml",
            "type point = { x : float; y : float }\ntype shape = Circle of point * float | Group of shape list\nmodule type ORDERED = sig\n  type t\n  val compare : t -> t -> int\nend\nmodule Heap (O : ORDERED) : sig\n  type t\n  val push : O.t -> t -> t\nend = struct\n  type t = E | T of int * O.t * t * t\n  let push x h = T (1, x, h, E)\nend\nmodule Int_ord : ORDERED = struct\n  type t = int\n  let compare a b = Stdlib.compare a b\nend\nmodule Int_heap = Heap (Int_ord)\nclass virtual drawable = object\n  method virtual draw : point -> unit\nend\nclass circle = object\n  inherit drawable\n  val radius : float = 1.0\n  method draw p = ()\nend\n",
        )],
        "ocaml",
    );
    let m = &pm.model;
    let s = class_scene(m, &class_doc(m), &metrics());
    assert_sound(&s);
    assert_eq!(
        node(&s, "ORDERED").stereotype.as_deref(),
        Some("module type")
    );
    assert_eq!(rows(&s, "ORDERED", 0), ["type t"]);
    assert_eq!(node(&s, "Heap").stereotype.as_deref(), Some("functor"));
    assert_eq!(node(&s, "Heap").template.as_deref(), Some("O : ORDERED"));
    assert_eq!(node(&s, "Heap.t").stereotype.as_deref(), Some("variant"));
    assert_eq!(rows(&s, "Heap.t", 0), ["E", "T(int, O.t, Heap.t, Heap.t)"]);
    assert_eq!(node(&s, "circle").stereotype.as_deref(), Some("class"));
    has(&s, "Int_ord", "ORDERED", EdgeKind::Realization, None, None);
    has(&s, "Heap", "ORDERED", EdgeKind::Association, None, None);
    has(&s, "Int_heap", "Heap", EdgeKind::Association, None, None);
    has(&s, "Int_heap", "Int_ord", EdgeKind::Association, None, None);
    has(
        &s,
        "circle",
        "drawable",
        EdgeKind::Generalization,
        None,
        None,
    );
    has(
        &s,
        "shape",
        "point",
        EdgeKind::Composition,
        Some("Circle.0"),
        Some("1"),
    );
    has(
        &s,
        "shape",
        "shape",
        EdgeKind::Composition,
        Some("Group"),
        Some("*"),
    );
    has(
        &s,
        "Heap.t",
        "Heap.t",
        EdgeKind::Composition,
        Some("T.2"),
        Some("1"),
    );
}

#[test]
fn typescript_scene_interfaces_generalization_and_aggregations() {
    let pm = project(
        "ts",
        &[
            (
                "src/shape.ts",
                "import { Point } from \"./point\";\nexport interface Drawable { draw(): void }\nexport interface Resizable extends Drawable { resize(by: number): void }\nexport abstract class Shape implements Drawable {\n  origin: Point;\n  kids: Shape[] = [];\n  lookup: Map<string, Shape> = new Map();\n  constructor(public name: string, private pos: Point) {}\n  abstract area(): number;\n  draw(): void {}\n}\nexport class Circle extends Shape implements Resizable {\n  area() { return 1; }\n  resize(by: number) {}\n}\nexport enum Kind { A = \"a\", B }\n",
            ),
            (
                "src/point.ts",
                "export class Point { constructor(public x: number, public y: number) {} }\n",
            ),
        ],
        "javascript",
    );
    let m = &pm.model;
    let s = class_scene(m, &class_doc(m), &metrics());
    assert_sound(&s);
    assert_eq!(
        node(&s, "Shape").stereotype.as_deref(),
        Some("abstract class")
    );
    assert_eq!(
        node(&s, "Drawable").stereotype.as_deref(),
        Some("interface")
    );
    has(&s, "Circle", "Shape", EdgeKind::Generalization, None, None);
    has(&s, "Circle", "Resizable", EdgeKind::Realization, None, None);
    has(&s, "Shape", "Drawable", EdgeKind::Realization, None, None);
    has(
        &s,
        "Resizable",
        "Drawable",
        EdgeKind::Generalization,
        None,
        None,
    );
    has(
        &s,
        "Shape",
        "Point",
        EdgeKind::Composition,
        Some("origin"),
        Some("1"),
    );
    has(
        &s,
        "Shape",
        "Point",
        EdgeKind::Composition,
        Some("pos"),
        Some("1"),
    );
    has(
        &s,
        "Shape",
        "Shape",
        EdgeKind::Composition,
        Some("kids"),
        Some("*"),
    );
    has(
        &s,
        "Shape",
        "Shape",
        EdgeKind::Composition,
        Some("lookup"),
        Some("*"),
    );
    // Abstract members are italic.
    let shape = node(&s, "Shape");
    let area = shape
        .compartments
        .last()
        .unwrap()
        .iter()
        .find(|r| r.text.starts_with("area"))
        .unwrap();
    assert!(area.italic);
}

#[test]
fn go_and_cpp_notation_of_channels_weak_pointers_and_variants() {
    assert_eq!(render_type("go", "Chan<Msg>"), "chan Msg");
    assert_eq!(render_type("go", "Vec<Chan<Msg>>"), "[](chan Msg)");
    assert_eq!(render_type("cpp", "Weak<Node>"), "std::weak_ptr<Node>");
    assert_eq!(render_type("cpp", "Union<A, B>"), "std::variant<A, B>");
    assert_eq!(render_type("cpp", "Rc<Node>"), "std::shared_ptr<Node>");
}

#[test]
fn a_go_interface_names_the_outside_interface_it_embeds() {
    let pm = project(
        "goemb",
        &[(
            "a/a.go",
            "package a\nimport \"io\"\ntype Closer interface { io.Closer; Flush() error }\ntype Plain interface { Flush() error }\n",
        )],
        "go",
    );
    let s = class_scene(&pm.model, &class_doc_of(&pm.model, "go"), &metrics());
    let tags = node(&s, "Closer").tags.clone().unwrap_or_default();
    assert!(
        tags.contains("extends") && tags.contains("Closer"),
        "{tags}"
    );
    assert!(
        node(&s, "Plain")
            .tags
            .clone()
            .unwrap_or_default()
            .is_empty()
    );
}

#[test]
fn cpp_private_and_protected_bases_are_labeled_and_namespaces_keep_same_names() {
    let pm = project(
        "cppacc",
        &[(
            "src/a.hpp",
            "class Base {};\nclass Other {};\nclass Impl : private Base, public Other {};\nclass Mid : protected Base {};\nnamespace a { struct Item { int x; }; }\nnamespace b { struct Item { int y; }; }\n",
        )],
        "cpp",
    );
    let s = class_scene(&pm.model, &class_doc_of(&pm.model, "cpp"), &metrics());
    let label = |from: &str, to: &str| {
        s.edges
            .iter()
            .find(|e| {
                s.nodes[e.from].key.ends_with(from)
                    && s.nodes[e.to].key.ends_with(to)
                    && e.kind == EdgeKind::Generalization
            })
            .map(|e| e.label.clone())
    };
    assert_eq!(label("Impl", "Base"), Some(Some("private".to_string())));
    assert_eq!(label("Impl", "Other"), Some(None));
    assert_eq!(label("Mid", "Base"), Some(Some("protected".to_string())));
    let items = s.nodes.iter().filter(|n| n.key.ends_with("Item")).count();
    assert_eq!(
        items,
        2,
        "{:?}",
        s.nodes.iter().map(|n| &n.key).collect::<Vec<_>>()
    );
}
