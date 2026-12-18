//! The IDE's extension points (`designer/ide/features.rs`), headless: an
//! example feature adds a menu, a palette-only command, a Help item, a
//! submenu, a tool button, a context item, a bottom page, a docked page,
//! a status item and editor decorations, and hears the IDE's events.

use std::path::PathBuf;

use ccl::comctrls::{PageControl, StatusBar, TabSheet};
use ccl::extra::TextPos;
use ccl::menus::MenuItem;
use ccl::prelude::*;
use ccl::stdctrls::ListBox;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::{
    self, CommandSpec, Decorations, GutterGlyph, GutterMark, PagePlace, PageSpec, StatusSpec,
};
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand, IdeEvent, IdeFeature};

#[derive(Default)]
struct Hello {
    said: usize,
    quiet: usize,
    events: Vec<String>,
    list: Option<Handle<ListBox>>,
}

const SAY: &str = "Hello.Say";

impl IdeFeature for Hello {
    fn id(&self) -> &'static str {
        "hello"
    }
    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(SAY, "&Say Hello")
                .menu("&Hello")
                .key("Ctrl+Alt+Y")
                .tool("run", "Say hello")
                .context("Say &Hello"),
            CommandSpec::new("Hello.Quiet", "Hello: Quiet").key("Ctrl+Alt+U"),
            CommandSpec::new("Hello.Docs", "Hello &Docs").menu("&Help"),
            CommandSpec::new("Hello.Window", "&Hello Window")
                .menu("&View/Tool &Windows")
                .check(),
        ]
    }
    fn pages(&self) -> Vec<PageSpec> {
        vec![
            PageSpec {
                id: "hello",
                caption: "Hello",
                place: PagePlace::Bottom,
            },
            PageSpec {
                id: "hello.dock",
                caption: "Hello Dock",
                place: PagePlace::Right,
            },
        ]
    }
    fn status_items(&self) -> Vec<StatusSpec> {
        vec![StatusSpec {
            id: "hello",
            width: 80,
        }]
    }
    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        let sheet = ide.page("hello").expect("the page is made before setup");
        let lb = app.create_control::<ListBox>(Some(ide.component_id()), sheet.id());
        app[lb].set_align(Align::Client);
        self.list = Some(lb);
        ide.set_status_item(app, "hello", "Hi");
    }
    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            SAY => {
                self.said += 1;
                if let Some(lb) = self.list {
                    app[lb].items_mut().add(format!("hello {}", self.said));
                }
                ide.set_page_badge(app, "hello", Some(self.said));
                ide.show_page(app, "hello");
            }
            "Hello.Quiet" => self.quiet += 1,
            "Hello.Window" => {
                let on = !ide.command_checked(app, IdeCommand::Ext(ExtCommand("Hello.Window")));
                ide.set_command_checked(app, IdeCommand::Ext(ExtCommand("Hello.Window")), on);
            }
            _ => {}
        }
    }
    fn on_event(&mut self, _ide: &mut Ide, _app: &mut App, ev: &IdeEvent) {
        let name = match ev {
            IdeEvent::ProjectOpened(_) => "project opened".to_string(),
            IdeEvent::ProjectClosed(_) => "project closed".to_string(),
            IdeEvent::FileOpened { path, .. } => {
                format!("opened {}", path.file_name().unwrap().to_string_lossy())
            }
            IdeEvent::FileSaved(p) => format!("saved {}", p.file_name().unwrap().to_string_lossy()),
            IdeEvent::FileClosed(p) => {
                format!("closed {}", p.file_name().unwrap().to_string_lossy())
            }
            IdeEvent::GutterClicked { line, area, .. } => format!("gutter {line} {area:?}"),
            IdeEvent::ActiveFileChanged(_) => return,
            _ => format!("{ev:?}"),
        };
        self.events.push(name);
    }
}

fn hello_features() -> Vec<Box<dyn IdeFeature>> {
    vec![Box::new(Hello::default())]
}

fn ide() -> (App, Handle<Ide>) {
    features::set_extra_features(Some(hello_features));
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    features::set_extra_features(None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn project(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ccl_ide_features_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "fn main() {\n    let answer = 42;\n    println!(\"{answer}\");\n}\n",
    )
    .unwrap();
    dir
}

fn captions(app: &App, container: ComponentId) -> Vec<String> {
    app.menu_items(container)
        .iter()
        .map(|i| app[Handle::<MenuItem>::from_id(*i)].plain_caption())
        .collect()
}

fn find_menu(app: &App, container: ComponentId, caption: &str) -> ComponentId {
    *app.menu_items(container)
        .iter()
        .find(|i| app[Handle::<MenuItem>::from_id(**i)].plain_caption() == caption)
        .unwrap_or_else(|| panic!("no {caption} in {:?}", captions(app, container)))
}

fn hello(app: &App, ide: Handle<Ide>) -> (usize, usize, Vec<String>) {
    let h = app[ide].feature::<Hello>().unwrap();
    (h.said, h.quiet, h.events.clone())
}

#[test]
fn a_feature_adds_menus_keys_pages_and_status_items() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let menu = app[ide].form.menu().unwrap();
    // New menus take their place; the moved Model menu kept its own.
    // (Other features add menus of their own: the order is what counts.)
    let tops = captions(&app, menu);
    let order: Vec<&str> = [
        "File",
        "Edit",
        "View",
        "Search",
        "Run",
        "Project",
        "Model",
        "Component",
        "Hello",
        "Tools",
        "Help",
    ]
    .into_iter()
    .filter(|m| tops.iter().any(|t| t == m))
    .collect();
    let seen: Vec<&str> = tops
        .iter()
        .map(String::as_str)
        .filter(|t| order.contains(t))
        .collect();
    assert_eq!(seen, order, "{tops:?}");
    assert_eq!(order.len(), 11, "{tops:?}");
    let model = find_menu(&app, menu, "Model");
    assert_eq!(
        captions(&app, model),
        [
            "Class Diagram",
            "Project Class Diagram",
            "Show in Class Diagram",
            "Module Dependencies",
            "Trait Implementations",
            "Call Hierarchy",
            "-",
            "Open Diagram...",
            "Export Diagram...",
            "Refresh Code Model"
        ]
    );
    let help = find_menu(&app, menu, "Help");
    // Feature items go above About (the built-in features add their own).
    let h = captions(&app, help);
    assert_eq!(
        h[h.len() - 3..],
        ["Hello Docs", "-", "About Final Forge..."]
    );
    let view = find_menu(&app, menu, "View");
    let v = captions(&app, view);
    let at = |s: &str| {
        v.iter()
            .position(|c| c == s)
            .unwrap_or_else(|| panic!("{s} in {v:?}"))
    };
    assert!(
        at("Inlay Type Hints") < at("AI Assistant") && at("AI Assistant") < at("Tool Windows"),
        "{v:?}"
    );
    let tw = find_menu(&app, view, "Tool Windows");
    assert!(captions(&app, tw).contains(&"Hello Window".to_string()));

    // Keys: on the menu, in the key mappings, in the palette.
    let say = IdeCommand::Ext(ExtCommand(SAY));
    assert_eq!(app[ide].shortcut_of(say).to_string(), "Ctrl+Alt+Y");
    let names: Vec<String> = app[ide]
        .command_list()
        .iter()
        .map(|c| c.name.clone())
        .collect();
    assert!(
        names.contains(&"Hello: Say Hello".to_string())
            && names.contains(&"Hello: Quiet".to_string())
            && names.contains(&"View: Tool Windows: Hello Window".to_string()),
        "{names:?}"
    );
    assert!(
        names.contains(&"Model: Class Diagram".to_string())
            && names.contains(&"View: AI Assistant".to_string())
    );
    let ctrl_alt = ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Alt]);
    app.key_down(VirtualKey::from_char('Y'), ctrl_alt);
    app.pump(2);
    assert_eq!(hello(&app, ide).0, 1, "the menu key runs it");
    app.key_down(VirtualKey::from_char('U'), ctrl_alt);
    app.pump(2);
    assert_eq!(
        hello(&app, ide).1,
        1,
        "a palette-only command's key runs it"
    );
    // A remapped key goes to the palette-only command's carrier too.
    let k = ShortCut::parse("Ctrl+Alt+J").unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_shortcuts(app, &[(IdeCommand::Ext(ExtCommand("Hello.Quiet")), k)])
    });
    app.key_down(VirtualKey::from_char('J'), ctrl_alt);
    app.pump(2);
    assert_eq!(hello(&app, ide).1, 2);

    // The command runs, the bottom page shows with a badge.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, say));
    assert_eq!(hello(&app, ide).0, 2);
    let page = app[ide].page("hello").unwrap();
    assert_eq!(app[page].caption(), "Hello (2)");
    let pages = app[ide].bottom_pages.unwrap();
    assert_eq!(app[pages].active_page(), Some(page.id()));
    // A check item.
    let window = IdeCommand::Ext(ExtCommand("Hello.Window"));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, window));
    assert!(app[ide].command_checked(&app, window));
    // From an event handler: with_feature.
    let said = features::with_feature::<Hello, _>(&mut app, ide.id(), |h, _, _| h.said).unwrap();
    assert_eq!(said, 2);

    // The docked page sits beside Projects.
    let dock = app[ide].page("hello.dock").unwrap();
    let pc = app.control(dock.id()).unwrap().ctl().parent().unwrap();
    let first = app[Handle::<PageControl>::from_id(pc)].pages(&app)[0];
    assert_eq!(
        app[Handle::<TabSheet>::from_id(first)].caption(),
        "Projects"
    );
    // The status item.
    let status: Handle<StatusBar> = app[ide].status.unwrap();
    let i = app[ide].status_item_index("hello").unwrap();
    assert_eq!(app[status].panels().get(i).unwrap().text, "Hi");
    // The tool button and the context item.
    let tb = app[ide].toolbar.unwrap();
    let hints: Vec<String> = app[tb]
        .ctl()
        .children()
        .iter()
        .filter_map(|c| app.control(*c).map(|c| c.ctl().hint().to_string()))
        .collect();
    assert!(
        hints.iter().any(|h| h == "Say hello (Ctrl+Alt+Y)"),
        "{hints:?}"
    );
    // The moved assistant still opens its page.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand("ShowAssistant")))
    });
    let active = app[pages].active_page().unwrap();
    assert_eq!(
        app[Handle::<TabSheet>::from_id(active)].caption(),
        "AI Assistant"
    );
}

#[test]
fn decorations_follow_the_file_and_the_feature_hears_the_events() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("decor");
    let main = dir.join("src").join("main.rs");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    // Set on a file that is not open... (open_project_dir opened main.rs: close it first)
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::CloseAll));
    assert!(app[ide].docs.is_empty());
    let bp = Decorations {
        gutter: vec![GutterMark::new(1, GutterGlyph::Dot, Color::Rgb(200, 0, 0)).with_tag(7)],
        ..Default::default()
    };
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_decorations(app, &main, "debug", bp.clone())
    });
    // ... and it gets them when it opens.
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None))
            .unwrap()
    );
    let editor = app[ide].editor_of(&main).unwrap();
    assert_eq!(app[editor].gutter_marks_at(1).len(), 1);
    // The mark follows an edit, and stays with the file when it closes.
    app.with_taken_as::<ccl::extra::CodeEdit, _>(editor, |app, e| {
        e.set_caret(TextPos::new(0, 0), false);
        e.insert_text(app, "// top\n");
    });
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Save));
    let i = app[ide].doc_index(&main).unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, ide| ide.close_doc(app, i, false));
    let kept = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.decorations_of(app, &main, "debug"))
        .unwrap()
        .unwrap();
    assert_eq!(kept.gutter[0].line, 2);
    assert_eq!(app[ide].decorated_files(&app, "debug").len(), 1);
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None))
            .unwrap()
    );
    let editor = app[ide].editor_of(&main).unwrap();
    assert_eq!(app[editor].gutter_marks_at(2).len(), 1);

    // A click in the gutter reaches the feature (the line numbers here:
    // the text widgetset has a one-cell glyph margin, so a click at x=1 lands in it).  The page switch of the reopened tab finishes over a few idle rounds, and
    // the "Nothing is open" placeholder covers the editor until then: wait for it to be gone, not for a fixed time.
    let mut calm = 0;
    for _ in 0..400 {
        app.sync();
        app.pump(1);
        calm = if app[ide].empty_editor.is_some_and(|l| app[l].ctl.visible()) {
            0
        } else {
            calm + 1
        };
        if calm >= 5 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(calm >= 5, "the placeholder is still over the editor");
    let editor = app[ide].editor_of(&main).unwrap();
    let y = app[editor].pos_to_point(TextPos::new(2, 0)).unwrap().y + 1;
    let p = app.client_to_form(editor.id(), Point::new(1, y));
    app.mouse_down(ide.id(), MouseButton::Left, ShiftState::empty(), p);
    app.mouse_up(ide.id(), MouseButton::Left, ShiftState::empty(), p);
    app.pump(3);
    let (_, _, events) = hello(&app, ide);
    assert!(events.contains(&"project opened".to_string()), "{events:?}");
    assert!(
        events.contains(&"opened main.rs".to_string())
            && events.contains(&"saved main.rs".to_string())
            && events.contains(&"closed main.rs".to_string()),
        "{events:?}"
    );
    assert!(events.iter().any(|e| e == "gutter 2 Glyph"), "{events:?}");

    // Clearing the layer clears every file.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.clear_decoration_layer(app, "debug"));
    assert!(app[editor].decorations("debug").is_none());
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::CloseProject));
    assert!(hello(&app, ide).2.contains(&"project closed".to_string()));
    let _ = std::fs::remove_dir_all(&dir);
}
