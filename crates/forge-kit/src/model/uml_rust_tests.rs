//! A complex multi-crate Rust workspace, written out on disk, read by the
//! real project scan, and compared with the model worked out by hand from
//! the source: the checks behind "are the class diagrams correct".

use std::path::PathBuf;

use super::rust::RustFrontend;
use super::*;

const WORKSPACE_TOML: &str = "[workspace]\nmembers = [\"crates/core_lib\", \"crates/app\"]\n";
const CORE_TOML: &str = "[package]\nname = \"core-lib\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";
const APP_TOML: &str = "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[[bin]]\nname = \"app-cli\"\npath = \"src/cli.rs\"\n";

const CORE_LIB: &str = r####"//! Core library.
pub mod geo {
    /// A point in the plane.
    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    pub struct Point {
        pub x: f64,
        pub y: f64,
    }
    pub mod deep {
        pub struct Vec3(pub f64, pub f64, pub f64);
        pub(super) struct Hidden;
        pub(crate) struct Internal {
            pub p: super::Point,
            pub(crate) v: Vec3,
        }
        pub struct Unit;
    }
}
pub mod shapes;
#[path = "elsewhere/odd_name.rs"]
pub mod odd;
pub mod prelude {
    pub use crate::geo::Point;
    pub use crate::shapes::{Circle, Shape};
}
pub use geo::Point;
pub use geo::deep::Vec3 as V3;
pub type Shared<T> = std::rc::Rc<std::cell::RefCell<T>>;
pub type PointMap = std::collections::HashMap<String, Point>;

#[cfg(test)]
mod tests {
    struct TestOnly;
}

use shapes::Named;
macro_rules! make_ids {
    ($($n:ident),*) => { $( #[derive(Debug)] pub struct $n(pub u32); )* };
}
make_ids!(UserId, OrderId);
macro_rules! make_named {
    ($t:ident) => {
        pub struct $t { pub id: UserId }
        impl Named for $t {
            const KIND: &'static str = "m";
            fn name(&self) -> String { String::new() }
        }
    };
}
make_named!(Macroed);

pub struct r#Match {
    pub r#type: Point,
    pub 名前: String,
}
pub struct Wrapper(pub Point);
pub struct Marker;
"####;

const SHAPES: &str = r####"use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::marker::PhantomData;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use crate::geo::Point;
use crate::{PointMap, Shared};

pub trait Named {
    const KIND: &'static str;
    fn name(&self) -> String;
}

pub trait Shape: Named + std::fmt::Debug
where
    Self: Send,
{
    type Unit;
    const SIDES: usize = 0;
    fn area(&self) -> f64;
    fn center(&self) -> Point;
    fn scale(&mut self, by: f64) {
        let _ = by;
    }
}

pub trait Drawable<T: Shape>: Shape {
    fn draw(&self, on: &mut Canvas<T>);
}

pub trait Describe {
    fn describe(&self) -> String;
}

pub struct Style {
    pub color: u32,
}

pub struct Tag(pub String);

pub struct Node {
    pub children: Vec<Rc<RefCell<Node>>>,
    pub parent: Option<Weak<RefCell<Node>>>,
}

pub struct Canvas<T: Shape + ?Sized> {
    pub items: Vec<Box<T>>,
}

#[derive(Debug, Clone)]
pub struct Circle {
    pub center: Point,
    radius: f64,
    pub(crate) style: Option<Box<Style>>,
}

pub struct Scene<'a, K: Ord> {
    pub shapes: Vec<Box<dyn Shape<Unit = f64>>>,
    pub root: Rc<RefCell<Node>>,
    pub shared_root: Shared<Node>,
    pub parent: Weak<Scene<'a, K>>,
    pub by_name: HashMap<String, Arc<Circle>>,
    pub by_key: BTreeMap<K, Style>,
    pub origin: Point,
    pub extra: Option<Box<Style>>,
    pub tags: [Tag; 4],
    pub pair: (Point, Style),
    pub cb: Box<dyn Fn(&Point) -> Style>,
    pub marker: PhantomData<Style>,
    pub borrowed: &'a Circle,
    pub points: PointMap,
}

pub enum Op {
    Move { to: Point, speed: f64 },
    Line(Point, Point),
    Paint(Style),
    Nop,
    Batch(Vec<Op>),
}

impl Circle {
    pub fn new(center: Point, radius: f64) -> Self {
        Circle { center, radius, style: None }
    }
    pub fn restyle(&mut self, s: Style) -> Option<Tag> {
        let _ = s;
        None
    }
    pub(crate) fn hidden(&self) {}
    fn private(&self) {}
    pub const UNIT: f64 = 1.0;
}

impl Named for Circle {
    const KIND: &'static str = "circle";
    fn name(&self) -> String {
        String::from("circle")
    }
}

impl crate::shapes::Shape for Circle {
    type Unit = f64;
    fn area(&self) -> f64 {
        0.0
    }
    fn center(&self) -> Point {
        self.center
    }
}

impl std::fmt::Display for Circle {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "c")
    }
}

impl<T: Named> Describe for T {
    fn describe(&self) -> String {
        self.name()
    }
}

impl Describe for Vec<Circle> {
    fn describe(&self) -> String {
        String::new()
    }
}

impl Describe for &Circle {
    fn describe(&self) -> String {
        String::new()
    }
}

impl<'a> From<&'a Point> for Circle {
    fn from(p: &'a Point) -> Self {
        Circle::new(*p, 1.0)
    }
}

pub fn make_circle(r: f64) -> Circle {
    Circle::new(Point { x: 0.0, y: 0.0 }, r)
}
"####;

const ODD: &str = r####"use crate::geo::deep::Vec3;
pub struct Odd {
    pub v: Vec3,
    pub s: crate::shapes::Style,
}
"####;

const APP_LIB: &str = r####"mod ui;
pub mod model {
    use core_lib::shapes::{Circle, Scene};
    pub struct App<'a> {
        pub scene: Scene<'a, u8>,
        pub circle: Circle,
        pub id: core_lib::V3,
        pub p: core_lib::prelude::Point,
        pub q: core_lib::Point,
        pub c2: core_lib::prelude::Circle,
    }
}
pub use model::App;
"####;

const APP_UI: &str = r####"use crate::App;
use core_lib::shapes::Shape;
pub struct Window {
    pub app: App<'static>,
    pub drawables: Vec<Box<dyn Shape<Unit = f64>>>,
}
pub trait Widget: Shape {}
impl Widget for Window {}
"####;

const APP_CLI: &str = r####"use app::App;
pub struct Cli {
    pub app: Option<App<'static>>,
}
fn main() {}
"####;

const APP_EXAMPLE: &str = r####"use app::model::App;
struct Demo {
    app: App<'static>,
    shared: std::sync::Arc<Demo>,
}
fn main() {}
"####;

/// The workspace's files as (path, text).
fn workspace_files() -> Vec<(&'static str, &'static str)> {
    vec![
        ("Cargo.toml", WORKSPACE_TOML),
        ("crates/core_lib/Cargo.toml", CORE_TOML),
        ("crates/core_lib/src/lib.rs", CORE_LIB),
        ("crates/core_lib/src/shapes.rs", SHAPES),
        ("crates/core_lib/src/elsewhere/odd_name.rs", ODD),
        ("crates/app/Cargo.toml", APP_TOML),
        ("crates/app/src/lib.rs", APP_LIB),
        ("crates/app/src/ui.rs", APP_UI),
        ("crates/app/src/cli.rs", APP_CLI),
        ("crates/app/examples/demo.rs", APP_EXAMPLE),
    ]
}

fn scan(name: &str, files: &[(&str, &str)]) -> ProjectModel {
    let dir = std::env::temp_dir()
        .join(format!("umlrs-{}-{name}", std::process::id()))
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    let mut all: Vec<PathBuf> = Vec::new();
    for (p, text) in files {
        let path = dir.join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        all.push(path);
    }
    ProjectModel::scan(&dir, Box::new(RustFrontend), &all)
}

/// The model as lines: `Type [kind]`, `from -kind-> to (role, mult)`.
fn dump(m: &Model) -> String {
    let mut out = String::new();
    for t in &m.types {
        out.push_str(&format!(
            "T {} [{}] {:?} gen={:?} sup={:?} assoc={:?} derives={:?} doc={:?} fields={:?} methods={:?} decl_methods={:?}\n",
            t.id,
            t.stereotype(),
            t.decl.vis,
            t.decl.generics,
            t.decl.supertraits,
            t.decl.assoc_types,
            t.decl.derives,
            t.decl.doc,
            t.decl
                .fields
                .iter()
                .map(|f| format!("{}{}:{}", f.vis.mark(), f.name, f.ty))
                .collect::<Vec<_>>(),
            t.methods.iter().map(|(x, _)| x.uml()).collect::<Vec<_>>(),
            t.decl.methods.iter().map(|x| x.uml()).collect::<Vec<_>>(),
        ));
    }
    for r in &m.relations {
        out.push_str(&format!(
            "R {} -{:?}-> {} ({:?}, {:?})\n",
            r.from, r.kind, r.to, r.role, r.multiplicity
        ));
    }
    for d in &m.module_deps {
        out.push_str(&format!("D {} -> {} x{}\n", d.from, d.to, d.count));
    }
    out
}

fn has(
    m: &Model,
    from: &str,
    kind: RelKind,
    to: &str,
    role: Option<&str>,
    mult: Option<&str>,
) -> bool {
    m.relations.iter().any(|r| {
        r.from == from
            && r.to == to
            && r.kind == kind
            && r.role.as_deref() == role
            && r.multiplicity.as_deref() == mult
    })
}

/// Every relation links two types of the project, once.
fn assert_well_formed(m: &Model) {
    let mut seen = std::collections::HashSet::new();
    for r in &m.relations {
        assert!(m.get(&r.from).is_some(), "dangling from: {r:?}");
        assert!(m.get(&r.to).is_some(), "dangling to: {r:?}");
        assert!(seen.insert(r.clone()), "duplicate: {r:?}");
        if r.from == r.to {
            assert_ne!(r.kind, RelKind::Dependency, "self dependency: {r:?}");
        }
    }
    let ids: BTreeSet<_> = m.types.iter().map(|t| &t.id).collect();
    assert_eq!(ids.len(), m.types.len(), "duplicate type ids");
}

#[test]
fn workspace_types_kinds_members_and_visibility() {
    let pm = scan("ws-types", &workspace_files());
    let m = &pm.model;
    assert_well_formed(m);
    let ty = |id: &str| m.get(id).unwrap_or_else(|| panic!("missing type {id}"));
    // Kinds.
    for (id, st) in [
        ("core_lib::geo::Point", "struct"),
        ("core_lib::geo::deep::Vec3", "struct"),
        ("core_lib::shapes::Shape", "trait"),
        ("core_lib::shapes::Op", "enum"),
        ("core_lib::Shared", "type"),
        ("core_lib::UserId", "struct"),
        ("app::ui::Widget", "trait"),
    ] {
        assert_eq!(ty(id).stereotype(), st, "{id}");
    }
    // Excluded: cfg(test), function-local; present: macro-made, raw ident, unicode.
    assert!(m.get("core_lib::tests::TestOnly").is_none());
    assert!(m.get("core_lib::Macroed").unwrap().decl.from_macro);
    assert!(m.get("core_lib::OrderId").is_some());
    assert_eq!(ty("core_lib::Match").decl.fields[0].name, "r#type");
    assert_eq!(ty("core_lib::Match").decl.fields[1].name, "名前");
    // Tuple and unit structs.
    assert!(ty("core_lib::geo::deep::Vec3").decl.tuple);
    assert_eq!(ty("core_lib::geo::deep::Vec3").decl.fields.len(), 3);
    assert!(ty("core_lib::Marker").decl.unit);
    // Visibility.
    assert_eq!(ty("core_lib::geo::deep::Hidden").decl.vis.mark(), '~');
    assert_eq!(
        ty("core_lib::geo::deep::Internal").decl.vis,
        Visibility::Crate
    );
    let circle = ty("core_lib::shapes::Circle");
    let marks: Vec<(String, char)> = circle
        .decl
        .fields
        .iter()
        .map(|f| (f.name.clone(), f.vis.mark()))
        .collect();
    assert_eq!(
        marks,
        [
            ("center".into(), '+'),
            ("radius".into(), '-'),
            ("style".into(), '~')
        ]
    );
    let methods: Vec<String> = circle.methods.iter().map(|(x, _)| x.name.clone()).collect();
    assert_eq!(methods, ["new", "restyle", "hidden", "private"]);
    // Generics as written; traits' supertraits and associated types.
    assert_eq!(
        ty("core_lib::shapes::Scene").decl.generics,
        ["'a", "K: Ord"]
    );
    assert_eq!(
        ty("core_lib::shapes::Shape").decl.supertraits,
        ["Named", "std::fmt::Debug"]
    );
    assert_eq!(ty("core_lib::shapes::Shape").decl.assoc_types, ["Unit"]);
    // A trait's associated constants are its members.
    let consts = |id: &str| -> Vec<String> {
        ty(id)
            .decl
            .fields
            .iter()
            .map(|f| format!("{}: {}", f.name, f.ty))
            .collect()
    };
    assert_eq!(consts("core_lib::shapes::Shape"), ["SIDES: usize"]);
    assert_eq!(consts("core_lib::shapes::Named"), ["KIND: &'static str"]);
    assert_eq!(ty("core_lib::shapes::Drawable").decl.generics, ["T: Shape"]);
    assert_eq!(circle.decl.derives, ["Debug", "Clone"]);
    // Modules: crate roots, inline modules, #[path] files, bin and example roots.
    let mods: Vec<&str> = m.modules.iter().map(|x| x.path.as_str()).collect();
    for want in [
        "core_lib",
        "core_lib::geo",
        "core_lib::geo::deep",
        "core_lib::shapes",
        "core_lib::odd",
        "core_lib::prelude",
        "app",
        "app::model",
        "app::ui",
    ] {
        assert!(mods.contains(&want), "module {want} in {mods:?}");
    }
    assert!(!mods.iter().any(|x| x.contains("elsewhere")), "{mods:?}");
    assert_eq!(
        ty("core_lib::odd::Odd").file.file_name().unwrap(),
        "odd_name.rs"
    );
    assert_eq!(m.types_in_module("core_lib::geo::deep").len(), 4);
}

#[test]
fn workspace_relations_composition_aggregation_association() {
    use RelKind::*;
    let pm = scan("ws-rels", &workspace_files());
    let m = &pm.model;
    assert_well_formed(m);
    let sc = "core_lib::shapes::Scene";
    let pt = "core_lib::geo::Point";
    let st = "core_lib::shapes::Style";
    let node = "core_lib::shapes::Node";
    let circle = "core_lib::shapes::Circle";
    // Owned by value, in a Box, a tuple, an array, an Option.
    assert!(has(m, sc, Composition, pt, Some("origin"), Some("1")));
    assert!(has(m, sc, Composition, pt, Some("pair"), Some("1")));
    assert!(has(m, sc, Composition, st, Some("pair"), Some("1")));
    assert!(has(m, sc, Composition, st, Some("extra"), Some("0..1")));
    assert!(has(
        m,
        sc,
        Composition,
        "core_lib::shapes::Tag",
        Some("tags"),
        Some("4")
    ));
    assert!(has(m, sc, Composition, st, Some("by_key"), Some("*")));
    // Shared: Rc/Arc, also through a type alias (`Shared<Node>` is an `Rc<RefCell<Node>>`).
    assert!(has(m, sc, Aggregation, node, Some("root"), Some("1")));
    assert!(has(
        m,
        sc,
        Aggregation,
        node,
        Some("shared_root"),
        Some("1")
    ));
    assert!(!has(
        m,
        sc,
        Composition,
        node,
        Some("shared_root"),
        Some("1")
    ));
    assert!(has(m, sc, Aggregation, circle, Some("by_name"), Some("*")));
    assert!(has(m, node, Aggregation, node, Some("children"), Some("*")));
    // References, Weak, trait objects.
    assert!(has(m, sc, Association, circle, Some("borrowed"), Some("1")));
    assert!(has(m, sc, Association, sc, Some("parent"), Some("0..1")));
    assert!(has(
        m,
        node,
        Association,
        node,
        Some("parent"),
        Some("0..1")
    ));
    assert!(has(
        m,
        sc,
        Association,
        "core_lib::shapes::Shape",
        Some("shapes"),
        Some("*")
    ));
    // PhantomData holds nothing.
    assert!(
        !m.relations
            .iter()
            .any(|r| r.from == sc && r.role.as_deref() == Some("marker") && r.kind == Composition)
    );
    assert!(has(m, sc, Association, st, Some("marker"), Some("1")));
    // An alias of a map: values counted.
    assert!(has(m, sc, Composition, pt, Some("points"), Some("*")));
    assert!(
        !m.relations
            .iter()
            .any(|r| r.to == "core_lib::PointMap" || r.to == "core_lib::Shared")
    );
    assert!(has(m, "core_lib::PointMap", Dependency, pt, None, None));
    // Enum variants.
    let op = "core_lib::shapes::Op";
    assert!(has(m, op, Composition, pt, Some("Move.to"), Some("1")));
    assert!(has(m, op, Composition, pt, Some("Line.0"), Some("1")));
    assert!(has(m, op, Composition, st, Some("Paint"), Some("1")));
    assert!(has(m, op, Composition, op, Some("Batch"), Some("*")));
    // Newtypes, macro-made types, raw identifiers.
    assert!(has(
        m,
        "core_lib::Wrapper",
        Composition,
        pt,
        Some("0"),
        Some("1")
    ));
    assert!(has(
        m,
        "core_lib::Macroed",
        Composition,
        "core_lib::UserId",
        Some("id"),
        Some("1")
    ));
    assert!(has(
        m,
        "core_lib::Match",
        Composition,
        pt,
        Some("r#type"),
        Some("1")
    ));
    // Nothing outside the project: no std types, no generics.
    assert!(
        !m.relations
            .iter()
            .any(|r| r.to.contains("std") || r.to.ends_with("::K"))
    );
}

#[test]
fn workspace_relations_realization_generalization_dependency() {
    use RelKind::*;
    let pm = scan("ws-real", &workspace_files());
    let m = &pm.model;
    let (circle, shape, named, describe) = (
        "core_lib::shapes::Circle",
        "core_lib::shapes::Shape",
        "core_lib::shapes::Named",
        "core_lib::shapes::Describe",
    );
    assert!(
        has(m, circle, Realization, shape, None, None),
        "path-qualified impl"
    );
    assert!(has(m, circle, Realization, named, None, None));
    // `impl Describe for &Circle` is Circle's; a blanket impl and Vec<Circle> are not.
    assert!(has(m, circle, Realization, describe, None, None));
    assert_eq!(m.relations.iter().filter(|r| r.to == describe).count(), 1);
    // Std traits draw nothing.
    assert!(
        !m.relations
            .iter()
            .any(|r| r.kind == Realization && r.from == circle && r.to.contains("Display"))
    );
    // Supertraits, also across crates and with a where clause.
    assert!(has(m, shape, Generalization, named, None, None));
    assert!(has(
        m,
        "core_lib::shapes::Drawable",
        Generalization,
        shape,
        None,
        None
    ));
    assert!(has(m, "app::ui::Widget", Generalization, shape, None, None));
    assert!(has(
        m,
        "app::ui::Window",
        Realization,
        "app::ui::Widget",
        None,
        None
    ));
    assert!(
        has(m, "core_lib::Macroed", Realization, named, None, None),
        "impl from a macro"
    );
    // Signatures: dependencies unless a stronger relation exists.
    assert!(has(
        m,
        "core_lib::shapes::Drawable",
        Dependency,
        "core_lib::shapes::Canvas",
        None,
        None
    ));
    assert!(has(
        m,
        circle,
        Dependency,
        "core_lib::shapes::Tag",
        None,
        None
    ));
    assert!(!has(
        m,
        circle,
        Dependency,
        "core_lib::shapes::Style",
        None,
        None
    ));
    let imps = m.implementors(shape);
    assert_eq!(imps.len(), 1);
    assert_eq!(imps[0].id, circle);
}

#[test]
fn workspace_relations_follow_reexports_across_crates() {
    use RelKind::*;
    let pm = scan("ws-reexport", &workspace_files());
    let m = &pm.model;
    let pt = "core_lib::geo::Point";
    // `use crate::App` where lib.rs says `pub use model::App`.
    assert!(has(
        m,
        "app::ui::Window",
        Composition,
        "app::model::App",
        Some("app"),
        Some("1")
    ));
    assert!(has(
        m,
        "app::bin::cli::Cli",
        Composition,
        "app::model::App",
        Some("app"),
        Some("0..1")
    ));
    let app = "app::model::App";
    // `pub use geo::Point`, `pub use geo::deep::Vec3 as V3`, a module's `pub use`.
    assert!(has(m, app, Composition, pt, Some("q"), Some("1")));
    assert!(has(m, app, Composition, pt, Some("p"), Some("1")));
    assert!(has(
        m,
        app,
        Composition,
        "core_lib::geo::deep::Vec3",
        Some("id"),
        Some("1")
    ));
    assert!(has(
        m,
        app,
        Composition,
        "core_lib::shapes::Circle",
        Some("c2"),
        Some("1")
    ));
    assert!(has(
        m,
        "app::examples::demo::Demo",
        Composition,
        app,
        Some("app"),
        Some("1")
    ));
}

#[test]
fn workspace_module_dependencies() {
    let pm = scan("ws-deps", &workspace_files());
    let m = &pm.model;
    let dep = |a: &str, b: &str| m.module_deps.iter().any(|d| d.from == a && d.to == b);
    assert!(dep("core_lib::shapes", "core_lib::geo"));
    assert!(dep("core_lib::odd", "core_lib::geo::deep"));
    assert!(dep("app::ui", "core_lib::shapes"));
    assert!(dep("app::model", "core_lib::shapes"));
    assert!(dep("core_lib::prelude", "core_lib::shapes"));
    assert!(!m.module_deps.iter().any(|d| d.from == d.to));
    assert!(
        m.module_deps.iter().all(|d| !d.in_cycle),
        "no cycles in this workspace"
    );
}

#[test]
fn three_hundred_types_in_one_module_are_all_read() {
    let mut src = String::new();
    for i in 0..320 {
        src.push_str(&format!(
            "/// Type {i}.\n#[derive(Debug)]\npub struct T{i} {{ pub next: Option<Box<T{}>>, pub all: Vec<T{}> }}\nimpl T{i} {{ pub fn get(&self) -> &T{} {{ self }} }}\n",
            (i + 1) % 320,
            (i + 7) % 320,
            i
        ));
    }
    let t0 = std::time::Instant::now();
    let pm = scan(
        "many",
        &[
            ("Cargo.toml", "[package]\nname = \"many\"\n"),
            ("src/lib.rs", &src),
        ],
    );
    assert!(t0.elapsed().as_secs() < 5, "took {:?}", t0.elapsed());
    let m = &pm.model;
    assert_eq!(m.types.len(), 320);
    assert_well_formed(m);
    // Two field relations per type (next, all), no duplicates; the method returns itself (no self dependency).
    assert_eq!(m.relations.len(), 640);
    assert!(has(
        m,
        "many::T319",
        RelKind::Composition,
        "many::T0",
        Some("next"),
        Some("0..1")
    ));
    assert_eq!(m.types[5].decl.doc, "Type 5.");
}

#[test]
fn long_signatures_and_weird_generics_do_not_break_the_reader() {
    let src = r#"
pub struct A;
pub struct B;
pub struct Long<'a, 'b: 'a, T, U: Iterator<Item = (A, B)> + Clone, const N: usize = 4>
where
    T: for<'x> Fn(&'x A) -> B + Send + 'static,
{
    pub f: Box<dyn for<'x> Fn(&'x A, B) -> Result<(A, B), std::io::Error> + Send + Sync + 'static>,
    pub g: [[A; N]; 3],
    pub h: *const A,
    pub i: &'a mut [B],
    pub j: fn(A) -> B,
    pub k: <U as Iterator>::Item,
    pub l: Option<Result<A, B>>,
}
impl<'a, 'b: 'a, T, U: Iterator<Item = (A, B)> + Clone, const N: usize> Long<'a, 'b, T, U, N>
where
    T: for<'x> Fn(&'x A) -> B + Send + 'static,
{
    pub fn very_long_name_with_many_parameters(&self, first: HashMap<String, Vec<Option<A>>>, second: impl Iterator<Item = B> + 'a, third: &mut dyn FnMut(A) -> B) -> Result<Vec<(A, B)>, Box<dyn std::error::Error + Send + Sync>> { unimplemented!() }
}
"#;
    let pm = scan(
        "long",
        &[
            ("Cargo.toml", "[package]\nname = \"lg\"\n"),
            ("src/lib.rs", src),
        ],
    );
    let m = &pm.model;
    assert_well_formed(m);
    let l = m.get("lg::Long").unwrap();
    assert_eq!(l.decl.generics.len(), 5, "{:?}", l.decl.generics);
    assert_eq!(l.decl.fields.len(), 7);
    assert_eq!(l.methods.len(), 1);
    assert!(
        has(
            m,
            "lg::Long",
            RelKind::Association,
            "lg::B",
            Some("i"),
            Some("*")
        ),
        "{}",
        dump(m)
    );
    assert!(
        has(
            m,
            "lg::Long",
            RelKind::Composition,
            "lg::A",
            Some("g"),
            Some("*")
        ),
        "{}",
        dump(m)
    );
    // An exact answer: the borrowed slice of B is a many-association, not a composition of A.
    assert!(!has(
        m,
        "lg::Long",
        RelKind::Association,
        "lg::A",
        Some("i"),
        Some("*")
    ));
}

#[test]
#[ignore = "tool: writes the model dump of the workspace fixture to UML_DUMP"]
fn dump_workspace() {
    let pm = scan("ws", &workspace_files());
    std::fs::write(
        std::env::var("UML_DUMP").expect("UML_DUMP"),
        dump(&pm.model),
    )
    .unwrap();
}

/// The repo's own crates as real-world input: the model reads each whole
/// crate quickly, finds about the declarations a text search finds, and
/// links only to types of the project.
#[test]
fn the_repos_own_crates_give_a_sane_model() {
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let re =
        regex::Regex::new(r"(?m)^\s*(pub(\([^)]*\))?\s+)?(struct|enum|trait|union)\s+[A-Za-z_]")
            .unwrap();
    for name in ["forge-kit", "ccl", "forge-core"] {
        let root = crates.join(name);
        assert!(
            root.join("Cargo.toml").exists(),
            "{name} is part of the repo"
        );
        let files = crate::workspace::project_files(&root);
        let t0 = std::time::Instant::now();
        let pm = ProjectModel::scan(&root, Box::new(RustFrontend), &files);
        let took = t0.elapsed();
        let m = &pm.model;
        let t1 = std::time::Instant::now();
        let all: Vec<&FileModel> = pm.files.values().map(|e| &e.model).collect();
        let again = Model::resolve(&all);
        if std::env::var("UML_SPOT").is_ok() {
            println!(
                "{name}: scan {took:?}, of it resolve {:?} ({} types)",
                t1.elapsed(),
                again.types.len()
            );
        }
        assert_well_formed(m);
        let mut declared = 0usize;
        for f in pm.files.keys() {
            declared += re
                .find_iter(&std::fs::read_to_string(f).unwrap_or_default())
                .count();
        }
        let (aliases, cfg_test_slack) = (
            m.types
                .iter()
                .filter(|t| t.kind() == TypeKind::Alias)
                .count(),
            // `#[cfg(test)]` modules and function-local types are text matches the model skips.
            declared / 4,
        );
        let n = m.types.len() - aliases;
        assert!(
            n <= declared + 200,
            "{name}: {n} types, {declared} declarations by text"
        );
        assert!(
            n + cfg_test_slack >= declared,
            "{name}: {n} types, {declared} declarations by text"
        );
        assert!(
            pm.problem_files().len() < 5,
            "{name}: {:?}",
            pm.problem_files()
        );
        assert!(took.as_secs() < 20, "{name} took {took:?}");
        if std::env::var("UML_SPOT").is_ok() {
            println!(
                "{name}: {} files, {} types ({declared} by text, {aliases} aliases), {} relations, {} modules, {took:?}",
                pm.files.len(),
                m.types.len(),
                m.relations.len(),
                m.modules.len()
            );
            for t in m.types.iter().step_by((m.types.len() / 14).max(1)).take(14) {
                println!(
                    "  {} [{}] fields={} methods={}",
                    t.id,
                    t.stereotype(),
                    t.decl.fields.len(),
                    t.methods.len() + t.decl.methods.len()
                );
                for r in m.relations.iter().filter(|r| r.from == t.id).take(8) {
                    println!(
                        "      {:?} -> {} {:?} {:?}",
                        r.kind, r.to, r.role, r.multiplicity
                    );
                }
            }
        }
    }
}

// ---- Craw ----------------------------------------------------------------

const CRAW_MAIN: &str = r####"# The app.
from models.shapes import Shape, Circle
import util.helpers as h
from .local import Thing

trait Drawable:
    def draw(self)
    def area(self) -> Float

struct Vec2(x: Float, y: Float)

data Point(x: Int, y: Int)
data User(id: Int, name: String = "Guest", tags: List[String] = [], home: Point = None)

class Animal:
    name = ""
    _secret = 1
    __hidden = 2
    owner: User = None
    engine = Engine()
    def init(self, name):
        self.name = name
        self.pos = Point(0, 0)
    def speak(self) -> String:
        return self.name
    static def create(name) -> Animal:
        return Animal(name)
    def _helper(self):
        pass

class Engine:
    power = 0

class Dog extends Animal with Drawable, Walker:
    tricks = None
    def draw(self):
        pass

class Pair(first, second):
    def swapped(self):
        return Pair(self.second, self.first)

component Button:
    published property caption = ""
    published property enabled: Bool = True
    property count = 0
    event Click(sender)
    event Changed(sender, value)
    def press(self):
        self.Click(self)

component Window extends Button:
    published property child: Button = None
    published property title = ""
    property area:
        get:
            return self.w * self.h
        set(v):
            pass

impl Drawable for Vec2:
    def draw(self):
        pass
    def area(self) -> Float:
        return 0.0

impl Vec2:
    def length(self) -> Float:
        return 0.0

template log(msg, val):
    print(msg, val)

macro expect(cond, msg):
    pass

data Wide(
    alpha: Int,
    beta: String = "b"
)

class Z extends models.shapes.Hub:
    pass

class Holder:
    items = []
    count = 0
    ratio = 1.5
    ok = True
    label = "x"
    owner: User = None
    def init(self):
        self.p: Point = Point(1, 2)
        self.q = None
        self.z = Z()

def main():
    d = Dog("rex")
"####;

const CRAW_SHAPES: &str = r####"data Shape(kind)
data Circle(r)
class Hub:
    shapes: List[Shape] = []
    first: Circle = None
"####;

fn craw_scan(name: &str, files: &[(&str, &str)]) -> ProjectModel {
    let dir = std::env::temp_dir()
        .join(format!("umlcraw-{}-{name}", std::process::id()))
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    let mut all: Vec<PathBuf> = Vec::new();
    for (p, text) in files {
        let path = dir.join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        all.push(path);
    }
    ProjectModel::scan(&dir, symbols::frontend("craw").unwrap(), &all)
}

fn craw_main() -> ProjectModel {
    craw_scan(
        "app",
        &[
            ("craw.toml", "name = \"x\"\nentry = \"main.craw\"\n"),
            ("main.craw", CRAW_MAIN),
            ("models/shapes.craw", CRAW_SHAPES),
        ],
    )
}

#[test]
fn craw_types_kinds_members_and_visibility() {
    let pm = craw_main();
    let m = &pm.model;
    assert_well_formed(m);
    let ty = |n: &str| {
        m.get(&format!("app::main::{n}"))
            .unwrap_or_else(|| panic!("no {n}"))
    };
    for (n, st) in [
        ("Drawable", "trait"),
        ("Vec2", "struct"),
        ("Point", "data"),
        ("Animal", "class"),
        ("Button", "component"),
        ("Window", "component"),
        ("Wide", "data"),
    ] {
        assert_eq!(ty(n).stereotype(), st, "{n}");
    }
    // Templates, macros and functions are not types.
    assert!(m.find_by_name("log").is_empty() && m.find_by_name("expect").is_empty());
    let fields = |n: &str| -> Vec<String> {
        ty(n)
            .decl
            .fields
            .iter()
            .map(|f| format!("{}{}:{}", f.vis.mark(), f.name, f.ty))
            .collect()
    };
    // Constructor arguments (also over several lines), defaults, annotations.
    assert_eq!(fields("Point"), ["+x:Int", "+y:Int"]);
    assert_eq!(fields("Wide"), ["+alpha:Int", "+beta:String"]);
    assert_eq!(
        fields("User"),
        [
            "+id:Int",
            "+name:String",
            "+tags:Vec<String>",
            "+home:Option<Point>"
        ]
    );
    // Fields: `name = value` (typed by the value), `_x` protected, `__x` private, `self.x = ...` in methods.
    assert_eq!(
        fields("Animal"),
        [
            "+name:String",
            "#_secret:Int",
            "-__hidden:Int",
            "+owner:Option<User>",
            "+engine:Engine",
            "+pos:Point"
        ]
    );
    assert_eq!(
        fields("Holder"),
        [
            "+items:List",
            "+count:Int",
            "+ratio:Float",
            "+ok:Bool",
            "+label:String",
            "+owner:Option<User>",
            "+p:Point",
            "+q:",
            "+z:Z"
        ]
    );
    // Properties, published ones public, events as methods.
    assert_eq!(
        fields("Button"),
        ["+caption:String", "+enabled:Bool", "+count:Int"]
    );
    assert_eq!(ty("Button").decl.fields[0].doc, "published property");
    let meths = |n: &str| -> Vec<String> {
        ty(n)
            .methods
            .iter()
            .map(|(x, _)| x)
            .chain(ty(n).decl.methods.iter())
            .map(|x| x.uml())
            .collect()
    };
    assert_eq!(
        meths("Button"),
        ["Click(sender)", "Changed(sender, value)", "press()"]
    );
    assert_eq!(
        meths("Animal"),
        [
            "init(name)",
            "speak(): String",
            "create(name): Animal",
            "_helper()"
        ]
    );
    assert!(
        ty("Animal")
            .methods
            .iter()
            .find(|(x, _)| x.name == "create")
            .unwrap()
            .0
            .is_static()
    );
    assert_eq!(ty("Animal").methods[3].0.vis.mark(), '#');
    // `impl Type:` adds methods; `impl Trait for Type:` realizes.
    assert_eq!(meths("Vec2"), ["length(): Float"]);
    assert_eq!(meths("Drawable"), ["draw()", "area(): Float"]);
    // Modules by file, the entry's module is the file's.
    assert!(m.get("app::models::shapes::Hub").is_some());
}

#[test]
fn craw_relations_and_imports() {
    use RelKind::*;
    let pm = craw_main();
    let m = &pm.model;
    let id = |n: &str| format!("app::main::{n}");
    assert!(has(
        m,
        &id("Dog"),
        Generalization,
        &id("Animal"),
        None,
        None
    ));
    assert!(has(
        m,
        &id("Window"),
        Generalization,
        &id("Button"),
        None,
        None
    ));
    assert!(
        has(m, &id("Dog"), Realization, &id("Drawable"), None, None),
        "`with` traits"
    );
    assert!(
        has(m, &id("Vec2"), Realization, &id("Drawable"), None, None),
        "`impl Trait for T`"
    );
    assert!(
        !m.relations.iter().any(|r| r.to.ends_with("Walker")),
        "unknown trait is not drawn"
    );
    // Dotted base class resolved through the module path.
    assert!(has(
        m,
        &id("Z"),
        Generalization,
        "app::models::shapes::Hub",
        None,
        None
    ));
    // Field types: constructed, annotated, optional, listed.
    assert!(has(
        m,
        &id("Animal"),
        Composition,
        &id("Engine"),
        Some("engine"),
        Some("1")
    ));
    assert!(has(
        m,
        &id("Animal"),
        Composition,
        &id("Point"),
        Some("pos"),
        Some("1")
    ));
    assert!(has(
        m,
        &id("Animal"),
        Composition,
        &id("User"),
        Some("owner"),
        Some("0..1")
    ));
    assert!(has(
        m,
        &id("User"),
        Composition,
        &id("Point"),
        Some("home"),
        Some("0..1")
    ));
    assert!(has(
        m,
        &id("Window"),
        Composition,
        &id("Button"),
        Some("child"),
        Some("0..1")
    ));
    assert!(has(
        m,
        "app::models::shapes::Hub",
        Composition,
        "app::models::shapes::Shape",
        Some("shapes"),
        Some("*")
    ));
    // Literals draw nothing.
    assert!(!m.relations.iter().any(|r| r.from == id("Holder")
        && matches!(r.role.as_deref(), Some("items" | "count" | "label"))));
    // Imports are module dependencies, relative or not; unknown modules are not drawn.
    assert!(
        m.module_deps
            .iter()
            .any(|d| d.from == "app::main" && d.to == "app::models::shapes")
    );
    assert!(
        m.module_deps
            .iter()
            .all(|d| m.modules.iter().any(|x| x.path == d.to))
    );
}

/// The tutorial lessons, solutions and the templates: real Craw, read whole.
#[test]
fn craw_tutorials_and_templates_read_sanely() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let lessons = root.join("final-forge/assets/tutorials/craw/lessons");
    assert!(
        lessons.exists(),
        "the Craw tutorial lessons are part of the repo"
    );
    let files = crate::workspace::project_files(&lessons);
    let t0 = std::time::Instant::now();
    let pm = ProjectModel::scan(&lessons, symbols::frontend("craw").unwrap(), &files);
    assert!(t0.elapsed().as_secs() < 3, "{:?}", t0.elapsed());
    let m = &pm.model;
    assert_well_formed(m);
    let get = |module: &str, n: &str| {
        m.types
            .iter()
            .find(|t| t.decl.name == n && t.decl.module.ends_with(module))
            .unwrap_or_else(|| panic!("no {module}::{n}"))
    };
    let (animal, dog) = (
        get("lesson09_classes", "Animal"),
        get("lesson09_classes", "Dog"),
    );
    assert_eq!(dog.decl.supertraits, ["Animal"]);
    assert!(
        m.relations
            .iter()
            .any(|r| r.from == dog.id && r.to == animal.id && r.kind == RelKind::Generalization)
    );
    assert!(
        m.relations
            .iter()
            .any(|r| r.from == get("lesson09_classes", "Square").id
                && r.to == get("lesson09_classes", "Rectangle").id
                && r.kind == RelKind::Generalization)
    );
    assert_eq!(get("lesson09_classes", "Pair").decl.fields.len(), 2);
    assert_eq!(get("lesson08_data_classes", "User").decl.fields.len(), 2);
    assert_eq!(
        get("lesson08_data_classes", "Item").decl.stereotype(),
        "data"
    );
    let window = get("lesson19_forms", "Window");
    assert_eq!(window.decl.supertraits, ["Widget"]);
    let button = get("lesson10_components_events", "Button");
    assert!(
        button
            .decl
            .fields
            .iter()
            .any(|f| f.name == "caption" && f.vis.is_public())
    );
    assert!(button.methods.iter().any(|(x, _)| x.doc == "event"));
    // Imports of the modules lesson: geom is a package.
    assert!(
        m.module_deps
            .iter()
            .any(|d| d.from.ends_with("lesson12_modules") && d.to.contains("geom")),
        "{:?}",
        m.module_deps
    );
}

/// `UML_CRAW_ROOT=<dir> cargo test -p forge-kit --lib scan_craw_root -- --ignored --nocapture`.
#[test]
#[ignore = "tool: prints the model of a Craw project (UML_CRAW_ROOT)"]
fn scan_craw_root() {
    let Ok(root) = std::env::var("UML_CRAW_ROOT") else {
        return;
    };
    let root = PathBuf::from(root);
    let files = crate::workspace::project_files(&root);
    let t0 = std::time::Instant::now();
    let pm = ProjectModel::scan(&root, symbols::frontend("craw").unwrap(), &files);
    println!(
        "{} files, {} types, {:?}",
        pm.files.len(),
        pm.model.types.len(),
        t0.elapsed()
    );
    println!("{}", dump(&pm.model));
}

#[test]
fn test_only_items_and_type_parameters_are_not_drawn() {
    let src = r#"
pub struct Tag;
pub struct Style;
pub struct Wrap<Tag> { pub t: Tag, pub s: Style }
pub struct Plain { pub tag: Tag }
impl Plain {
    pub fn real(&self) {}
    #[cfg(test)]
    pub fn only_in_tests(&self) {}
    pub fn generic<Style>(&self, s: Style) -> Style { s }
}
#[cfg(test)]
pub struct TestHelper;
#[cfg(test)]
impl Plain { pub fn more_test_code(&self) {} }
#[cfg(all(test, feature = "x"))]
struct AlsoTest;
#[cfg(not(test))]
pub struct Real;
"#;
    let pm = scan(
        "cfg",
        &[
            ("Cargo.toml", "[package]\nname = \"c\"\n"),
            ("src/lib.rs", src),
        ],
    );
    let m = &pm.model;
    assert!(m.get("c::TestHelper").is_none() && m.get("c::AlsoTest").is_none());
    assert!(m.get("c::Real").is_some(), "cfg(not(test)) is real code");
    let names: Vec<&str> = m
        .get("c::Plain")
        .unwrap()
        .methods
        .iter()
        .map(|(x, _)| x.name.as_str())
        .collect();
    assert_eq!(names, ["real", "generic"]);
    // `Tag` in `Wrap<Tag>` is its parameter, not the project's `Tag`; `Style` there is the project's.
    assert!(!has(
        m,
        "c::Wrap",
        RelKind::Composition,
        "c::Tag",
        Some("t"),
        Some("1")
    ));
    assert!(has(
        m,
        "c::Wrap",
        RelKind::Composition,
        "c::Style",
        Some("s"),
        Some("1")
    ));
    assert!(has(
        m,
        "c::Plain",
        RelKind::Composition,
        "c::Tag",
        Some("tag"),
        Some("1")
    ));
    // `generic<Style>` takes its own `Style`: no dependency on the project's.
    assert!(
        !m.relations
            .iter()
            .any(|r| r.from == "c::Plain" && r.to == "c::Style")
    );
}

#[test]
fn name_resolution_follows_the_compilers_precedence_and_import_forms() {
    use RelKind::*;
    let lib = r#"
pub mod a { pub struct Node; pub struct C; pub trait Shape {} }
pub mod b { pub struct Node; pub struct Other; }
pub mod e { pub struct F; pub struct G; pub mod inner { pub struct Thing; } pub use inner as outer; }
pub mod prelude { pub use crate::a::{Node as AN, Shape}; pub use crate::e::F; }
pub mod user {
    use crate::b::*;
    use crate::a::Node;
    use crate::{a::{C as D, Shape}, e::{F, inner::Thing}};
    pub type Boxed = Box<dyn Shape>;
    pub struct U {
        pub n: Node,
        pub o: Other,
        pub d: D,
        pub f: F,
        pub t: Thing,
        pub b: Boxed,
        pub q: crate::e::outer::Thing,
    }
}
pub mod glob {
    use crate::prelude::*;
    pub struct G1 { pub n: AN, pub f: F, pub s: Box<dyn Shape> }
}
pub mod local {
    use super::b::Node as BNode;
    pub struct Node;
    pub struct L { pub mine: Node, pub other: BNode, pub sup: super::a::C, pub slf: self::Node }
}
"#;
    let pm = scan(
        "names",
        &[
            ("Cargo.toml", "[package]\nname = \"n\"\n"),
            ("src/lib.rs", lib),
        ],
    );
    let m = &pm.model;
    assert_well_formed(m);
    let u = "n::user::U";
    // An explicit `use` beats a glob.
    assert!(
        has(m, u, Composition, "n::a::Node", Some("n"), Some("1")),
        "explicit beats glob\n{}",
        dump(m)
    );
    assert!(
        has(m, u, Composition, "n::b::Other", Some("o"), Some("1")),
        "glob"
    );
    assert!(
        has(m, u, Composition, "n::a::C", Some("d"), Some("1")),
        "`C as D`"
    );
    assert!(
        has(m, u, Composition, "n::e::F", Some("f"), Some("1")),
        "nested group"
    );
    assert!(has(
        m,
        u,
        Composition,
        "n::e::inner::Thing",
        Some("t"),
        Some("1")
    ));
    assert!(
        has(m, u, Association, "n::a::Shape", Some("b"), Some("1")),
        "alias of Box<dyn Trait>"
    );
    assert!(
        has(
            m,
            u,
            Composition,
            "n::e::inner::Thing",
            Some("q"),
            Some("1")
        ),
        "module alias via pub use"
    );
    let g = "n::glob::G1";
    assert!(
        has(m, g, Composition, "n::a::Node", Some("n"), Some("1")),
        "re-export glob with rename"
    );
    assert!(has(m, g, Composition, "n::e::F", Some("f"), Some("1")));
    assert!(has(m, g, Association, "n::a::Shape", Some("s"), Some("1")));
    let l = "n::local::L";
    assert!(
        has(m, l, Composition, "n::local::Node", Some("mine"), Some("1")),
        "own module first"
    );
    assert!(
        has(m, l, Composition, "n::b::Node", Some("other"), Some("1")),
        "`use as`"
    );
    assert!(has(m, l, Composition, "n::a::C", Some("sup"), Some("1")));
    assert!(has(
        m,
        l,
        Composition,
        "n::local::Node",
        Some("slf"),
        Some("1")
    ));
}
