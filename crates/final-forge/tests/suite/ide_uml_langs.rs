//! The Model menu's diagrams in the real IDE for Haskell, OCaml, Zig, Nim and
//! TypeScript projects: the class diagram of the project, the implementations
//! of a typeclass / module type.  (The Model > Module Dependencies command draws nothing for
//! these projects today: see .omo/evidence/uml-zig-nim-hs-ocaml.md.)

use std::collections::BTreeSet;
use std::path::PathBuf;

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::Ide;
use forge_core::designer::uml::scene::{EdgeKind, Scene};

fn open() -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn write_project(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ff_uml_langs_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (p, text) in files {
        let path = dir.join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    dir
}

fn wait_for_tabs(app: &mut App, ide: Handle<Ide>, n: usize) {
    for _ in 0..600 {
        app.pump(1);
        if app[ide].uml.tabs.len() >= n {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("no diagram tab opened ({} tabs)", app[ide].uml.tabs.len());
}

fn scene(app: &App, ide: Handle<Ide>, k: usize) -> Scene {
    app[app[ide].uml.tabs[k].view].scene().clone()
}

type Row = (String, String, EdgeKind, Option<String>, Option<String>);

fn edges(s: &Scene) -> Vec<Row> {
    let short = |k: &str| k.rsplit("::").next().unwrap_or(k).to_string();
    // A merged line (several roles between two boxes) reads as its parts.
    s.edges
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
        .collect()
}

fn has(
    rows: &[Row],
    from: &str,
    to: &str,
    kind: EdgeKind,
    label: Option<&str>,
    mult: Option<&str>,
) {
    assert!(
        rows.iter().any(|e| e.0 == from
            && e.1 == to
            && e.2 == kind
            && e.3.as_deref() == label
            && e.4.as_deref() == mult),
        "missing {from} {kind:?} {to} [{label:?} {mult:?}] in {rows:#?}"
    );
}

fn assert_sound(s: &Scene) {
    let mut seen = BTreeSet::new();
    for e in &s.edges {
        assert!(
            e.from < s.nodes.len() && e.to < s.nodes.len(),
            "dangling {e:?}"
        );
        assert!(
            seen.insert((e.from, e.to, e.kind, e.label.clone())),
            "duplicate edge {e:?}"
        );
    }
    for (i, a) in s.nodes.iter().enumerate() {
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

fn node<'a>(s: &'a Scene, title: &str) -> &'a forge_core::designer::uml::scene::Node {
    s.nodes
        .iter()
        .find(|n| n.title == title)
        .unwrap_or_else(|| {
            panic!(
                "no box {title}: {:?}",
                s.nodes.iter().map(|n| &n.title).collect::<Vec<_>>()
            )
        })
}

/// The id of the project's type called `name`.
fn type_id(app: &App, ide: Handle<Ide>, name: &str) -> String {
    let pm = app[ide].uml.model.as_ref().expect("the model is read");
    pm.model
        .find_by_name(name)
        .first()
        .unwrap_or_else(|| panic!("no type {name}"))
        .id
        .clone()
}

/// Opens `dir`, draws the project class diagram, and returns its scene.
fn class_diagram(app: &mut App, ide: Handle<Ide>, dir: &std::path::Path) -> Scene {
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, dir))
            .unwrap()
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.uml_execute(app, "ProjectClassDiagram"));
    wait_for_tabs(app, ide, 1);
    scene(app, ide, 0)
}

#[test]
fn a_haskell_project_shows_typeclasses_instances_and_records() {
    final_forge::register_languages();
    let (mut app, ide) = open();
    let dir = write_project(
        "hs",
        &[
            ("shapes.cabal", "name: shapes\nversion: 0.1\n"),
            (
                "src/Shapes/Types.hs",
                "module Shapes.Types (Shape (..), Circle (..), Group (..), Expr (..)) where\n\nclass (Show a) => Shape a where\n  area :: a -> Double\n  describe :: a -> String\n  describe _ = \"\"\n\nclass Shape a => Solid a where\n  volume :: a -> Double\n\nnewtype Circle = Circle { radius :: Double } deriving (Show)\n\ndata Group = Group { members :: [Circle], extra :: Maybe Circle }\n\ndata Expr a where\n  IntE :: Int -> Expr Int\n  Add :: Expr Int -> Expr Int -> Expr Int\n\ninstance Shape Circle where\n  area (Circle r) = r\ninstance Solid Circle where\n  volume _ = 0\n",
            ),
            (
                "app/Main.hs",
                "module Main (main) where\nimport Shapes.Types\nmain :: IO ()\nmain = return ()\n",
            ),
        ],
    );
    let s = class_diagram(&mut app, ide, &dir);
    assert_sound(&s);
    assert_eq!(node(&s, "Shape").stereotype.as_deref(), Some("typeclass"));
    assert_eq!(node(&s, "Circle").stereotype.as_deref(), Some("newtype"));
    let rows = edges(&s);
    has(&rows, "Circle", "Shape", EdgeKind::Realization, None, None);
    has(&rows, "Circle", "Solid", EdgeKind::Realization, None, None);
    has(
        &rows,
        "Solid",
        "Shape",
        EdgeKind::Generalization,
        None,
        None,
    );
    has(
        &rows,
        "Group",
        "Circle",
        EdgeKind::Composition,
        Some("members"),
        Some("*"),
    );
    has(
        &rows,
        "Group",
        "Circle",
        EdgeKind::Composition,
        Some("extra"),
        Some("0..1"),
    );
    has(
        &rows,
        "Expr",
        "Expr",
        EdgeKind::Composition,
        Some("Add.0"),
        Some("1"),
    );
    // The implementations of the typeclass: the class, its subclass and its instance.
    let id = type_id(&app, ide, "Shape");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.uml_implementations_diagram(app, &id));
    wait_for_tabs(&mut app, ide, 2);
    let t = scene(&app, ide, 1);
    assert_sound(&t);
    let titles: BTreeSet<&str> = t.nodes.iter().map(|n| n.title.as_str()).collect();
    assert!(
        titles.contains("Shape") && titles.contains("Circle"),
        "{titles:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_ocaml_project_shows_modules_functors_signatures_and_classes() {
    final_forge::register_languages();
    let (mut app, ide) = open();
    let dir = write_project(
        "ml",
        &[
            ("dune-project", "(lang dune 3.0)\n"),
            ("lib/dune", "(library (name shapes))\n"),
            (
                "lib/shapes.ml",
                "type point = { x : float; y : float }\ntype shape = Circle of point * float | Group of shape list\nmodule type ORDERED = sig\n  type t\n  val compare : t -> t -> int\nend\nmodule Heap (O : ORDERED) : sig\n  type t\n  val push : O.t -> t -> t\nend = struct\n  type t = E | T of int * O.t * t * t\n  let push x h = T (1, x, h, E)\nend\nmodule Int_ord : ORDERED = struct\n  type t = int\n  let compare a b = Stdlib.compare a b\nend\nmodule Int_heap = Heap (Int_ord)\nclass virtual drawable = object\n  method virtual draw : point -> unit\nend\nclass circle = object\n  inherit drawable\n  val radius : float = 1.0\n  method draw p = ()\nend\n",
            ),
            ("lib/shapes.mli", "type point\n"),
            ("bin/main.ml", "open Shapes\nlet () = ()\n"),
        ],
    );
    let s = class_diagram(&mut app, ide, &dir);
    assert_sound(&s);
    assert_eq!(node(&s, "Heap").stereotype.as_deref(), Some("functor"));
    assert_eq!(
        node(&s, "ORDERED").stereotype.as_deref(),
        Some("module type")
    );
    // One `point` (the `.mli` and the `.ml` both declare it).
    assert_eq!(s.nodes.iter().filter(|n| n.title == "point").count(), 1);
    let rows = edges(&s);
    has(
        &rows,
        "Int_ord",
        "ORDERED",
        EdgeKind::Realization,
        None,
        None,
    );
    has(&rows, "Heap", "ORDERED", EdgeKind::Association, None, None);
    has(&rows, "Int_heap", "Heap", EdgeKind::Association, None, None);
    has(
        &rows,
        "circle",
        "drawable",
        EdgeKind::Generalization,
        None,
        None,
    );
    has(
        &rows,
        "shape",
        "shape",
        EdgeKind::Composition,
        Some("Group"),
        Some("*"),
    );
    // The implementations of the module type: its realizing modules.
    let id = type_id(&app, ide, "ORDERED");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.uml_implementations_diagram(app, &id));
    wait_for_tabs(&mut app, ide, 2);
    let t = scene(&app, ide, 1);
    let titles: BTreeSet<&str> = t.nodes.iter().map(|n| n.title.as_str()).collect();
    assert!(
        titles.contains("ORDERED") && titles.contains("Int_ord"),
        "{titles:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn zig_nim_and_typescript_projects_show_their_types_and_relations() {
    final_forge::register_languages();
    // Zig.
    let (mut app, ide) = open();
    let dir = write_project(
        "zig",
        &[
            ("build.zig", "pub fn build(b: *std.Build) void { _ = b; }\n"),
            (
                "src/main.zig",
                "const geo = @import(\"geo.zig\");\npub const Err = error{ Oom, Bad };\npub const Shape = union(enum) { circle: f32, rect: Vec2 };\npub fn Stack(comptime T: type) type {\n    return struct { items: []T, pub fn push(self: *@This(), v: T) !void {} };\n}\npub const World = struct {\n    shapes: std.ArrayList(Shape),\n    origin: geo.Vec2,\n    next: ?*World = null,\n    stack: Stack(Entity),\n};\npub const Entity = struct { id: u32, pos: geo.Vec2 };\n",
            ),
            (
                "src/geo.zig",
                "pub const Vec2 = struct { x: f32 = 0, y: f32 = 0 };\n",
            ),
        ],
    );
    let s = class_diagram(&mut app, ide, &dir);
    assert_sound(&s);
    assert_eq!(node(&s, "Err").stereotype.as_deref(), Some("error set"));
    assert_eq!(node(&s, "Stack").template.as_deref(), Some("T"));
    let rows = edges(&s);
    has(
        &rows,
        "World",
        "Shape",
        EdgeKind::Composition,
        Some("shapes"),
        Some("*"),
    );
    has(
        &rows,
        "World",
        "Vec2",
        EdgeKind::Composition,
        Some("origin"),
        Some("1"),
    );
    has(
        &rows,
        "World",
        "World",
        EdgeKind::Association,
        Some("next"),
        Some("0..1"),
    );
    has(
        &rows,
        "World",
        "Stack",
        EdgeKind::Composition,
        Some("stack"),
        Some("1"),
    );
    let _ = std::fs::remove_dir_all(&dir);
    // Nim.
    let (mut app, ide) = open();
    let dir = write_project(
        "nim",
        &[
            ("shapes.nimble", "version = \"0.1.0\"\n"),
            (
                "src/shapes.nim",
                "import ./geometry\ntype\n  Shape* = ref object of RootObj\n    name*: string\n    origin: Point\n    kids: seq[Shape]\n  Circle* = ref object of Shape\n    radius*: float\nmethod area*(s: Shape): float {.base.} = 0.0\n",
            ),
            (
                "src/geometry.nim",
                "type Point* = object\n  x*, y*: float\n",
            ),
        ],
    );
    let s = class_diagram(&mut app, ide, &dir);
    assert_sound(&s);
    let rows = edges(&s);
    has(
        &rows,
        "Circle",
        "Shape",
        EdgeKind::Generalization,
        None,
        None,
    );
    has(
        &rows,
        "Shape",
        "Point",
        EdgeKind::Composition,
        Some("origin"),
        Some("1"),
    );
    has(
        &rows,
        "Shape",
        "Shape",
        EdgeKind::Composition,
        Some("kids"),
        Some("*"),
    );
    let _ = std::fs::remove_dir_all(&dir);
    // TypeScript.
    let (mut app, ide) = open();
    let dir = write_project(
        "ts",
        &[
            ("package.json", "{ \"name\": \"shapes\" }\n"),
            (
                "src/shape.ts",
                "import { Point } from \"./point\";\nexport interface Drawable { draw(): void }\nexport abstract class Shape implements Drawable {\n  origin: Point;\n  kids: Shape[] = [];\n  abstract area(): number;\n  draw(): void {}\n}\nexport class Circle extends Shape { area() { return 1; } }\n",
            ),
            (
                "src/point.ts",
                "export class Point { constructor(public x: number, public y: number) {} }\n",
            ),
        ],
    );
    let s = class_diagram(&mut app, ide, &dir);
    assert_sound(&s);
    let rows = edges(&s);
    has(
        &rows,
        "Circle",
        "Shape",
        EdgeKind::Generalization,
        None,
        None,
    );
    has(
        &rows,
        "Shape",
        "Drawable",
        EdgeKind::Realization,
        None,
        None,
    );
    has(
        &rows,
        "Shape",
        "Point",
        EdgeKind::Composition,
        Some("origin"),
        Some("1"),
    );
    has(
        &rows,
        "Shape",
        "Shape",
        EdgeKind::Composition,
        Some("kids"),
        Some("*"),
    );
    let _ = std::fs::remove_dir_all(&dir);
}
