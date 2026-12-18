//! The Model menu's diagrams in the real IDE, on complex projects: a
//! multi-crate Rust workspace (re-exports, aliases, trait objects, generics,
//! `#[path]` modules, macro-made types) and a Craw project. Checks what the
//! diagram scenes hold: the types, their kinds and groups, and the relations
//! drawn (kind, role, multiplicity), none twice and none dangling.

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
    let dir = std::env::temp_dir().join(format!("ff_uml_model_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (p, text) in files {
        let path = dir.join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    dir
}

/// Pumps (the model is read on a background thread) until `n` diagram tabs are open.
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
    // A merged line (several roles between two boxes) reads as its parts.
    s.edges
        .iter()
        .flat_map(|e| {
            let row = |l: Option<String>, m: Option<String>| {
                (
                    s.nodes[e.from].key.clone(),
                    s.nodes[e.to].key.clone(),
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
) -> bool {
    rows.iter().any(|e| {
        e.0 == from && e.1 == to && e.2 == kind && e.3.as_deref() == label && e.4.as_deref() == mult
    })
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
            "duplicate edge {} -> {} {:?} {:?}",
            s.nodes[e.from].key,
            s.nodes[e.to].key,
            e.kind,
            e.label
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

const GEO: &str = "#[derive(Debug, Clone, Copy, Default)]\npub struct Point { pub x: f64, pub y: f64 }\npub mod deep {\n    pub struct Vec3(pub f64, pub f64, pub f64);\n    pub(crate) struct Internal { pub p: super::Point, pub(crate) v: Vec3 }\n}\n";

const SHAPES: &str = r#"use std::cell::RefCell;
use std::collections::HashMap;
use std::marker::PhantomData;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use crate::geo::Point;
use crate::{PointMap, Shared};

pub trait Named { fn name(&self) -> String; }
pub trait Shape: Named + std::fmt::Debug { type Unit; fn area(&self) -> f64; fn center(&self) -> Point; }
pub trait Describe { fn describe(&self) -> String; }
pub struct Style { pub color: u32 }
pub struct Tag(pub String);
pub struct Node { pub children: Vec<Rc<RefCell<Node>>>, pub parent: Option<Weak<RefCell<Node>>> }
#[derive(Debug, Clone)]
pub struct Circle { pub center: Point, radius: f64, pub(crate) style: Option<Box<Style>> }
pub struct Scene<'a, K: Ord> {
    pub shapes: Vec<Box<dyn Shape<Unit = f64>>>,
    pub root: Rc<RefCell<Node>>,
    pub shared_root: Shared<Node>,
    pub parent: Weak<Scene<'a, K>>,
    pub by_name: HashMap<String, Arc<Circle>>,
    pub origin: Point,
    pub extra: Option<Box<Style>>,
    pub tags: [Tag; 4],
    pub marker: PhantomData<Style>,
    pub borrowed: &'a Circle,
    pub points: PointMap,
}
pub enum Op { Move { to: Point, speed: f64 }, Line(Point, Point), Nop, Batch(Vec<Op>) }
impl Circle { pub fn new(center: Point, radius: f64) -> Self { Circle { center, radius, style: None } } }
impl Named for Circle { fn name(&self) -> String { String::new() } }
impl crate::shapes::Shape for Circle { type Unit = f64; fn area(&self) -> f64 { 0.0 } fn center(&self) -> Point { self.center } }
impl<T: Named> Describe for T { fn describe(&self) -> String { self.name() } }
impl Describe for &Circle { fn describe(&self) -> String { String::new() } }
impl Describe for Vec<Circle> { fn describe(&self) -> String { String::new() } }
"#;

const CORE_LIB: &str = r#"pub mod geo;
pub mod shapes;
#[path = "elsewhere/odd_name.rs"]
pub mod odd;
pub mod prelude { pub use crate::geo::Point; pub use crate::shapes::{Circle, Shape}; }
pub use geo::Point;
pub use geo::deep::Vec3 as V3;
pub type Shared<T> = std::rc::Rc<std::cell::RefCell<T>>;
pub type PointMap = std::collections::HashMap<String, Point>;
#[cfg(test)]
mod tests { struct TestOnly; }
macro_rules! make_ids { ($($n:ident),*) => { $( pub struct $n(pub u32); )* }; }
make_ids!(UserId, OrderId);
"#;

fn rust_workspace(name: &str) -> PathBuf {
    write_project(
        name,
        &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"crates/core_lib\", \"crates/app\"]\n",
            ),
            (
                "crates/core_lib/Cargo.toml",
                "[package]\nname = \"core-lib\"\nversion = \"0.1.0\"\n",
            ),
            ("crates/core_lib/src/lib.rs", CORE_LIB),
            ("crates/core_lib/src/geo.rs", GEO),
            ("crates/core_lib/src/shapes.rs", SHAPES),
            (
                "crates/core_lib/src/elsewhere/odd_name.rs",
                "use crate::geo::deep::Vec3;\npub struct Odd { pub v: Vec3 }\n",
            ),
            (
                "crates/app/Cargo.toml",
                "[package]\nname = \"app\"\nversion = \"0.1.0\"\n",
            ),
            (
                "crates/app/src/lib.rs",
                "mod ui;\npub mod model {\n    use core_lib::shapes::{Circle, Scene};\n    pub struct App<'a> { pub scene: Scene<'a, u8>, pub circle: Circle, pub id: core_lib::V3, pub p: core_lib::prelude::Point }\n}\npub use model::App;\n",
            ),
            (
                "crates/app/src/ui.rs",
                "use crate::App;\nuse core_lib::shapes::Shape;\npub struct Window { pub app: App<'static>, pub drawables: Vec<Box<dyn Shape<Unit = f64>>> }\npub trait Widget: Shape {}\nimpl Widget for Window {}\n",
            ),
        ],
    )
}

#[test]
fn the_project_class_diagram_of_a_complex_rust_workspace_draws_the_right_relations() {
    final_forge::register_languages();
    let (mut app, ide) = open();
    let dir = rust_workspace("rust");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.uml_execute(app, "ProjectClassDiagram"));
    wait_for_tabs(&mut app, ide, 1);
    let s = scene(&app, ide, 0);
    assert_sound(&s);
    let rows = edges(&s);
    // Types: all modules of both crates, nothing from tests, std or the dependencies.
    let keys: BTreeSet<&str> = s.nodes.iter().map(|n| n.key.as_str()).collect();
    for want in [
        "core_lib::geo::Point",
        "core_lib::geo::deep::Vec3",
        "core_lib::geo::deep::Internal",
        "core_lib::shapes::Scene",
        "core_lib::odd::Odd",
        "core_lib::UserId",
        "core_lib::OrderId",
        "core_lib::Shared",
        "app::model::App",
        "app::ui::Window",
        "app::ui::Widget",
    ] {
        assert!(keys.contains(want), "{want} in {keys:?}");
    }
    assert!(!keys.iter().any(|k| k.contains("TestOnly")), "{keys:?}");
    // Frames by module.
    let groups: Vec<&str> = s.groups.iter().map(|g| g.0.as_str()).collect();
    assert!(
        groups.contains(&"core_lib::geo::deep") && groups.contains(&"app::ui"),
        "{groups:?}"
    );
    // Relations.
    let sc = "core_lib::shapes::Scene";
    let (pt, node, st) = (
        "core_lib::geo::Point",
        "core_lib::shapes::Node",
        "core_lib::shapes::Style",
    );
    assert!(
        has(
            &rows,
            sc,
            pt,
            EdgeKind::Composition,
            Some("origin"),
            Some("1")
        ),
        "{rows:?}"
    );
    assert!(has(
        &rows,
        sc,
        st,
        EdgeKind::Composition,
        Some("extra"),
        Some("0..1")
    ));
    assert!(has(
        &rows,
        sc,
        "core_lib::shapes::Tag",
        EdgeKind::Composition,
        Some("tags"),
        Some("4")
    ));
    assert!(has(
        &rows,
        sc,
        node,
        EdgeKind::Aggregation,
        Some("root"),
        Some("1")
    ));
    assert!(
        has(
            &rows,
            sc,
            node,
            EdgeKind::Aggregation,
            Some("shared_root"),
            Some("1")
        ),
        "alias expanded"
    );
    assert!(
        has(
            &rows,
            sc,
            pt,
            EdgeKind::Composition,
            Some("points"),
            Some("*")
        ),
        "alias of a map"
    );
    assert!(has(
        &rows,
        sc,
        "core_lib::shapes::Circle",
        EdgeKind::Aggregation,
        Some("by_name"),
        Some("*")
    ));
    assert!(has(
        &rows,
        sc,
        "core_lib::shapes::Circle",
        EdgeKind::Association,
        Some("borrowed"),
        Some("1")
    ));
    assert!(has(
        &rows,
        sc,
        sc,
        EdgeKind::Association,
        Some("parent"),
        Some("0..1")
    ));
    assert!(has(
        &rows,
        sc,
        "core_lib::shapes::Shape",
        EdgeKind::Association,
        Some("shapes"),
        Some("*")
    ));
    assert!(
        has(
            &rows,
            sc,
            st,
            EdgeKind::Association,
            Some("marker"),
            Some("1")
        ),
        "PhantomData holds nothing"
    );
    assert!(has(
        &rows,
        node,
        node,
        EdgeKind::Aggregation,
        Some("children"),
        Some("*")
    ));
    assert!(has(
        &rows,
        "core_lib::shapes::Op",
        "core_lib::shapes::Op",
        EdgeKind::Composition,
        Some("Batch"),
        Some("*")
    ));
    assert!(has(
        &rows,
        "core_lib::shapes::Shape",
        "core_lib::shapes::Named",
        EdgeKind::Generalization,
        None,
        None
    ));
    assert!(has(
        &rows,
        "core_lib::shapes::Circle",
        "core_lib::shapes::Shape",
        EdgeKind::Realization,
        None,
        None
    ));
    assert!(
        has(
            &rows,
            "core_lib::shapes::Circle",
            "core_lib::shapes::Describe",
            EdgeKind::Realization,
            None,
            None
        ),
        "impl for &Circle"
    );
    // Through re-exports and across crates.
    assert!(
        has(
            &rows,
            "app::ui::Window",
            "app::model::App",
            EdgeKind::Composition,
            Some("app"),
            Some("1")
        ),
        "pub use model::App"
    );
    assert!(
        has(
            &rows,
            "app::model::App",
            "core_lib::geo::deep::Vec3",
            EdgeKind::Composition,
            Some("id"),
            Some("1")
        ),
        "pub use ... as V3"
    );
    assert!(
        has(
            &rows,
            "app::model::App",
            pt,
            EdgeKind::Composition,
            Some("p"),
            Some("1")
        ),
        "prelude re-export"
    );
    assert!(has(
        &rows,
        "app::ui::Window",
        "core_lib::shapes::Shape",
        EdgeKind::Association,
        Some("drawables"),
        Some("*")
    ));
    assert!(has(
        &rows,
        "app::ui::Widget",
        "core_lib::shapes::Shape",
        EdgeKind::Generalization,
        None,
        None
    ));
    assert!(has(
        &rows,
        "app::ui::Window",
        "app::ui::Widget",
        EdgeKind::Realization,
        None,
        None
    ));
    // Nothing outside the project: every end is a box of the diagram (checked by soundness), none a std name.
    assert!(
        !keys
            .iter()
            .any(|k| k.contains("Rc") || k.contains("HashMap"))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn trait_implementations_and_module_dependencies_of_the_workspace() {
    final_forge::register_languages();
    let (mut app, ide) = open();
    let dir = rust_workspace("rust2");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    // Wait for the model through any diagram command first.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.uml_execute(app, "ProjectClassDiagram"));
    wait_for_tabs(&mut app, ide, 1);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.uml_implementations_diagram(app, "core_lib::shapes::Shape")
    });
    wait_for_tabs(&mut app, ide, 2);
    let s = scene(&app, ide, 1);
    assert_sound(&s);
    let keys: BTreeSet<&str> = s.nodes.iter().map(|n| n.key.as_str()).collect();
    // The trait, its supertrait and its implementor; not the unrelated.
    assert_eq!(
        keys,
        BTreeSet::from([
            "core_lib::shapes::Shape",
            "core_lib::shapes::Named",
            "core_lib::shapes::Circle"
        ])
    );
    let rows = edges(&s);
    assert!(has(
        &rows,
        "core_lib::shapes::Circle",
        "core_lib::shapes::Shape",
        EdgeKind::Realization,
        None,
        None
    ));
    assert!(has(
        &rows,
        "core_lib::shapes::Shape",
        "core_lib::shapes::Named",
        EdgeKind::Generalization,
        None,
        None
    ));
    // The implementors' members are hidden (the diagram is about who implements).
    let circle = s.nodes.iter().find(|n| n.key.ends_with("Circle")).unwrap();
    assert!(
        circle
            .compartments
            .iter()
            .all(|c| c.iter().all(|r| !r.text.starts_with("center:"))),
        "no fields shown"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

const CRAW_MAIN: &str = r#"from models.shapes import Shape, Circle
import util.helpers as h

trait Drawable:
    def draw(self)

data Point(x: Int, y: Int)
data User(
    id: Int,
    name: String = "Guest",
    home: Point = None
)

class Animal:
    name = ""
    owner: User = None
    engine = Engine()
    def init(self, name):
        self.name = name
        self.pos = Point(0, 0)
    def speak(self) -> String:
        return self.name

class Engine:
    power = 0

class Dog extends Animal with Drawable:
    tricks = None
    def draw(self):
        pass

component Button:
    published property caption = ""
    event Click(sender)

component Window extends Button:
    published property child: Button = None

def main():
    pass
"#;

#[test]
fn a_craw_projects_class_diagram_shows_classes_components_and_inheritance() {
    final_forge::register_languages();
    let (mut app, ide) = open();
    let dir = write_project(
        "craw",
        &[
            ("craw.toml", "name = \"demo\"\nentry = \"main.craw\"\n"),
            ("main.craw", CRAW_MAIN),
            (
                "models/shapes.craw",
                "data Shape(kind)\ndata Circle(r)\nclass Hub:\n    shapes: List[Shape] = []\n    first: Circle = None\n",
            ),
        ],
    );
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.uml_execute(app, "ProjectClassDiagram"));
    wait_for_tabs(&mut app, ide, 1);
    let s = scene(&app, ide, 0);
    assert_sound(&s);
    let key = |n: &str| {
        s.nodes
            .iter()
            .find(|x| x.title == n)
            .unwrap_or_else(|| panic!("no box {n}"))
            .key
            .clone()
    };
    let stereo = |n: &str| {
        s.nodes
            .iter()
            .find(|x| x.title == n)
            .unwrap()
            .stereotype
            .clone()
            .unwrap()
    };
    assert_eq!(stereo("Animal"), "class");
    assert_eq!(stereo("Point"), "data");
    assert_eq!(stereo("Button"), "component");
    assert_eq!(stereo("Drawable"), "trait");
    let rows = edges(&s);
    assert!(has(
        &rows,
        &key("Dog"),
        &key("Animal"),
        EdgeKind::Generalization,
        None,
        None
    ));
    assert!(has(
        &rows,
        &key("Dog"),
        &key("Drawable"),
        EdgeKind::Realization,
        None,
        None
    ));
    assert!(has(
        &rows,
        &key("Window"),
        &key("Button"),
        EdgeKind::Generalization,
        None,
        None
    ));
    assert!(has(
        &rows,
        &key("Window"),
        &key("Button"),
        EdgeKind::Composition,
        Some("child"),
        Some("0..1")
    ));
    assert!(has(
        &rows,
        &key("Animal"),
        &key("Engine"),
        EdgeKind::Composition,
        Some("engine"),
        Some("1")
    ));
    assert!(has(
        &rows,
        &key("Animal"),
        &key("Point"),
        EdgeKind::Composition,
        Some("pos"),
        Some("1")
    ));
    assert!(has(
        &rows,
        &key("Animal"),
        &key("User"),
        EdgeKind::Composition,
        Some("owner"),
        Some("0..1")
    ));
    assert!(has(
        &rows,
        &key("User"),
        &key("Point"),
        EdgeKind::Composition,
        Some("home"),
        Some("0..1")
    ));
    assert!(has(
        &rows,
        &key("Hub"),
        &key("Shape"),
        EdgeKind::Composition,
        Some("shapes"),
        Some("*")
    ));
    // Members: fields typed by their defaults, events as methods.
    let animal = s.nodes.iter().find(|x| x.title == "Animal").unwrap();
    let fields: Vec<&str> = animal.compartments[0]
        .iter()
        .map(|r| r.text.as_str())
        .collect();
    assert_eq!(
        fields,
        [
            "name: String",
            "owner: Option<User>",
            "engine: Engine",
            "pos: Point"
        ]
    );
    let button = s.nodes.iter().find(|x| x.title == "Button").unwrap();
    // (An untyped parameter reads `sender: ` in the box today; see .omo/evidence/uml-rust-craw.md.)
    assert!(
        button.compartments[1]
            .iter()
            .any(|r| r.text.starts_with("Click(sender")),
        "{:?}",
        button.compartments
    );
    // Nothing for the functions, imports of unknown modules, or templates.
    assert!(!s.nodes.iter().any(|n| n.title == "main"));
    let _ = std::fs::remove_dir_all(&dir);
}
