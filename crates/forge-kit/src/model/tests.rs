//! The model on sample code: declarations, relations, modules, and the
//! code the diagrams generate (exact text).

use super::edits::RustCodeGen;
use super::rust::{RustFrontend, parse_text};
use super::*;

const SHAPES: &str = r#"
use std::rc::Rc;
use crate::geo::Point;

/// Something drawable.
pub trait Shape: Named + std::fmt::Debug {
    type Unit;
    /// Its area.
    fn area(&self) -> f64;
    fn scale(&mut self, by: f64) {
        let _ = by;
    }
    fn new_default() -> Self where Self: Sized;
}

pub trait Named {
    fn name(&self) -> String;
}

#[derive(Debug, Clone, PartialEq)]
pub struct Circle {
    pub center: Point,
    radius: f64,
    pub(crate) style: Option<Rc<Style>>,
}

#[derive(Debug)]
pub struct Group<T: Shape> {
    pub items: Vec<Box<T>>,
    parent: Option<std::rc::Weak<Group<T>>>,
    lookup: std::collections::HashMap<String, Style>,
}

pub struct Style(pub u32, String);

pub enum Kind {
    Round { r: f64 },
    Square(f64),
    Empty,
}

impl Circle {
    pub fn new(center: Point, radius: f64) -> Self {
        Circle { center, radius, style: None }
    }
    fn styled(&self, s: &Style) -> bool {
        true
    }
}

impl Shape for Circle {
    type Unit = f64;
    fn area(&self) -> f64 {
        3.14 * self.radius * self.radius
    }
    fn new_default() -> Self {
        todo!()
    }
}

impl Named for Circle {
    fn name(&self) -> String {
        "circle".into()
    }
}

impl std::fmt::Display for Circle {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    struct Hidden;
}
"#;

const GEO: &str = r#"
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

pub mod inner {
    use super::Point;
    pub struct Segment(pub Point, pub Point);
    pub fn length(s: &Segment) -> f64 {
        crate::shapes::helper();
        0.0
    }
}
"#;

fn files() -> Vec<FileModel> {
    let mut a = parse_text("app::shapes", SHAPES);
    a.path = PathBuf::from("src/shapes.rs");
    let mut b = parse_text("app::geo", GEO);
    b.path = PathBuf::from("src/geo.rs");
    let mut c = parse_text("app", "mod shapes;\nmod geo;\nuse geo::inner;\n");
    c.path = PathBuf::from("src/lib.rs");
    vec![a, b, c]
}

fn model() -> Model {
    let f = files();
    Model::resolve(&f.iter().collect::<Vec<_>>())
}

#[test]
fn model_reads_structs_fields_visibility_derives_and_generics() {
    let f = parse_text("app::shapes", SHAPES);
    let names: Vec<&str> = f.types.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(
        names,
        ["Shape", "Named", "Circle", "Group", "Style", "Kind"],
        "the test module's types are left out"
    );
    let c = f.types.iter().find(|t| t.name == "Circle").unwrap();
    assert_eq!(c.kind(), TypeKind::Struct);
    assert_eq!(c.derives, ["Debug", "Clone", "PartialEq"]);
    let fields: Vec<(&str, &str, char)> = c
        .fields
        .iter()
        .map(|x| (x.name.as_str(), x.ty.as_str(), x.vis.mark()))
        .collect();
    assert_eq!(
        fields,
        [
            ("center", "Point", '+'),
            ("radius", "f64", '-'),
            ("style", "Option<Rc<Style>>", '~')
        ]
    );
    assert_eq!(
        &SHAPES[c.name_span.start_byte..c.name_span.end_byte],
        "Circle"
    );
    assert_eq!(
        c.span.start.line,
        SHAPES[..c.span.start_byte].matches('\n').count()
    );
    let g = f.types.iter().find(|t| t.name == "Group").unwrap();
    assert_eq!(g.generics, ["T: Shape"]);
    let s = f.types.iter().find(|t| t.name == "Style").unwrap();
    assert!(s.tuple);
    assert_eq!(
        s.fields
            .iter()
            .map(|x| (x.name.as_str(), x.vis.is_public()))
            .collect::<Vec<_>>(),
        [("0", true), ("1", false)]
    );
    let k = f.types.iter().find(|t| t.name == "Kind").unwrap();
    let vs: Vec<(&str, usize, bool)> = k
        .variants
        .iter()
        .map(|v| (v.name.as_str(), v.fields.len(), v.tuple))
        .collect();
    assert_eq!(
        vs,
        [
            ("Round", 1, false),
            ("Square", 1, true),
            ("Empty", 0, false)
        ]
    );
}

#[test]
fn model_reads_traits_and_impls() {
    let f = parse_text("app::shapes", SHAPES);
    let sh = f.types.iter().find(|t| t.name == "Shape").unwrap();
    assert_eq!(sh.kind(), TypeKind::Trait);
    assert_eq!(sh.supertraits, ["Named", "std::fmt::Debug"]);
    assert_eq!(sh.assoc_types, ["Unit"]);
    assert_eq!(sh.doc, "Something drawable.");
    let ms: Vec<(&str, bool, bool)> = sh
        .methods
        .iter()
        .map(|m| (m.name.as_str(), m.has_body, m.is_static()))
        .collect();
    assert_eq!(
        ms,
        [
            ("area", false, false),
            ("scale", true, false),
            ("new_default", false, true)
        ]
    );
    assert_eq!(sh.methods[0].signature, "fn area(&self) -> f64");
    assert_eq!(sh.methods[0].doc, "Its area.");
    assert_eq!(sh.methods[1].uml(), "scale(by: f64)");
    let impls: Vec<(&str, Option<&str>)> = f
        .impls
        .iter()
        .map(|i| (i.self_name.as_str(), i.trait_path.as_deref()))
        .collect();
    assert_eq!(
        impls,
        [
            ("Circle", None),
            ("Circle", Some("Shape")),
            ("Circle", Some("Named")),
            ("Circle", Some("std::fmt::Display"))
        ]
    );
    assert_eq!(
        f.impls[0]
            .methods
            .iter()
            .map(|m| (m.name.as_str(), m.vis.mark()))
            .collect::<Vec<_>>(),
        [("new", '+'), ("styled", '-')]
    );
    assert_eq!(
        f.impls[1].assoc_types,
        [("Unit".to_string(), "f64".to_string())]
    );
}

#[test]
fn model_resolves_types_implementations_and_associations() {
    let m = model();
    let c = m.get("app::shapes::Circle").unwrap();
    assert_eq!(c.methods.len(), 2);
    let traits: Vec<(Option<&str>, &str)> = c
        .impls
        .iter()
        .map(|i| (i.trait_id.as_deref(), i.trait_ty.as_str()))
        .collect();
    assert_eq!(
        traits,
        [
            (Some("app::shapes::Shape"), "Shape"),
            (Some("app::shapes::Named"), "Named"),
            (None, "std::fmt::Display")
        ]
    );
    assert_eq!(
        m.implementors("app::shapes::Named")
            .iter()
            .map(|t| t.id.as_str())
            .collect::<Vec<_>>(),
        ["app::shapes::Circle"]
    );
    let rel = |from: &str, to: &str| -> Vec<(RelKind, Option<String>, Option<String>)> {
        m.relations
            .iter()
            .filter(|r| r.from.ends_with(from) && r.to.ends_with(to))
            .map(|r| (r.kind, r.role.clone(), r.multiplicity.clone()))
            .collect()
    };
    // `use crate::geo::Point`: composition, one.
    assert_eq!(
        rel("::Circle", "::Point"),
        [(
            RelKind::Composition,
            Some("center".into()),
            Some("1".into())
        )]
    );
    // `Option<Rc<Style>>`: shared, at most one.
    assert_eq!(
        rel("::Circle", "::Style"),
        [(
            RelKind::Aggregation,
            Some("style".into()),
            Some("0..1".into())
        )]
    );
    assert_eq!(
        rel("::Circle", "::Shape"),
        [(RelKind::Realization, None, None)]
    );
    // `Vec<Box<T>>` names no project type; `Option<Weak<Group<T>>>` refers
    // to the group (association, at most one); a map's values count.
    assert_eq!(
        rel("::Group", "::Group"),
        [(
            RelKind::Association,
            Some("parent".into()),
            Some("0..1".into())
        )]
    );
    assert_eq!(
        rel("::Group", "::Style"),
        [(
            RelKind::Composition,
            Some("lookup".into()),
            Some("*".into())
        )]
    );
    assert_eq!(
        rel("::Shape", "::Named"),
        [(RelKind::Generalization, None, None)]
    );
    // `styled(&self, s: &Style)`: Circle already aggregates Style, so no
    // extra dependency.
    assert!(
        rel("::Circle", "::Style")
            .iter()
            .all(|r| r.0 != RelKind::Dependency)
    );
    // The inline module's tuple struct composes two points.
    assert_eq!(
        rel("::Segment", "::Point"),
        [
            (RelKind::Composition, Some("0".into()), Some("1".into())),
            (RelKind::Composition, Some("1".into()), Some("1".into()))
        ]
    );
}

#[test]
fn model_finds_modules_and_their_dependencies() {
    let m = model();
    let mods: Vec<&str> = m.modules.iter().map(|x| x.path.as_str()).collect();
    assert_eq!(mods, ["app", "app::geo", "app::geo::inner", "app::shapes"]);
    let deps: Vec<(&str, &str)> = m
        .module_deps
        .iter()
        .map(|d| (d.from.as_str(), d.to.as_str()))
        .collect();
    assert!(deps.contains(&("app::shapes", "app::geo")), "{deps:?}");
    assert!(
        deps.contains(&("app::geo::inner", "app::shapes")),
        "written-out paths count: {deps:?}"
    );
    assert!(deps.contains(&("app", "app::geo::inner")), "{deps:?}");
    // shapes -> geo -> (inner ->) shapes is not a cycle at module level
    // unless inner's parent counts: geo::inner -> shapes -> geo is not
    // inner, so no edge is cyclic here.
    assert!(m.module_deps.iter().all(|d| !d.in_cycle));
    assert_eq!(
        cycle_edges(&[("a", "b"), ("b", "c"), ("c", "a"), ("c", "d")]),
        [true, true, true, false]
    );
}

#[test]
fn type_uses_say_how_and_how_many() {
    use typeref::{Ownership::*, analyze};
    let k = |t: &str| {
        analyze(t)
            .into_iter()
            .map(|u| (u.path, u.kind, u.multiplicity))
            .collect::<Vec<_>>()
    };
    assert_eq!(k("Vec<Box<Node>>"), [("Node".into(), Owned, "*".into())]);
    assert_eq!(
        k("Option<Arc<Mutex<Db>>>"),
        [("Db".into(), Shared, "0..1".into())]
    );
    assert_eq!(
        k("&'a mut Parser<'a>"),
        [("Parser".into(), Borrowed, "1".into())]
    );
    assert_eq!(k("[Cell; 9]"), [("Cell".into(), Owned, "9".into())]);
    assert_eq!(
        k("(A, crate::b::B)"),
        [
            ("A".into(), Owned, "1".into()),
            ("crate::b::B".into(), Owned, "1".into())
        ]
    );
    // A closure's argument and result types are not held.
    assert_eq!(
        k("Box<dyn Fn(u8) -> Out + Send>"),
        [("Send".into(), Borrowed, "1".into())]
    );
    assert_eq!(
        k("Cell"),
        [("Cell".into(), Owned, "1".into())],
        "a project's own Cell"
    );
    assert_eq!(
        k("Box<dyn Shape + Send>"),
        [
            ("Shape".into(), Borrowed, "1".into()),
            ("Send".into(), Borrowed, "1".into())
        ]
    );
    assert_eq!(
        k("HashMap<Key, Vec<Item>>"),
        [
            ("Item".into(), Owned, "*".into()),
            ("Key".into(), Borrowed, "*".into())
        ]
    );
}

#[test]
fn source_files_follow_the_cargo_layout() {
    let dir = std::env::temp_dir().join(format!("rs-model-layout-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src/a")).unwrap();
    std::fs::create_dir_all(dir.join("sub/src")).unwrap();
    std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"my-app\"\n").unwrap();
    std::fs::write(
        dir.join("sub/Cargo.toml"),
        "[package]\nname = \"sub\"\n[lib]\nname = \"sublib\"\n",
    )
    .unwrap();
    let files: Vec<PathBuf> = [
        "Cargo.toml",
        "sub/Cargo.toml",
        "src/main.rs",
        "src/a/mod.rs",
        "src/a/b.rs",
        "sub/src/lib.rs",
        "build.rs",
    ]
    .iter()
    .map(|f| dir.join(f))
    .collect();
    let sf = RustFrontend.source_files(&dir, &files);
    let got: Vec<(String, String)> = sf
        .iter()
        .map(|s| {
            (
                s.path
                    .strip_prefix(&dir)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/"),
                s.module.clone(),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            ("src/a/b.rs".to_string(), "my_app::a::b".to_string()),
            ("src/a/mod.rs".into(), "my_app::a".into()),
            ("src/main.rs".into(), "my_app".into()),
            ("sub/src/lib.rs".into(), "sublib".into())
        ]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn project_model_updates_incrementally() {
    let dir = std::env::temp_dir().join(format!("rs-model-incr-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"p\"\n").unwrap();
    std::fs::write(
        dir.join("src/lib.rs"),
        "pub struct A { b: B }\npub struct B;\n",
    )
    .unwrap();
    let files = vec![dir.join("Cargo.toml"), dir.join("src/lib.rs")];
    let mut pm = ProjectModel::scan(&dir, Box::new(RustFrontend), &files);
    assert_eq!(pm.model.types.len(), 2);
    assert_eq!(pm.model.relations.len(), 1);
    let g = pm.generation;
    // The same text: nothing to do.
    assert!(!pm.update_text(
        &dir.join("src/lib.rs"),
        "pub struct A { b: B }\npub struct B;\n"
    ));
    // An editor's text: a new type and field.
    assert!(pm.update_text(
        &dir.join("src/lib.rs"),
        "pub struct A { b: B, c: Vec<C> }\npub struct B;\npub struct C;\n"
    ));
    assert!(pm.generation > g);
    assert_eq!(pm.model.types.len(), 3);
    assert_eq!(
        pm.model
            .relations
            .iter()
            .filter(|r| r.to == "p::C")
            .map(|r| r.multiplicity.clone().unwrap())
            .collect::<Vec<_>>(),
        ["*"]
    );
    // A new file on disk.
    std::fs::write(dir.join("src/more.rs"), "pub enum E { X }\n").unwrap();
    let files = vec![
        dir.join("Cargo.toml"),
        dir.join("src/lib.rs"),
        dir.join("src/more.rs"),
    ];
    assert!(pm.refresh_from_disk(&files, &[dir.join("src/lib.rs")]));
    assert!(pm.model.get("p::more::E").is_some());
    assert_eq!(pm.model.types.len(), 4, "lib.rs keeps the editor's text");
    // KIT-17: a removed file leaves the index too.
    assert!(pm.file(&dir.join("src/more.rs")).is_some());
    std::fs::remove_file(dir.join("src/more.rs")).unwrap();
    assert!(pm.refresh_from_disk(&files[..2], &[]));
    assert!(pm.file(&dir.join("src/more.rs")).is_none());
    assert!(!pm.index.values().any(|p| p.ends_with("more.rs")));
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- code generation --------------------------------------------------------

fn apply_gen(src: &str, f: impl Fn(&RustCodeGen, &str) -> Result<TextEdit, String>) -> String {
    let e = f(&RustCodeGen, src).unwrap();
    e.apply(src)
}

#[test]
fn codegen_adds_fields() {
    let src = "pub struct A {\n    pub x: u8,\n    y: u8\n}\n";
    assert_eq!(
        apply_gen(src, |g, s| g.add_field(s, "A", "z", "Vec<B>", true)),
        "pub struct A {\n    pub x: u8,\n    y: u8,\n    pub z: Vec<B>,\n}\n"
    );
    let src = "mod m {\n    struct A {}\n}\n";
    assert_eq!(
        apply_gen(src, |g, s| g.add_field(s, "A", "z", "u8", false)),
        "mod m {\n    struct A {\n        z: u8,\n    }\n}\n"
    );
    let src = "struct A { x: u8 }\n";
    assert_eq!(
        apply_gen(src, |g, s| g.add_field(s, "A", "z", "u8", false)),
        "struct A {\n    x: u8,\n    z: u8,\n}\n"
    );
    assert_eq!(
        apply_gen("struct U;\n", |g, s| g.add_field(s, "U", "a", "i32", true)),
        "struct U {\n    pub a: i32,\n}\n"
    );
    assert_eq!(
        apply_gen("struct T(u8);\n", |g, s| g
            .add_field(s, "T", "", "String", true)),
        "struct T(u8, pub String);\n"
    );
    assert!(
        RustCodeGen
            .add_field("enum E { A }", "E", "x", "u8", false)
            .is_err()
    );
    assert!(
        RustCodeGen
            .add_field(src_dup(), "A", "x", "u8", false)
            .unwrap_err()
            .contains("already")
    );
}

fn src_dup() -> &'static str {
    "struct A {\n    x: u8,\n}\n"
}

#[test]
fn codegen_adds_methods_to_the_impl_or_a_new_one() {
    let src = "struct A;\n\nimpl A {\n    fn one(&self) {}\n}\n";
    assert_eq!(
        apply_gen(src, |g, s| g.add_method(s, "A", "two(&self) -> u8", true)),
        "struct A;\n\nimpl A {\n    fn one(&self) {}\n\n    pub fn two(&self) -> u8 {\n        todo!()\n    }\n}\n"
    );
    let src = "pub struct G<T: Clone, const N: usize> {\n    v: [T; N],\n}\n";
    assert_eq!(
        apply_gen(src, |g, s| g.add_method(
            s,
            "G",
            "fn len(&self) -> usize",
            false
        )),
        "pub struct G<T: Clone, const N: usize> {\n    v: [T; N],\n}\n\nimpl<T: Clone, const N: usize> G<T, N> {\n    fn len(&self) -> usize {\n        todo!()\n    }\n}\n"
    );
    let src = "trait T {\n    fn a(&self);\n}\n";
    assert_eq!(
        apply_gen(src, |g, s| g.add_method(
            s,
            "T",
            "b(&mut self, x: u8)",
            true
        )),
        "trait T {\n    fn a(&self);\n    fn b(&mut self, x: u8);\n}\n"
    );
    assert!(
        RustCodeGen
            .add_method(src, "T", "a(&self)", false)
            .unwrap_err()
            .contains("already")
    );
}

#[test]
fn codegen_adds_variants_and_types() {
    let src = "enum E {\n    A,\n    B(u8)\n}\n";
    assert_eq!(
        apply_gen(src, |g, s| g.add_variant(s, "E", "C { x: f64 }")),
        "enum E {\n    A,\n    B(u8),\n    C { x: f64 },\n}\n"
    );
    assert_eq!(
        apply_gen("enum E {}\n", |g, s| g.add_variant(s, "E", "Only")),
        "enum E {\n    Only,\n}\n"
    );
    assert_eq!(
        apply_gen("use x;\n", |g, s| g.new_type(
            s,
            TypeKind::Struct,
            "Node",
            true
        )),
        "use x;\n\npub struct Node {}\n"
    );
    let src = "struct A;\n\n#[cfg(test)]\nmod tests {}\n";
    assert_eq!(
        apply_gen(src, |g, s| g.new_type(s, TypeKind::Trait, "Visit", false)),
        "struct A;\n\ntrait Visit {}\n\n#[cfg(test)]\nmod tests {}\n"
    );
    assert!(
        RustCodeGen
            .new_type("", TypeKind::Enum, "fn", true)
            .is_err()
    );
}

#[test]
fn codegen_implements_a_trait_with_stubs() {
    let f = parse_text("app::shapes", SHAPES);
    let shape = f.types.iter().find(|t| t.name == "Shape").unwrap().clone();
    let src = "pub struct Sq {\n    side: f64,\n}\n\nimpl Sq {\n    fn side(&self) -> f64 {\n        self.side\n    }\n}\n";
    let out = apply_gen(src, |g, s| {
        g.implement_trait(s, "Sq", "crate::shapes::Shape", &shape)
    });
    assert_eq!(
        out,
        "pub struct Sq {\n    side: f64,\n}\n\nimpl Sq {\n    fn side(&self) -> f64 {\n        self.side\n    }\n}\n\nimpl crate::shapes::Shape for Sq {\n    type Unit = ();\n\n    fn area(&self) -> f64 {\n        todo!()\n    }\n\n    fn new_default() -> Self where Self: Sized {\n        todo!()\n    }\n}\n"
    );
    // The result parses, and implements the trait.
    let back = parse_text("app::x", &out);
    assert_eq!(
        back.impls[1].trait_path.as_deref(),
        Some("crate::shapes::Shape")
    );
    assert!(
        RustCodeGen
            .implement_trait(&out, "Sq", "Shape", &shape)
            .unwrap_err()
            .contains("already")
    );
    assert_eq!(
        edits::path_from("app::a", "app::shapes", "Shape"),
        "crate::shapes::Shape"
    );
    assert_eq!(edits::path_from("app::a", "other::m", "T"), "other::m::T");
}

#[test]
fn codegen_deletes_members_with_their_attributes() {
    let src = "struct A {\n    /// Doc.\n    #[allow(x)]\n    a: u8,\n    b: u8,\n}\n";
    assert_eq!(
        apply_gen(src, |g, s| g.delete_member(s, "A", MemberKind::Field, "a")),
        "struct A {\n    b: u8,\n}\n"
    );
    assert_eq!(
        apply_gen("struct A { a: u8, b: u8 }\n", |g, s| g.delete_member(
            s,
            "A",
            MemberKind::Field,
            "a"
        )),
        "struct A { b: u8 }\n"
    );
    let src = "impl A {\n    fn one() {}\n\n    fn two() {}\n\n    fn three() {}\n}\n";
    assert_eq!(
        apply_gen(src, |g, s| g.delete_member(
            s,
            "A",
            MemberKind::Method,
            "two"
        )),
        "impl A {\n    fn one() {}\n\n    fn three() {}\n}\n"
    );
    assert_eq!(
        apply_gen(src, |g, s| g.delete_member(
            s,
            "A",
            MemberKind::Method,
            "one"
        )),
        "impl A {\n    fn two() {}\n\n    fn three() {}\n}\n"
    );
    assert_eq!(
        apply_gen(src, |g, s| g.delete_member(
            s,
            "A",
            MemberKind::Method,
            "three"
        )),
        "impl A {\n    fn one() {}\n\n    fn two() {}\n}\n"
    );
    let src = "struct A;\nimpl A {\n    fn one() {}\n}\n";
    assert_eq!(
        apply_gen(src, |g, s| g.delete_member(
            s,
            "A",
            MemberKind::Method,
            "one"
        )),
        "struct A;\nimpl A {\n}\n"
    );
    let src = "enum E {\n    X,\n    Y(u8),\n}\n";
    assert_eq!(
        apply_gen(src, |g, s| g.delete_member(
            s,
            "E",
            MemberKind::Variant,
            "Y"
        )),
        "enum E {\n    X,\n}\n"
    );
}

/// Scans a generated project; with `PAR_FILES` set it prints the times (run with `--ignored --nocapture`).
fn scan_generated(n: usize) {
    let dir = std::env::temp_dir().join(format!("rs-model-par-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"big\"\n").unwrap();
    let mut files = vec![dir.join("Cargo.toml")];
    for i in 0..n {
        let body: String = (0..20).map(|k| format!("pub struct S{i}_{k} {{ pub a: u32, pub b: String, pub c: Vec<S{i}_{} > }}\nimpl S{i}_{k} {{ pub fn go(&self, x: u32) -> u32 {{ x + {k} }} }}\n", (k + 1) % 20)).collect();
        let p = dir.join(format!("src/m{i}.rs"));
        std::fs::write(&p, body).unwrap();
        files.push(p);
    }
    let run = |limit: usize| {
        crate::par::set_worker_limit(limit);
        let t = std::time::Instant::now();
        let pm = ProjectModel::scan(&dir, Box::new(RustFrontend), &files);
        let ms = t.elapsed().as_secs_f64() * 1e3;
        crate::par::set_worker_limit(0);
        (pm, ms)
    };
    let mut serial_pm = ProjectModel::scan(&dir, Box::new(RustFrontend), &files);
    let t = std::time::Instant::now();
    serial_pm.rebuild();
    println!(
        "  of which resolve (serial by nature): {:.1} ms",
        t.elapsed().as_secs_f64() * 1e3
    );
    drop(serial_pm);
    for l in [2, 4, 8] {
        println!("  limit {l}: {:.1} ms", run(l).1);
    }
    let (serial, s_ms) = run(1);
    let (par, p_ms) = run(0);
    println!(
        "scan {n} files: serial {s_ms:.1} ms, parallel ({} workers) {p_ms:.1} ms",
        crate::par::workers()
    );
    assert_eq!(serial.files.len(), n);
    assert_eq!(
        serial.files.keys().collect::<Vec<_>>(),
        par.files.keys().collect::<Vec<_>>()
    );
    assert!(
        serial
            .files
            .iter()
            .all(|(k, e)| e.model == par.files[k].model && e.hash == par.files[k].hash)
    );
    assert_eq!(serial.model.types.len(), par.model.types.len());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_parallel_project_scan_equals_the_serial_one() {
    scan_generated(120);
}

#[test]
#[ignore = "tool: times a project scan of PAR_FILES files"]
fn par_bench_project_scan() {
    scan_generated(
        std::env::var("PAR_FILES")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(4000),
    );
}

#[test]
#[ignore = "tool: writes the grammar tree of a file (DUMP, DUMP_OUT)"]
fn dump_tree() {
    use ccl::extra::CodeLanguage as L;
    let Ok(spec) = std::env::var("DUMP") else {
        return;
    };
    let (lang, file) = spec.split_once('=').unwrap();
    let cl = match lang {
        "zig" => L::Zig,
        "nim" => L::Nim,
        "haskell" => L::Haskell,
        "go" => L::Go,
        "python" => L::Python,
        "ts" => L::TypeScript,
        "js" => L::JavaScript,
        "c" => L::C,
        "cpp" => L::Cpp,
        _ => panic!(),
    };
    let src = std::fs::read_to_string(file).unwrap();
    std::fs::write(
        std::env::var("DUMP_OUT").unwrap(),
        super::langs::dump(cl, &src),
    )
    .unwrap();
}

/// `FORGE_SCAN_ROOT=<dir> cargo test -p forge-kit --lib scan_report -- --ignored --nocapture`:
/// the types the model finds in a real project against a text count of declarations.
#[test]
#[ignore = "tool: prints model counts of a real project (FORGE_SCAN_ROOT)"]
fn scan_report() {
    let Ok(root) = std::env::var("FORGE_SCAN_ROOT") else {
        return;
    };
    let root = PathBuf::from(root);
    let files = crate::workspace::project_files(&root);
    let t0 = std::time::Instant::now();
    let pm = ProjectModel::scan(&root, Box::new(RustFrontend), &files);
    let took = t0.elapsed();
    // The old layout-only selection: every `.rs` under a crate's `src`.
    let crates = super::rust::crates(&files);
    let layout = files
        .iter()
        .filter(|f| f.extension().is_some_and(|e| e == "rs"))
        .filter(|f| crates.iter().any(|c| f.starts_with(c.dir.join("src"))))
        .count();
    let rs_all = files
        .iter()
        .filter(|f| {
            f.extension().is_some_and(|e| e == "rs") && !symbols::is_noise_path(&root, f, &[])
        })
        .count();
    let re =
        regex::Regex::new(r"(?m)^\s*(pub(\([^)]*\))?\s+)?(struct|enum|trait|union)\s+[A-Za-z_]")
            .unwrap();
    let (mut expected, mut in_model_files) = (0usize, 0usize);
    for f in files.iter().filter(|f| {
        f.extension().is_some_and(|e| e == "rs") && !symbols::is_noise_path(&root, f, &[])
    }) {
        if let Ok(t) = std::fs::read_to_string(f) {
            let n = re.find_iter(&t).count();
            expected += n;
            if pm.files.contains_key(f) {
                in_model_files += n;
            }
        }
    }
    let mut per_crate: BTreeMap<String, usize> = BTreeMap::new();
    for t in &pm.model.types {
        *per_crate
            .entry(t.decl.module.split("::").next().unwrap_or("").to_string())
            .or_default() += 1;
    }
    println!("root {}", root.display());
    println!(
        "rs files: project {rs_all}, layout-only {layout}, in model {}",
        pm.files.len()
    );
    println!(
        "types in model {} ({} modules, {} problem files) in {took:?}",
        pm.model.types.len(),
        pm.model.modules.len(),
        pm.problem_files().len()
    );
    let layout_types = pm
        .model
        .types
        .iter()
        .filter(|t| crates.iter().any(|c| t.file.starts_with(c.dir.join("src"))))
        .count();
    println!("types in files the old layout-only scan read (under a crate's src): {layout_types}");
    println!(
        "declarations by text count: {expected} (in files the model read: {in_model_files}; type aliases not counted)"
    );
    for (c, n) in &per_crate {
        println!("  {c}: {n}");
    }
    for f in pm.problem_files().iter().take(10) {
        println!("  problem: {}", f.display());
    }
}

#[test]
#[ignore = "tool: prints Rust files the model did not read (FORGE_SCAN_ROOT)"]
fn scan_missing() {
    let Ok(root) = std::env::var("FORGE_SCAN_ROOT") else {
        return;
    };
    let root = PathBuf::from(root);
    let files = crate::workspace::project_files(&root);
    let pm = ProjectModel::scan(&root, Box::new(RustFrontend), &files);
    let mut by: BTreeMap<String, usize> = BTreeMap::new();
    for f in files.iter().filter(|f| {
        f.extension().is_some_and(|e| e == "rs") && !symbols::is_noise_path(&root, f, &[])
    }) {
        if !pm.files.contains_key(f) {
            let rel = f.strip_prefix(&root).unwrap();
            let comps: Vec<_> = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().to_string())
                .collect();
            let key = comps
                .iter()
                .take(comps.len().saturating_sub(1))
                .take(4)
                .cloned()
                .collect::<Vec<_>>()
                .join("/");
            *by.entry(key).or_default() += 1;
        }
    }
    for (k, n) in by {
        println!("MISSING {n:4} {k}");
    }
}

/// `FORGE_SCAN_ROOT=<dir> FORGE_SCAN_LANG=<id> cargo test -p forge-kit --lib scan_lang -- --ignored --nocapture`.
#[test]
#[ignore = "tool: prints the scan of a project per language (FORGE_SCAN_ROOT, FORGE_SCAN_LANG)"]
fn scan_lang() {
    let (Ok(root), Ok(lang)) = (
        std::env::var("FORGE_SCAN_ROOT"),
        std::env::var("FORGE_SCAN_LANG"),
    ) else {
        return;
    };
    let root = PathBuf::from(root);
    let files = crate::workspace::project_files(&root);
    let t0 = std::time::Instant::now();
    let pm = ProjectModel::scan(&root, symbols::frontend(&lang).unwrap(), &files);
    let kinds: BTreeMap<String, usize> = pm.model.types.iter().fold(BTreeMap::new(), |mut m, t| {
        *m.entry(t.decl.stereotype().to_string()).or_default() += 1;
        m
    });
    let members: usize = pm
        .model
        .types
        .iter()
        .map(|t| t.decl.fields.len() + t.methods.len() + t.decl.methods.len())
        .sum();
    println!(
        "SCAN {lang}: {} files, {} types, {} members, {} relations, {} module deps, {} problem files, {:?}; kinds {kinds:?}",
        pm.files.len(),
        pm.model.types.len(),
        members,
        pm.model.relations.len(),
        pm.model.module_deps.len(),
        pm.problem_files().len(),
        t0.elapsed()
    );
}

#[test]
fn add_field_goes_to_the_type_of_the_named_module() {
    // EXT-05
    let src = "mod a {\n    struct S {}\n}\nmod b {\n    struct S {}\n}\n";
    let out = apply_gen(src, |g, s| g.add_field(s, "b::S", "z", "u8", false));
    assert_eq!(
        out,
        "mod a {\n    struct S {}\n}\nmod b {\n    struct S {\n        z: u8,\n    }\n}\n"
    );
    let out = apply_gen(src, |g, s| g.add_field(s, "a::S", "z", "u8", false));
    assert!(
        out.starts_with("mod a {\n    struct S {\n        z: u8,"),
        "{out}"
    );
}

#[test]
fn an_ambiguous_type_is_refused() {
    // EXT-05
    let src = "mod a {\n    struct S {}\n}\nmod b {\n    struct S {}\n}\n";
    let e = RustCodeGen
        .add_field(src, "S", "z", "u8", false)
        .unwrap_err();
    assert!(e.contains("more than once"), "{e}");
    let e = RustCodeGen
        .add_field(src, "c::S", "z", "u8", false)
        .unwrap_err();
    assert!(e.contains("not declared"), "{e}");
}

#[test]
fn codegen_explicit_qualifiers_do_not_fall_back_to_a_unique_type() {
    let src = "mod real {\n    struct Item {}\n}\n";
    for type_ref in ["missing::Item", "::Item"] {
        assert!(
            RustCodeGen
                .add_field(src, type_ref, "value", "u8", false)
                .is_err(),
            "{type_ref} must not edit real::Item"
        );
    }
    for type_ref in ["real::Item", "Item"] {
        let out = apply_gen(src, |g, s| g.add_field(s, type_ref, "value", "u8", false));
        assert_eq!(
            out,
            "mod real {\n    struct Item {\n        value: u8,\n    }\n}\n"
        );
    }
    let out = apply_gen("struct Item {}\n", |g, s| {
        g.add_field(s, "::Item", "value", "u8", false)
    });
    assert_eq!(out, "struct Item {\n    value: u8,\n}\n");
}

#[test]
fn codegen_explicit_qualifiers_select_only_the_named_impl_module() {
    let src = "mod real {\n    impl Item {\n        fn existing(&self) {}\n    }\n}\n";
    for type_ref in ["missing::Item", "::Item"] {
        assert!(
            RustCodeGen
                .delete_member(src, type_ref, MemberKind::Method, "existing")
                .is_err(),
            "{type_ref} must not delete real::Item::existing"
        );
    }
    let out = apply_gen(src, |g, s| {
        g.delete_member(s, "real::Item", MemberKind::Method, "existing")
    });
    assert_eq!(out, "mod real {\n    impl Item {\n    }\n}\n");

    let src =
        "mod other {\n    impl Item {}\n}\nmod real {\n    struct Item;\n    impl Item {}\n}\n";
    let out = apply_gen(src, |g, s| {
        g.add_method(s, "real::Item", "new(&self)", false)
    });
    assert_eq!(
        out,
        "mod other {\n    impl Item {}\n}\nmod real {\n    struct Item;\n    impl Item {\n        fn new(&self) {\n            todo!()\n        }\n    }\n}\n"
    );
}

#[test]
fn a_trait_impl_method_is_not_deleted_as_an_inherent_one() {
    // EXT-05
    let src = "struct A;\ntrait T { fn f(&self); }\nimpl T for A {\n    fn f(&self) {}\n}\n";
    let e = RustCodeGen
        .delete_member(src, "::A", MemberKind::Method, "f")
        .unwrap_err();
    assert!(e.contains("impl T for A"), "{e}");
}
