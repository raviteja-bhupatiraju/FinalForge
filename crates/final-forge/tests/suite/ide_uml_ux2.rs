//! The class and module diagrams for readers of any language, in the real
//! IDE: Module Dependencies of projects whose files sit in `src/`, mutual
//! dependencies and their option, the language's own noise option, the
//! one-click method dependencies, the compact layout of a ring and the
//! layout that survives a refresh.

use std::path::PathBuf;

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::Ide;
use forge_core::designer::uml::scene::Scene;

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
    let dir = std::env::temp_dir().join(format!("ff_uml_ux2_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (p, text) in files {
        let path = dir.join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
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

fn open_and_run(app: &mut App, ide: Handle<Ide>, dir: &std::path::Path, cmd: &str) -> Scene {
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, dir))
            .unwrap()
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.uml_execute(app, cmd));
    wait_for_tabs(app, ide, 1);
    scene(app, ide, 0)
}

const PY: &[(&str, &str)] = &[
    (
        "src/app.py",
        "from src import util\nfrom src.store import Store\n\nclass App:\n    def __init__(self):\n        self.store = Store()\n\n    def run(self):\n        util.helper()\n",
    ),
    ("src/util.py", "def helper():\n    return 1\n"),
    (
        "src/store.py",
        "from src.util import helper\n\nclass Store:\n    def __init__(self):\n        self.items = []\n",
    ),
];

#[test]
fn module_dependencies_of_a_python_project_with_a_src_folder_are_drawn() {
    final_forge::register_languages();
    let (mut app, ide) = open();
    let mut files = PY.to_vec();
    files.push((
        "pyproject.toml",
        "[project]\nname = \"demo\"\nversion = \"0.1\"\n",
    ));
    let dir = write_project("py_modules", &files);
    let s = open_and_run(&mut app, ide, &dir, "ModuleDiagram");
    let titles: Vec<&str> = s.nodes.iter().map(|n| n.title.as_str()).collect();
    for want in ["app", "util", "store"] {
        assert!(titles.contains(&want), "{titles:?}");
    }
    assert!(!s.edges.is_empty(), "imports are drawn");
    // The scope line says what is drawn.
    let line = app[ide].uml.tabs[0].scope_text.clone();
    assert!(line.contains("3 modules"), "{line}");
    // A diagram file made by the old default (the crate alone) joins the new one.
    let krate = app[ide].uml.tabs[0].doc.title.clone();
    {
        let d = &mut app[ide].uml.tabs[0].doc;
        d.auto_scope = false;
        d.elements = vec![krate];
    }
    app.with_taken_as::<Ide, _>(ide, |app, i| i.uml_refresh_all(app));
    assert_eq!(
        scene(&app, ide, 0).nodes.len(),
        3,
        "the old file's one-box list was replaced"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mutual_dependencies_are_marked_and_the_option_hides_the_mark() {
    final_forge::register_languages();
    let (mut app, ide) = open();
    let dir = write_project(
        "mutual",
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"mutual\"\nversion = \"0.1.0\"\n",
            ),
            ("src/lib.rs", "pub mod a;\npub mod b;\n"),
            (
                "src/a.rs",
                "use crate::b::B;\npub struct A;\npub fn f(_b: B) {}\n",
            ),
            (
                "src/b.rs",
                "use crate::a::A;\npub struct B;\npub fn g(_a: A) {}\n",
            ),
        ],
    );
    let s = open_and_run(&mut app, ide, &dir, "ModuleDiagram");
    assert!(
        s.edges.iter().filter(|e| e.alert).count() == 2,
        "{:?}",
        s.edges
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        let p = i.uml.tabs[0].path.clone();
        i.uml_set_option(
            app,
            &p,
            final_forge::designer::ide::uml_ui::Opt::MarkCycles,
            false,
        );
    });
    let s = scene(&app, ide, 0);
    assert!(s.edges.iter().all(|e| !e.alert), "the marking is off");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_ring_of_classes_opens_compact_and_keeps_its_boxes_on_refresh() {
    final_forge::register_languages();
    let (mut app, ide) = open();
    let mut src = String::new();
    for i in 0..12 {
        src.push_str(&format!(
            "pub struct R{i} {{ pub next: Box<R{}>, pub name: String }}\n",
            (i + 1) % 12
        ));
    }
    let dir = write_project(
        "ring",
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"ring\"\nversion = \"0.1.0\"\n",
            ),
            ("src/lib.rs", &src),
        ],
    );
    let s = open_and_run(&mut app, ide, &dir, "ProjectClassDiagram");
    let b = s.bounds();
    assert!(s.compact, "the layered ring would be one column");
    assert!(b.height() < 3 * b.width(), "{} x {}", b.width(), b.height());
    // A refresh does not move the boxes.
    let before: Vec<_> = s.nodes.iter().map(|n| (n.key.clone(), n.pos)).collect();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.uml_refresh_all(app));
    let after: Vec<_> = scene(&app, ide, 0)
        .nodes
        .iter()
        .map(|n| (n.key.clone(), n.pos))
        .collect();
    assert_eq!(before, after);
    // The layout is in the diagram's file.
    let saved = forge_core::designer::uml::DiagramDoc::load(&app[ide].uml.tabs[0].path).unwrap();
    assert_eq!(saved.positions.len(), 12);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_haskell_project_gets_haskells_noise_option_and_a_zig_one_the_dependencies() {
    final_forge::register_languages();
    let (mut app, ide) = open();
    let dir = write_project(
        "hs_noise",
        &[
            ("shapes.cabal", "name: shapes\nversion: 0.1\n"),
            (
                "src/Shapes.hs",
                "module Shapes where\n\ndata Color = Red | Green deriving (Show, Eq, Ord)\n",
            ),
        ],
    );
    let s = open_and_run(&mut app, ide, &dir, "ProjectClassDiagram");
    let color = s.nodes.iter().find(|n| n.title == "Color").unwrap();
    assert!(
        !color.tags.clone().unwrap_or_default().contains("Show"),
        "{:?}",
        color.tags
    );
    let captions: Vec<String> = app[ide].uml.tabs[0]
        .opt_checks
        .iter()
        .map(|(_, c)| app[*c].caption().to_string())
        .collect();
    assert!(
        captions.iter().any(|c| c == "Hide deriving noise"),
        "{captions:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);

    let (mut app, ide) = open();
    let dir = write_project(
        "zig_deps",
        &[
            (
                "build.zig",
                "const std = @import(\"std\");\npub fn build(b: *std.Build) void { _ = b; }\n",
            ),
            (
                "src/main.zig",
                "const Point = struct { x: f32 };\nconst Line = struct { a: u8 };\nconst Shape = struct {\n    pub fn len(self: Shape, l: Line, p: Point) f32 { _ = l; return p.x; }\n};\n",
            ),
        ],
    );
    let s = open_and_run(&mut app, ide, &dir, "ProjectClassDiagram");
    let _ = s;
    let doc = &app[ide].uml.tabs[0].doc;
    assert!(
        doc.options.show_dependencies,
        "Zig has no field-based relations: method dependencies start on"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
