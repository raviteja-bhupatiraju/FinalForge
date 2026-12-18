//! The Model menu's diagrams in the real IDE for Python, Go and C++ projects
//! (the fixtures of `forge-kit/tests/fixtures/uml`): the project class
//! diagram, the module dependencies and the implementations of an interface.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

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

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let p = e.unwrap().path();
        let t = to.join(p.file_name().unwrap());
        if p.is_dir() {
            copy_dir(&p, &t);
        } else {
            std::fs::copy(&p, &t).unwrap();
        }
    }
}

/// A scratch copy of a fixture project (the IDE writes next to the project).
fn project(lang: &str, name: &str) -> PathBuf {
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../forge-kit/tests/fixtures/uml")
        .join(lang)
        .join(name);
    let dir = std::env::temp_dir()
        .join(format!("ff_uml_pgc_{lang}_{name}_{}", std::process::id()))
        .join(name);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    copy_dir(&src, &dir);
    // What makes the IDE take the folder for a project of the language.
    match lang {
        "python" => std::fs::write(
            dir.join("pyproject.toml"),
            "[project]\nname = \"demo\"\nversion = \"0.1\"\n",
        )
        .unwrap(),
        "cpp" => std::fs::write(
            dir.join("CMakeLists.txt"),
            "cmake_minimum_required(VERSION 3.16)\nproject(demo CXX)\n",
        )
        .unwrap(),
        _ => {}
    }
    dir
}

fn wait_for_tabs(app: &mut App, ide: Handle<Ide>, n: usize) {
    for _ in 0..800 {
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

/// No dangling or repeated edge, no box outside the model, no overlapping boxes.
fn assert_sound(app: &App, ide: Handle<Ide>, s: &Scene) {
    let pm = app[ide].uml.model.as_ref().expect("the model is read");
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
            pm.model.get(&n.key).is_some(),
            "{} is not a type of the project",
            n.key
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

fn type_id(app: &App, ide: Handle<Ide>, name: &str) -> String {
    let pm = app[ide].uml.model.as_ref().expect("the model is read");
    pm.model
        .find_by_name(name)
        .first()
        .unwrap_or_else(|| panic!("no type {name}"))
        .id
        .clone()
}

fn open_project(app: &mut App, ide: Handle<Ide>, dir: &std::path::Path) {
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, dir))
            .unwrap()
    );
}

/// Draws the project class diagram (tab 0) and the module dependencies (tab 1).
fn diagrams(app: &mut App, ide: Handle<Ide>, dir: &Path) -> (Scene, Scene) {
    open_project(app, ide, dir);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.uml_execute(app, "ProjectClassDiagram"));
    wait_for_tabs(app, ide, 1);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.uml_execute(app, "ModuleDiagram"));
    wait_for_tabs(app, ide, 2);
    (scene(app, ide, 0), scene(app, ide, 1))
}

#[test]
fn a_python_project_shows_protocols_mixins_dataclasses_and_packages() {
    final_forge::register_languages();
    let (mut app, ide) = open();
    let dir = project("python", "kitchen");
    let (s, ms) = diagrams(&mut app, ide, &dir);
    assert_sound(&app, ide, &s);
    assert_eq!(node(&s, "Drawable").stereotype.as_deref(), Some("protocol"));
    assert_eq!(node(&s, "Circle").stereotype.as_deref(), Some("dataclass"));
    assert_eq!(
        node(&s, "Shape").stereotype.as_deref(),
        Some("abstract class")
    );
    let rows = edges(&s);
    has(
        &rows,
        "Circle",
        "Drawable",
        EdgeKind::Realization,
        None,
        None,
    );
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
        "Canvas",
        "Drawable",
        EdgeKind::Composition,
        Some("items"),
        Some("*"),
    );
    assert!(
        s.nodes.iter().all(|n| n.title != "Junk"),
        "the virtual environment is not drawn"
    );
    // The module diagram: packages and their imports, no module of the standard library.
    assert_sound_modules(&ms);
    let titles: BTreeSet<&str> = ms.nodes.iter().map(|n| n.title.as_str()).collect();
    assert!(
        titles.contains("shapes2d") && titles.contains("geometry"),
        "{titles:?}"
    );
    assert!(
        edges(&ms)
            .iter()
            .any(|e| e.0 == "shapes2d" && e.1 == "geometry"),
        "{:?}",
        edges(&ms)
    );
    // The implementations of the protocol: Circle, by name, and the classes that merely have its method.
    let id = type_id(&app, ide, "Drawable");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.uml_implementations_diagram(app, &id));
    wait_for_tabs(&mut app, ide, 3);
    let t = scene(&app, ide, 2);
    let titles: BTreeSet<&str> = t.nodes.iter().map(|n| n.title.as_str()).collect();
    assert!(
        titles.contains("Drawable") && titles.contains("Circle"),
        "{titles:?}"
    );
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

fn assert_sound_modules(ms: &Scene) {
    let mut seen = BTreeSet::new();
    for e in &ms.edges {
        assert!(
            e.from < ms.nodes.len() && e.to < ms.nodes.len(),
            "dangling {e:?}"
        );
        assert!(seen.insert((e.from, e.to, e.kind)), "duplicate edge {e:?}");
        assert_ne!(e.from, e.to, "a module does not use itself");
    }
}

#[test]
fn a_go_project_shows_embedding_implicit_interfaces_and_packages() {
    final_forge::register_languages();
    let (mut app, ide) = open();
    let dir = project("go", "pubsub");
    let (s, ms) = diagrams(&mut app, ide, &dir);
    assert_sound(&app, ide, &s);
    assert_eq!(node(&s, "Handler").stereotype.as_deref(), Some("interface"));
    assert_eq!(node(&s, "Broker").stereotype.as_deref(), Some("struct"));
    let rows = edges(&s);
    // Nothing says `Transport` is implemented: the method sets do.
    for t in ["TCP", "HTTP", "Loopback", "Multi"] {
        has(&rows, t, "Transport", EdgeKind::Realization, None, None);
    }
    has(&rows, "JSON", "Codec", EdgeKind::Realization, None, None);
    has(&rows, "Gob", "Codec", EdgeKind::Realization, None, None);
    has(
        &rows,
        "HandlerFunc",
        "Handler",
        EdgeKind::Realization,
        None,
        None,
    );
    has(
        &rows,
        "Subscriber",
        "Handler",
        EdgeKind::Generalization,
        None,
        None,
    );
    has(
        &rows,
        "Options",
        "Codec",
        EdgeKind::Composition,
        Some("Codec"),
        Some("1"),
    );
    assert_sound_modules(&ms);
    let mrows = edges(&ms);
    assert!(
        mrows.iter().any(|e| e.0 == "broker" && e.1 == "transport"),
        "{mrows:?}"
    );
    assert!(
        mrows.iter().any(|e| e.0 == "pubsubd" && e.1 == "broker"),
        "{mrows:?}"
    );
    // The implementations of the interface, all of them.
    let id = type_id(&app, ide, "Transport");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.uml_implementations_diagram(app, &id));
    wait_for_tabs(&mut app, ide, 3);
    let t = scene(&app, ide, 2);
    assert_sound(&app, ide, &t);
    let titles: BTreeSet<&str> = t.nodes.iter().map(|n| n.title.as_str()).collect();
    for x in ["Transport", "TCP", "HTTP", "Loopback", "Multi"] {
        assert!(titles.contains(x), "{x} in {titles:?}");
    }
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_cpp_project_shows_headers_and_sources_as_one() {
    final_forge::register_languages();
    let (mut app, ide) = open();
    let dir = project("cpp", "plugins");
    let (s, ms) = diagrams(&mut app, ide, &dir);
    assert_sound(&app, ide, &s);
    assert_eq!(
        node(&s, "plug::Host").stereotype.as_deref(),
        Some("interface")
    );
    assert_eq!(
        node(&s, "plug::State").stereotype.as_deref(),
        Some("enum class")
    );
    let manager = node(&s, "plug::Manager");
    let methods: Vec<&str> = manager
        .compartments
        .last()
        .unwrap()
        .iter()
        .map(|r| r.text.as_str())
        .collect();
    assert_eq!(
        methods.iter().filter(|m| m.starts_with("loadAll")).count(),
        1,
        "declared in the header, defined in the source: {methods:?}"
    );
    let rows = edges(&s);
    has(&rows, "Manager", "Host", EdgeKind::Realization, None, None);
    has(
        &rows,
        "DynamicLoader",
        "Loader",
        EdgeKind::Realization,
        None,
        None,
    );
    has(
        &rows,
        "Manager",
        "Impl",
        EdgeKind::Composition,
        Some("impl_"),
        Some("1"),
    );
    assert_sound_modules(&ms);
    let titles: BTreeSet<&str> = ms.nodes.iter().map(|n| n.title.as_str()).collect();
    assert!(
        titles.contains("manager") && titles.contains("api"),
        "{titles:?}"
    );
    assert_eq!(
        ms.nodes.iter().filter(|n| n.title == "manager").count(),
        1,
        "manager.h and manager.cpp are one module"
    );
    let id = type_id(&app, ide, "Loader");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.uml_implementations_diagram(app, &id));
    wait_for_tabs(&mut app, ide, 3);
    let t = scene(&app, ide, 2);
    let titles: BTreeSet<&str> = t.nodes.iter().map(|n| n.title.as_str()).collect();
    assert!(
        titles.contains("plug::Loader")
            && titles.contains("plug::DynamicLoader")
            && titles.contains("plug::StaticLoader"),
        "{titles:?}"
    );
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}
