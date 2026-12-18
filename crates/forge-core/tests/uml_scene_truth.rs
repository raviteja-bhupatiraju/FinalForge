//! The class diagram's scene against the code model it is built from: the
//! right relations are drawn (kind, role, multiplicity), none twice, none
//! dangling, members carry the right marks, boxes are grouped by module
//! and do not overlap. A hand-written project gives the exact expectations;
//! the repo's own crates give the invariants at scale.

use std::collections::BTreeSet;
use std::path::PathBuf;

use ccl::graphics::MonospaceMetrics;
use ccl::types::Size;
use forge_core::designer::uml::scene::{EdgeKind, Scene, class_scene};
use forge_core::designer::uml::{DiagramDoc, DiagramKind};
use forge_core::model::rust::RustFrontend;
use forge_core::model::{Model, ProjectModel, RelKind};

fn metrics() -> MonospaceMetrics {
    MonospaceMetrics {
        cell: Size::new(7, 15),
    }
}

const LIB: &str = r#"
pub mod geo {
    #[derive(Debug, Clone)]
    pub struct Point { pub x: f64, pub y: f64 }
}
pub mod shapes {
    use std::rc::Rc;
    use std::fmt;
    use crate::geo::Point;
    pub trait Shape: Named { fn area(&self) -> f64; fn unit() -> Self where Self: Sized; fn name_of(&self) -> String { String::new() } }
    pub trait Named {}
    pub struct Circle { pub center: Point, radius: f64, pub(crate) style: Option<Rc<Style>>, tags: Vec<Tag> }
    pub struct Style;
    pub struct Tag(pub String);
    pub enum Op { Move { to: Point }, Stop }
    pub type Pts = Vec<Point>;
    impl Circle { pub fn new() -> Self { todo!() } fn hidden(&self, t: Tag) {} }
    impl Shape for Circle { fn area(&self) -> f64 { 0.0 } fn unit() -> Self { todo!() } }
    impl Named for Circle {}
    impl fmt::Display for Circle { fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result { Ok(()) } }
}
"#;

fn project(name: &str, files: &[(&str, &str)]) -> ProjectModel {
    let dir = std::env::temp_dir()
        .join(format!("umlscene-{}-{name}", std::process::id()))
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

fn doc_of(m: &Model) -> DiagramDoc {
    let mut doc = DiagramDoc::new(DiagramKind::Class, "all");
    for t in &m.types {
        doc.add(&t.id);
    }
    doc
}

type EdgeRow = (String, String, EdgeKind, Option<String>, Option<String>);

fn edges(s: &Scene) -> Vec<EdgeRow> {
    // A merged line (several roles between two boxes) reads as its parts.
    let mut v: Vec<EdgeRow> = s
        .edges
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
        .collect();
    v.sort();
    v
}

fn has(
    s: &Scene,
    from: &str,
    to: &str,
    kind: EdgeKind,
    label: Option<&str>,
    mult: Option<&str>,
) -> bool {
    edges(s).iter().any(|e| {
        e.0 == from && e.1 == to && e.2 == kind && e.3.as_deref() == label && e.4.as_deref() == mult
    })
}

/// No dangling or repeated edge, no overlapping boxes, groups cover the nodes.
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
        if e.from == e.to {
            assert_ne!(e.kind, EdgeKind::Dependency);
        }
    }
    let keys: BTreeSet<&str> = s.nodes.iter().map(|n| n.key.as_str()).collect();
    assert_eq!(keys.len(), s.nodes.len(), "duplicate node keys");
    for (i, a) in s.nodes.iter().enumerate() {
        assert!(a.size.cx > 0 && a.size.cy > 0, "{} has no size", a.key);
        for b in &s.nodes[i + 1..] {
            let (ra, rb) = (a.rect(), b.rect());
            let overlap = ra.left < rb.right
                && rb.left < ra.right
                && ra.top < rb.bottom
                && rb.top < ra.bottom;
            assert!(
                !overlap,
                "boxes overlap: {} {:?} and {} {:?}",
                a.key, ra, b.key, rb
            );
        }
    }
    if !s.groups.is_empty() {
        let grouped: usize = s.groups.iter().map(|g| g.1.len()).sum();
        assert_eq!(grouped, s.nodes.len(), "every box is in a module frame");
        for (title, members) in &s.groups {
            assert!(
                members.iter().all(|&i| s.nodes[i].group == *title),
                "frame {title}"
            );
        }
    }
}

#[test]
fn class_scene_draws_the_right_relations_members_and_groups() {
    let pm = project(
        "exact",
        &[
            ("Cargo.toml", "[package]\nname = \"app\"\n"),
            ("src/lib.rs", LIB),
        ],
    );
    let m = &pm.model;
    let doc = doc_of(m);
    let s = class_scene(m, &doc, &metrics());
    assert_sound(&s);
    assert_eq!(s.nodes.len(), 8);
    // Grouping by module.
    let titles: Vec<&str> = s.groups.iter().map(|g| g.0.as_str()).collect();
    assert_eq!(titles, ["app::geo", "app::shapes"]);
    let c = "app::shapes::Circle";
    let (pt, st, tag) = ("app::geo::Point", "app::shapes::Style", "app::shapes::Tag");
    let want = [
        (c, pt, EdgeKind::Composition, Some("center"), Some("1")),
        (c, st, EdgeKind::Aggregation, Some("style"), Some("0..1")),
        (c, tag, EdgeKind::Composition, Some("tags"), Some("*")),
        (c, "app::shapes::Shape", EdgeKind::Realization, None, None),
        (c, "app::shapes::Named", EdgeKind::Realization, None, None),
        (
            "app::shapes::Shape",
            "app::shapes::Named",
            EdgeKind::Generalization,
            None,
            None,
        ),
        (
            "app::shapes::Op",
            pt,
            EdgeKind::Composition,
            Some("Move.to"),
            Some("1"),
        ),
    ];
    for (a, b, k, l, mu) in want {
        assert!(
            has(&s, a, b, k, l, mu),
            "missing {a} {k:?} {b}: {:?}",
            edges(&s)
        );
    }
    assert_eq!(s.edges.len(), 7, "{:?}", edges(&s));
    // Display is a std trait: neither an edge nor (hide noise) a tag.
    let circle = &s.nodes[s.index_of(c).unwrap()];
    assert_eq!(circle.tags.as_deref(), None);
    // Members: marks in order, methods underlined when static, trait methods italic when required.
    let rows: Vec<(Option<char>, String)> = circle.compartments[0]
        .iter()
        .map(|r| (r.mark, r.text.clone()))
        .collect();
    assert_eq!(
        rows,
        [
            (Some('+'), "center: Point".into()),
            (Some('-'), "radius: f64".into()),
            (Some('~'), "style: Option<Rc<Style>>".into()),
            (Some('-'), "tags: Vec<Tag>".into())
        ]
    );
    let methods: Vec<(Option<char>, String, bool)> = circle.compartments[1]
        .iter()
        .map(|r| (r.mark, r.text.clone(), r.underline))
        .collect();
    assert_eq!(
        methods,
        [
            (Some('+'), "new(): Self".into(), true),
            (Some('-'), "hidden(t: Tag)".into(), false)
        ]
    );
    let shape = &s.nodes[s.index_of("app::shapes::Shape").unwrap()];
    let ms: Vec<(String, bool, bool)> = shape.compartments[0]
        .iter()
        .map(|r| (r.text.clone(), r.italic, r.underline))
        .collect();
    assert_eq!(
        ms,
        [
            ("area(): f64".into(), true, false),
            ("unit(): Self".into(), true, true),
            ("name_of(): String".into(), false, false)
        ]
    );
    // Alias, enum, tuple struct rows.
    let alias = &s.nodes[s.index_of("app::shapes::Pts").unwrap()];
    assert_eq!(alias.title, "Pts = Vec<Point>");
    assert_eq!(alias.stereotype.as_deref(), Some("type"));
    let op = &s.nodes[s.index_of("app::shapes::Op").unwrap()];
    let variants: Vec<&str> = op.compartments[0].iter().map(|r| r.text.as_str()).collect();
    assert_eq!(variants, ["Move { to: Point }", "Stop"]);
    let tagn = &s.nodes[s.index_of(tag).unwrap()];
    assert_eq!(tagn.compartments[0][0].text, "0: String");
}

#[test]
fn view_options_filter_members_dependencies_and_noise() {
    let pm = project(
        "opts",
        &[
            ("Cargo.toml", "[package]\nname = \"app\"\n"),
            ("src/lib.rs", LIB),
        ],
    );
    let m = &pm.model;
    let mut doc = doc_of(m);
    doc.options.public_only = true;
    let s = class_scene(m, &doc, &metrics());
    let c = &s.nodes[s.index_of("app::shapes::Circle").unwrap()];
    assert_eq!(
        c.compartments[0]
            .iter()
            .map(|r| r.text.as_str())
            .collect::<Vec<_>>(),
        ["center: Point"],
        "only pub fields"
    );
    assert_eq!(
        c.compartments[1]
            .iter()
            .map(|r| r.text.as_str())
            .collect::<Vec<_>>(),
        ["new(): Self"]
    );
    // Dependencies on: the alias's.
    let mut doc = doc_of(m);
    doc.options.show_dependencies = true;
    let s = class_scene(m, &doc, &metrics());
    assert_sound(&s);
    assert!(has(
        &s,
        "app::shapes::Pts",
        "app::geo::Point",
        EdgeKind::Dependency,
        None,
        None
    ));
    // The noise: Display and the std derives show when asked for.
    let mut doc = doc_of(m);
    doc.options.hide_noise = false;
    let s = class_scene(m, &doc, &metrics());
    let c = &s.nodes[s.index_of("app::shapes::Circle").unwrap()];
    assert!(
        c.tags
            .as_deref()
            .is_some_and(|t| t.contains("impl Display")),
        "{:?}",
        c.tags
    );
    let p = &s.nodes[s.index_of("app::geo::Point").unwrap()];
    assert!(
        p.tags
            .as_deref()
            .is_some_and(|t| t.contains("derive Debug, Clone")),
        "{:?}",
        p.tags
    );
    // A diagram of part of the project draws no edge to a type it does not show.
    let mut doc = DiagramDoc::new(DiagramKind::Class, "part");
    doc.add("app::shapes::Circle");
    doc.add("app::geo::Point");
    let s = class_scene(m, &doc, &metrics());
    assert_sound(&s);
    assert_eq!(s.edges.len(), 1);
    assert!(has(
        &s,
        "app::shapes::Circle",
        "app::geo::Point",
        EdgeKind::Composition,
        Some("center"),
        Some("1")
    ));
    // Collapsed: no members.
    let mut doc = doc_of(m);
    doc.collapsed.push("app::shapes::Circle".into());
    let s = class_scene(m, &doc, &metrics());
    assert!(
        s.nodes[s.index_of("app::shapes::Circle").unwrap()]
            .compartments
            .is_empty()
    );
}

/// The scene and the time it took: the best of up to three runs, stopping once under `limit`
/// (a loaded machine only adds time).
fn timed_scene(
    limit: std::time::Duration,
    make: impl Fn() -> Scene,
) -> (Scene, std::time::Duration) {
    let mut best: Option<(Scene, std::time::Duration)> = None;
    for _ in 0..3 {
        let t0 = std::time::Instant::now();
        let s = make();
        let took = t0.elapsed();
        if best.as_ref().is_none_or(|b| took < b.1) {
            best = Some((s, took));
        }
        if took < limit {
            break;
        }
    }
    best.unwrap()
}

#[test]
fn a_crate_with_many_types_gives_a_sound_scene_quickly() {
    let mut src = String::new();
    for i in 0..320 {
        src.push_str(&format!(
            "pub struct T{i} {{ pub next: Option<Box<T{}>>, pub all: Vec<T{}> }}\n",
            (i + 1) % 320,
            (i + 7) % 320
        ));
    }
    let pm = project(
        "many",
        &[
            ("Cargo.toml", "[package]\nname = \"many\"\n"),
            ("src/lib.rs", &src),
        ],
    );
    let doc = doc_of(&pm.model);
    let limit = std::time::Duration::from_secs(10);
    let (s, took) = timed_scene(limit, || class_scene(&pm.model, &doc, &metrics()));
    assert_eq!(s.nodes.len(), 320);
    assert_eq!(s.edges.len(), 640);
    assert_sound(&s);
    assert!(took < limit, "layout of 320 boxes took {took:?}");
}

/// The repo's own crates: every type of each, as one diagram.
#[test]
fn the_repos_own_crates_give_sound_scenes() {
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for name in ["forge-kit", "forge-core"] {
        let root = crates.join(name);
        let files = forge_kit::workspace::project_files(&root);
        let pm = ProjectModel::scan(&root, Box::new(RustFrontend), &files);
        let doc = doc_of(&pm.model);
        let limit = std::time::Duration::from_secs(20);
        let (s, took) = timed_scene(limit, || class_scene(&pm.model, &doc, &metrics()));
        assert_eq!(s.nodes.len(), pm.model.types.len());
        // Every model relation between two types is one edge (dependencies are off).
        // (Relations of one kind between the same two types are one line.)
        let strong = pm
            .model
            .relations
            .iter()
            .filter(|r| r.kind != RelKind::Dependency)
            .map(|r| (r.from.as_str(), r.to.as_str(), format!("{:?}", r.kind)))
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        assert_eq!(s.edges.len(), strong, "{name}");
        assert_sound(&s);
        println!(
            "{name}: {} boxes, {} edges, scene in {took:?}",
            s.nodes.len(),
            s.edges.len()
        );
        assert!(took < limit, "{name}: {took:?}");
    }
}
