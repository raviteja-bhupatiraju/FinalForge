//! The class and module diagrams of Python, Go and C/C++ projects: the scene
//! (boxes, stereotypes, member rows, relations) built from the fixture
//! projects of `forge-kit/tests/fixtures/uml`, against what their sources say.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use ccl::graphics::MonospaceMetrics;
use ccl::types::Size;
use forge_core::designer::uml::scene::{EdgeKind, Scene, class_scene, module_scene};
use forge_core::designer::uml::{DiagramDoc, DiagramKind};
use forge_core::model::{Model, ProjectModel, symbols};

fn metrics() -> MonospaceMetrics {
    MonospaceMetrics {
        cell: Size::new(7, 15),
    }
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

fn fixture(lang: &str, name: &str) -> ProjectModel {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../forge-kit/tests/fixtures/uml")
        .join(lang)
        .join(name);
    let mut files = Vec::new();
    walk(&root, &mut files);
    ProjectModel::scan(&root, symbols::frontend(lang).unwrap(), &files)
}

fn class_doc(m: &Model, lang: &str) -> DiagramDoc {
    let mut doc = DiagramDoc::new(DiagramKind::Class, "all");
    doc.lang = lang.to_string();
    for t in &m.types {
        doc.add(&t.id);
    }
    doc
}

type EdgeRow = (String, String, EdgeKind, Option<String>, Option<String>);

fn edges(s: &Scene) -> Vec<EdgeRow> {
    let short = |k: &str| k.rsplit("::").next().unwrap_or(k).to_string();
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

/// No dangling or repeated edge, no box outside the project, no overlapping boxes.
fn assert_sound(m: &Model, s: &Scene) {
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
    for n in &s.nodes {
        assert!(
            m.get(&n.key).is_some(),
            "{} is not a type of the project",
            n.key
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

/// The scene as text, to read it (`cargo test ... dump_scene -- --ignored --nocapture`).
#[test]
#[ignore = "tool: prints the scene of FX_LANG/FX_NAME"]
fn dump_scene() {
    let (Ok(lang), Ok(name)) = (std::env::var("FX_LANG"), std::env::var("FX_NAME")) else {
        return;
    };
    let pm = fixture(&lang, &name);
    let mut doc = class_doc(&pm.model, &lang);
    doc.options.show_dependencies = std::env::var("FX_DEPS").is_ok();
    let s = class_scene(&pm.model, &doc, &metrics());
    for n in &s.nodes {
        println!(
            "[{}] <<{}>> {}{}{}",
            n.group,
            n.stereotype.as_deref().unwrap_or(""),
            n.title,
            n.template
                .as_ref()
                .map(|t| format!(" <{t}>"))
                .unwrap_or_default(),
            n.tags
                .as_ref()
                .map(|t| format!("  ({t})"))
                .unwrap_or_default()
        );
        for (k, c) in n.compartments.iter().enumerate() {
            for r in c {
                println!(
                    "   {k} {}{} {}{}",
                    r.mark.map(|c| c.to_string()).unwrap_or_else(|| " ".into()),
                    if r.italic { " /i" } else { "" },
                    r.text,
                    if r.underline { " _u" } else { "" }
                );
            }
        }
    }
    for e in edges(&s) {
        println!("EDGE {} -{:?}-> {} {:?} {:?}", e.0, e.2, e.1, e.3, e.4);
    }
    let mut md = DiagramDoc::new(DiagramKind::Modules, "modules");
    md.lang = lang.clone();
    for mi in &pm.model.modules {
        md.add(&mi.path);
    }
    let ms = module_scene(&pm.model, &md, &metrics());
    for n in &ms.nodes {
        println!(
            "MODULE {} [{}]",
            n.title,
            n.stereotype.as_deref().unwrap_or("")
        );
    }
    for e in edges(&ms) {
        println!("MEDGE {} -> {} {:?}", e.0, e.1, e.2);
    }
}

fn module_titles(pm: &ProjectModel, lang: &str) -> (Scene, Vec<String>) {
    let mut md = DiagramDoc::new(DiagramKind::Modules, "modules");
    md.lang = lang.to_string();
    for mi in &pm.model.modules {
        md.add(&mi.path);
    }
    let ms = module_scene(&pm.model, &md, &metrics());
    let titles = ms.nodes.iter().map(|n| n.title.clone()).collect();
    (ms, titles)
}

#[test]
fn python_kitchen_sink_scene() {
    let pm = fixture("python", "kitchen");
    let m = &pm.model;
    let s = class_scene(m, &class_doc(m, "python"), &metrics());
    assert_sound(m, &s);
    assert_eq!(s.nodes.len(), m.types.len());
    assert!(
        m.find_by_name("Junk").is_empty(),
        "the virtual environment is not the project"
    );
    // Stereotypes: what kind of type each is.
    for (name, st) in [
        ("Drawable", "protocol"),
        ("Shape", "abstract class"),
        ("Circle", "dataclass"),
        ("Rgb", "namedtuple"),
        ("Meta", "typeddict"),
        ("Unit", "enum"),
        ("Repository", "class"),
    ] {
        assert_eq!(node(&s, name).stereotype.as_deref(), Some(st), "{name}");
    }
    assert_eq!(node(&s, "Repository").template.as_deref(), Some("T"));
    assert_eq!(
        node(&s, "Stack").template.as_deref(),
        Some("T"),
        "PEP 695 parameters"
    );
    // Members as Python writes them; protected is `#`, private `-`, abstract italic, static underlined.
    let shape = node(&s, "Shape");
    let row = |name: &str| {
        shape
            .compartments
            .iter()
            .flatten()
            .find(|r| r.text.starts_with(name))
            .unwrap_or_else(|| panic!("no row {name}"))
    };
    assert_eq!(row("origin").text, "origin: Point | None");
    assert_eq!(row("_registry").text, "_registry: dict[str, Shape]");
    assert_eq!(row("_registry").mark, Some('#'));
    assert_eq!(row("__id").mark, Some('-'));
    assert_eq!(row("__init__").mark, Some('+'), "dunder methods are public");
    assert!(
        row("area").italic && row("perimeter").italic,
        "abstract methods are italic"
    );
    assert!(
        row("create").underline && row("unit").underline,
        "class and static methods are underlined"
    );
    assert_eq!(
        rows(&s, "Circle", 0)[..3],
        ["radius: float", "center: Point", "tags: list[str]"]
    );
    assert_eq!(
        rows(&s, "ShapeRepo", 0)[1],
        "history: list[Union[Circle, Rect]]"
    );
    // Relations: bases, a protocol realized, composition with roles and multiplicities.
    has(&s, "Circle", "Shape", EdgeKind::Generalization, None, None);
    has(&s, "Circle", "Drawable", EdgeKind::Realization, None, None);
    has(&s, "Rect", "Shape", EdgeKind::Generalization, None, None);
    has(&s, "Vector", "Point", EdgeKind::Generalization, None, None);
    has(
        &s,
        "ShapeRepo",
        "Repository",
        EdgeKind::Generalization,
        None,
        None,
    );
    has(
        &s,
        "Shape",
        "Serializable",
        EdgeKind::Generalization,
        None,
        None,
    );
    has(
        &s,
        "Canvas",
        "Drawable",
        EdgeKind::Composition,
        Some("items"),
        Some("*"),
    );
    has(
        &s,
        "Shape",
        "Point",
        EdgeKind::Association,
        Some("origin"),
        Some("0..1"),
    );
    has(
        &s,
        "Rect",
        "Point",
        EdgeKind::Composition,
        Some("corners"),
        Some("2"),
    );
    has(
        &s,
        "ShapeRepo",
        "Rect",
        EdgeKind::Composition,
        Some("history"),
        Some("*"),
    );
    assert!(
        !edges(&s).iter().any(|e| e.2 == EdgeKind::Dependency),
        "signatures are drawn only when asked for"
    );
    // Grouped by module (the file, `__init__` is the package).
    assert_eq!(node(&s, "Circle").group, "kitchen::shapes::shapes2d");
    assert_eq!(node(&s, "Point").group, "kitchen::util::geometry");
    let (ms, titles) = module_titles(&pm, "python");
    assert_eq!(titles.len(), 5, "{titles:?}");
    assert!(
        edges(&ms)
            .iter()
            .any(|e| e.0 == "shapes2d" && e.1 == "geometry"),
        "{:?}",
        edges(&ms)
    );
    assert!(
        edges(&ms).iter().any(|e| e.0 == "shapes" && e.1 == "base"),
        "the package's own imports: {:?}",
        edges(&ms)
    );
}

#[test]
fn python_protocols_and_bases_outside_the_project() {
    let pm = fixture("python", "eventbus");
    let m = &pm.model;
    let s = class_scene(m, &class_doc(m, "python"), &metrics());
    assert_sound(m, &s);
    // Structural typing: classes with the protocol's method are its realizations.
    has(
        &s,
        "KindFilter",
        "Filter",
        EdgeKind::Realization,
        None,
        None,
    );
    has(&s, "AndFilter", "Filter", EdgeKind::Realization, None, None);
    // An exception's base from the standard library is written in the box, not drawn.
    assert!(
        node(&s, "BusError")
            .tags
            .as_deref()
            .is_some_and(|t| t.contains("Exception")),
        "{:?}",
        node(&s, "BusError").tags
    );
    assert!(s.nodes.iter().all(|n| n.title != "Exception"));
    has(
        &s,
        "AsyncEventBus",
        "EventBus",
        EdgeKind::Generalization,
        None,
        None,
    );
    has(
        &s,
        "CancellableEvent",
        "Event",
        EdgeKind::Generalization,
        None,
        None,
    );
    has(
        &s,
        "CancellableEvent",
        "Cancellable",
        EdgeKind::Generalization,
        None,
        None,
    );
    // The abstract base class and its abstract methods.
    assert_eq!(
        node(&s, "Subscription").stereotype.as_deref(),
        Some("abstract class")
    );
    assert!(
        node(&s, "Subscription").compartments[1]
            .iter()
            .any(|r| r.italic && r.text.starts_with("deliver"))
    );
    // `Optional["Transport"]` imported only under TYPE_CHECKING still draws.
    has(
        &s,
        "EventBus",
        "Transport",
        EdgeKind::Association,
        Some("transport"),
        Some("0..1"),
    );
}

#[test]
fn go_kitchen_sink_scene() {
    let pm = fixture("go", "kitchen");
    let m = &pm.model;
    let s = class_scene(m, &class_doc(m, "go"), &metrics());
    assert_sound(m, &s);
    assert!(
        s.nodes
            .iter()
            .all(|n| n.title != "Vendored" && n.title != "testHelper"),
        "vendor and _test.go are not drawn"
    );
    for (name, st) in [
        ("Shape", "interface"),
        ("Circle", "struct"),
        ("Kind", "enum"),
        ("Handler", "type"),
        ("Pair", "struct"),
    ] {
        assert_eq!(node(&s, name).stereotype.as_deref(), Some(st), "{name}");
    }
    assert_eq!(
        node(&s, "Pair").template.as_deref(),
        Some("K comparable, V any")
    );
    // Fields in Go's notation; exported `+`, unexported `-`.
    assert_eq!(
        rows(&s, "Circle", 0)[..5],
        [
            "Radius: float64",
            "Center: *Point",
            "Tags: []string",
            "Meta: map[string]*Style",
            "Done: Chan<struct{}>"
        ]
    );
    assert_eq!(rows(&s, "Rect", 0)[3..], ["Pts: [4]Point", "Kids: []*Rect"]);
    assert_eq!(node(&s, "Circle").compartments[0][0].mark, Some('+'));
    assert_eq!(node(&s, "Circle").compartments[0][6].mark, Some('-'));
    assert_eq!(
        rows(&s, "Kind", 0),
        ["KindA", "KindB", "KindC"],
        "iota constants"
    );
    assert!(
        node(&s, "Circle")
            .tags
            .as_deref()
            .is_some_and(|t| t.contains("Mutex")),
        "an embedded std type is written, not drawn"
    );
    // Embedding is generalization; interfaces are satisfied implicitly: drawn as realization.
    has(&s, "Circle", "Base", EdgeKind::Generalization, None, None);
    has(&s, "Rect", "Base", EdgeKind::Generalization, None, None);
    has(&s, "Circle", "Shape", EdgeKind::Realization, None, None);
    has(&s, "Rect", "Shape", EdgeKind::Realization, None, None);
    has(&s, "Circle", "Named", EdgeKind::Realization, None, None);
    has(&s, "memStore", "Store", EdgeKind::Realization, None, None);
    has(
        &s,
        "NamedShape",
        "Shape",
        EdgeKind::Generalization,
        None,
        None,
    );
    has(
        &s,
        "NamedShape",
        "Named",
        EdgeKind::Generalization,
        None,
        None,
    );
    assert!(
        !edges(&s).iter().any(|e| e.0 == "Closer" && e.1 == "Closer"),
        "io.Closer is not the project's Closer"
    );
    // Pointers and slices: association, composition, multiplicity.
    has(
        &s,
        "Circle",
        "Point",
        EdgeKind::Association,
        Some("Center"),
        Some("1"),
    );
    has(
        &s,
        "Rect",
        "Point",
        EdgeKind::Composition,
        Some("Pts"),
        Some("4"),
    );
    has(
        &s,
        "Rect",
        "Rect",
        EdgeKind::Association,
        Some("Kids"),
        Some("*"),
    );
    has(
        &s,
        "memStore",
        "Shape",
        EdgeKind::Composition,
        Some("order"),
        Some("*"),
    );
    // Packages are the modules, `internal` included.
    assert_eq!(node(&s, "memStore").group, "kitchen::internal::store");
    let (ms, titles) = module_titles(&pm, "go");
    assert!(
        titles.contains(&"store".to_string()) && titles.contains(&"shapes".to_string()),
        "{titles:?}"
    );
    assert!(
        edges(&ms).iter().any(|e| e.0 == "store" && e.1 == "shapes"),
        "{:?}",
        edges(&ms)
    );
    assert!(
        edges(&ms).iter().any(|e| e.0 == "app" && e.1 == "store"),
        "{:?}",
        edges(&ms)
    );
}

#[test]
fn go_same_names_in_different_packages_stay_apart() {
    let pm = fixture("go", "plugins");
    let m = &pm.model;
    let s = class_scene(m, &class_doc(m, "go"), &metrics());
    assert_sound(m, &s);
    assert_eq!(
        m.find_by_name("Plugin").len(),
        3,
        "core, auth and metrics each have a Plugin"
    );
    let key = |from: &str, to: &str| {
        s.edges
            .iter()
            .find(|e| s.nodes[e.from].key.ends_with(from) && s.nodes[e.to].key.ends_with(to))
            .is_some()
    };
    // `core.Plugin` written in package auth is core's, not auth's own `Plugin`.
    assert!(key("auth::healthCheck", "core::Plugin"), "{:?}", edges(&s));
    assert!(!key("auth::healthCheck", "auth::Plugin"));
    assert!(
        key("auth::Plugin", "core::Plugin") && key("metrics::Plugin", "core::Plugin"),
        "realization of core.Plugin"
    );
    assert!(
        key("auth::Plugin", "core::BasePlugin"),
        "embedding core.BasePlugin"
    );
    assert!(key("registry::Registry", "core::Factory"));
    assert!(key("auth::Factory", "core::Factory") && key("metrics::Factory", "core::Factory"));
}

#[test]
fn cpp_kitchen_sink_scene() {
    let pm = fixture("cpp", "kitchen");
    let m = &pm.model;
    let s = class_scene(m, &class_doc(m, "cpp"), &metrics());
    assert_sound(m, &s);
    assert!(
        s.nodes.iter().all(|n| n.title != "Vendored"),
        "third_party is not the project"
    );
    for (name, st) in [
        ("IDrawable", "interface"),
        ("Shape", "abstract class"),
        ("Circle", "class"),
        ("Kind", "enum class"),
        ("Align", "enum"),
        ("Value", "union"),
        ("Point", "struct"),
        ("ShapePtr", "type"),
    ] {
        assert_eq!(node(&s, name).stereotype.as_deref(), Some(st), "{name}");
    }
    assert_eq!(
        node(&s, "Buffer").template.as_deref(),
        Some("typename T, int N = 4")
    );
    assert_eq!(
        s.nodes
            .iter()
            .filter(|n| n.title.rsplit("::").next() == Some("Buffer"))
            .count(),
        1,
        "a specialization is not another box"
    );
    assert_eq!(
        s.nodes
            .iter()
            .filter(|n| n.title.rsplit("::").next() == Some("Canvas"))
            .count(),
        1,
        "a forward declaration is not a box"
    );
    // The members of Shape, behind `EXPORT` and `Q_OBJECT`: access marks, pure virtual italic, static underlined.
    let shape = node(&s, "Shape");
    let row = |name: &str| {
        shape
            .compartments
            .iter()
            .flatten()
            .find(|r| r.text.starts_with(name))
            .unwrap_or_else(|| panic!("no row {name}"))
    };
    assert_eq!(row("name_").mark, Some('#'));
    assert_eq!(row("counter_").mark, Some('-'));
    assert_eq!(row("kMax").mark, Some('+'));
    assert!(row("area").italic && !row("perimeter").italic);
    assert!(row("count(").underline);
    assert_eq!(
        rows(&s, "Shape", 0)
            .iter()
            .filter(|r| r.starts_with("operator"))
            .count(),
        0
    );
    assert_eq!(
        rows(&s, "Shape", 1)
            .iter()
            .filter(|r| r.starts_with("Shape("))
            .count(),
        1,
        "the constructor once, declared in the header and defined in the source"
    );
    assert!(
        rows(&s, "Shape", 0).contains(&"points_: std::vector<Point*>".to_string()),
        "{:?}",
        rows(&s, "Shape", 0)
    );
    assert!(rows(&s, "Color", 0).len() == 3, "unsigned char r, g, b;");
    // Inheritance: interfaces are realized, classes extended, virtual and multiple bases.
    has(&s, "Shape", "IDrawable", EdgeKind::Realization, None, None);
    has(
        &s,
        "Shape",
        "ISerializable",
        EdgeKind::Realization,
        Some("protected"),
        None,
    );
    has(&s, "Circle", "Shape", EdgeKind::Generalization, None, None);
    has(
        &s,
        "Diamond",
        "Diamond1",
        EdgeKind::Generalization,
        None,
        None,
    );
    has(
        &s,
        "Diamond",
        "Diamond2",
        EdgeKind::Generalization,
        None,
        None,
    );
    has(
        &s,
        "Diamond1",
        "Shape",
        EdgeKind::Generalization,
        None,
        None,
    );
    // `private Buffer<Point>`: the edge says so.
    has(
        &s,
        "Diamond",
        "Buffer",
        EdgeKind::Generalization,
        Some("private"),
        None,
    );
    // STL members: owned, shared, weak, raw, containers.
    has(
        &s,
        "Shape",
        "Handle",
        EdgeKind::Composition,
        Some("handle_"),
        Some("1"),
    );
    has(
        &s,
        "Shape",
        "Canvas",
        EdgeKind::Aggregation,
        Some("canvas_"),
        Some("1"),
    );
    has(
        &s,
        "Shape",
        "Shape",
        EdgeKind::Association,
        Some("parent_"),
        Some("0..1"),
    );
    has(
        &s,
        "Shape",
        "Shape",
        EdgeKind::Association,
        Some("children_"),
        Some("*"),
    );
    has(
        &s,
        "Shape",
        "Point",
        EdgeKind::Association,
        Some("points_"),
        Some("*"),
    );
    has(
        &s,
        "Shape",
        "Style",
        EdgeKind::Association,
        Some("style_"),
        Some("1"),
    );
    has(
        &s,
        "Shape",
        "Point",
        EdgeKind::Composition,
        Some("origin_"),
        Some("1"),
    );
    has(
        &s,
        "Canvas",
        "Shape",
        EdgeKind::Aggregation,
        Some("shapes_"),
        Some("*"),
    );
    has(
        &s,
        "Canvas",
        "Style",
        EdgeKind::Composition,
        Some("style_"),
        Some("1"),
    );
    has(
        &s,
        "Style",
        "Color",
        EdgeKind::Composition,
        Some("fg"),
        Some("1"),
    );
    has(
        &s,
        "Style",
        "Palette",
        EdgeKind::Association,
        Some("palette"),
        Some("1"),
    );
    // C: typedef'd structs, function-pointer members, `extern "C"`.
    has(
        &s,
        "ops",
        "node",
        EdgeKind::Association,
        Some("head"),
        Some("1"),
    );
    assert!(
        rows(&s, "ops", 0).iter().any(|r| r.starts_with("open")),
        "{:?}",
        rows(&s, "ops", 0)
    );
    assert!(
        rows(&s, "ops", 1).is_empty(),
        "function pointers are fields, not methods"
    );
    // Header and source of one unit are one module; namespaces and files group the boxes.
    let (ms, titles) = module_titles(&pm, "cpp");
    assert_eq!(
        titles.iter().filter(|t| t.as_str() == "shape").count(),
        1,
        "shape.h and shape.cpp are one: {titles:?}"
    );
    assert!(
        edges(&ms).iter().any(|e| e.0 == "canvas" && e.1 == "shape"),
        "{:?}",
        edges(&ms)
    );
    assert!(
        edges(&ms).iter().any(|e| e.0 == "shape" && e.1 == "style"),
        "{:?}",
        edges(&ms)
    );
}

#[test]
fn cpp_plugin_factories_and_visitors_scene() {
    for (name, lang) in [("plugins", "cpp"), ("docs", "cpp"), ("signals", "cpp")] {
        let pm = fixture(lang, name);
        let s = class_scene(&pm.model, &class_doc(&pm.model, lang), &metrics());
        assert_sound(&pm.model, &s);
    }
    let pm = fixture("cpp", "plugins");
    let m = &pm.model;
    let s = class_scene(m, &class_doc(m, "cpp"), &metrics());
    assert_eq!(
        node(&s, "PluginFactory").stereotype.as_deref(),
        Some("abstract class"),
        "pure virtual plus a static factory method"
    );
    assert_eq!(node(&s, "Host").stereotype.as_deref(), Some("interface"));
    has(&s, "Manager", "Host", EdgeKind::Realization, None, None);
    has(
        &s,
        "HelloFactory",
        "PluginFactory",
        EdgeKind::Generalization,
        None,
        None,
    );
    has(
        &s,
        "StaticLoader",
        "Loader",
        EdgeKind::Realization,
        None,
        None,
    );
    has(
        &s,
        "Manager",
        "Plugin",
        EdgeKind::Composition,
        Some("plugins_"),
        Some("*"),
    );
    has(
        &s,
        "Manager",
        "Impl",
        EdgeKind::Composition,
        Some("impl_"),
        Some("1"),
    );
    let mut deps = class_doc(m, "cpp");
    deps.options.show_dependencies = true;
    let sd = class_scene(m, &deps, &metrics());
    has(
        &sd,
        "PluginFactory",
        "Widget",
        EdgeKind::Dependency,
        None,
        None,
    );
    has(
        &sd,
        "HelloFactory",
        "Widget",
        EdgeKind::Dependency,
        None,
        None,
    );
    // The visitor: every `visit(T&)` of the interface is a dependency, the renderers realize it.
    let pm = fixture("cpp", "docs");
    let m = &pm.model;
    let s = class_scene(m, &class_doc(m, "cpp"), &metrics());
    has(&s, "Renderer", "Visitor", EdgeKind::Realization, None, None);
    has(
        &s,
        "HtmlRenderer",
        "Renderer",
        EdgeKind::Generalization,
        None,
        None,
    );
    has(
        &s,
        "Outline",
        "ConstVisitor",
        EdgeKind::Realization,
        None,
        None,
    );
    assert_eq!(
        rows(&s, "Visitor", 0).len(),
        9,
        "the destructor and eight visit overloads"
    );
}
