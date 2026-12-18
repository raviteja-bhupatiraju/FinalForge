//! The Markdown viewer, headless: a Markdown file opens with the Text, Rendered and Side by Side
//! tabs, the rendered view shows the editor's live text, links go where they should, and the
//! settings turn the viewer off or pick the tab a file opens on.

use std::path::{Path, PathBuf};
use std::time::Duration;

use ccl::comctrls::TabControl;
use ccl::extra::CodeEdit;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::markdown::{self, MarkdownFeature, Mode};
use final_forge::designer::ide::features::{self, ExtCommand};
use final_forge::designer::ide::{Ide, IdeCommand};

fn ide() -> (App, Handle<Ide>) {
    features::set_extra_features(None);
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn folder(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ccl_ide_md_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    std::fs::write(dir.join("README.md"), "# Title\n\nSome *emphasis*, **strong** and `code`.\n\n- one\n- [x] done\n\n```rust\nfn main() {}\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n## Second part\n\nSee [the guide](docs/guide.md#details) and [web](https://example.com) and [jump](#second-part).\n\n![logo](docs/logo.png)\n").unwrap();
    std::fs::write(dir.join("docs/guide.md"), "# Guide\n\n## Details\n\ntext\n").unwrap();
    std::fs::write(dir.join("docs/logo.png"), [0u8; 4]).unwrap();
    std::fs::write(dir.join("note.txt"), "plain\n").unwrap();
    dir
}

fn open(app: &mut App, ide: Handle<Ide>, p: &Path) {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, p, None));
    app.pump(3);
}

fn page<R>(app: &mut App, ide: Handle<Ide>, p: &Path, f: impl FnOnce(&markdown::MdPage) -> R) -> R {
    app.with_taken_as::<Ide, _>(ide, |_, i| {
        f(i.feature::<MarkdownFeature>()
            .unwrap()
            .page_of(p)
            .expect("a Markdown page"))
    })
    .unwrap()
}

fn rendered(app: &mut App, ide: Handle<Ide>, p: &Path) -> String {
    let view = page(app, ide, p, |m| m.view);
    app[view].plain_text(app)
}

fn pick(app: &mut App, ide: Handle<Ide>, p: &Path, mode: Mode) {
    let tabs = page(app, ide, p, |m| m.tabs);
    let index = match mode {
        Mode::Text => 0,
        Mode::Rendered => 1,
        Mode::Split => 2,
    };
    app.with_taken_as::<TabControl, _>(tabs.id(), |app, t| t.select_tab(app, index));
    app.pump(4);
}

#[test]
fn a_markdown_file_has_text_and_rendered_tabs() {
    let dir = folder("tabs");
    let (mut app, ide) = ide();
    let p = dir.join("README.md");
    open(&mut app, ide, &p);
    let (tabs, view, editor, mode) =
        page(&mut app, ide, &p, |m| (m.tabs, m.view, m.editor, m.mode));
    assert_eq!(mode, Mode::Text);
    let names: Vec<String> = app[tabs].tabs().iter().cloned().collect();
    assert_eq!(&names[..2], ["Text", "Rendered"]);
    assert!(app[editor].ctl.visible() && !app[view].ctl.visible());
    // Rendered: the view shows, the editor hides.
    pick(&mut app, ide, &p, Mode::Rendered);
    assert!(!app[editor].ctl.visible() && app[view].ctl.visible());
    let text = rendered(&mut app, ide, &p);
    for want in [
        "Title",
        "emphasis",
        "strong",
        "code",
        "one",
        "fn main() {}",
        "Second part",
        "the guide",
    ] {
        assert!(text.contains(want), "{want} missing in {text:?}");
    }
    assert!(
        !text.contains("**strong**") && !text.contains("# Title"),
        "{text:?}"
    );
    // Back to the text; side by side shows both.
    pick(&mut app, ide, &p, Mode::Text);
    assert!(app[editor].ctl.visible() && !app[view].ctl.visible());
    pick(&mut app, ide, &p, Mode::Split);
    assert!(app[editor].ctl.visible() && app[view].ctl.visible());
}

#[test]
fn other_files_have_no_tabs() {
    let dir = folder("plain");
    let (mut app, ide) = ide();
    let t = dir.join("note.txt");
    open(&mut app, ide, &t);
    assert!(
        app.with_taken_as::<Ide, _>(ide, |_, i| i
            .feature::<MarkdownFeature>()
            .unwrap()
            .page_of(&t)
            .is_none())
            .unwrap()
    );
}

#[test]
fn edits_in_text_appear_in_rendered() {
    let dir = folder("live");
    let (mut app, ide) = ide();
    let p = dir.join("README.md");
    open(&mut app, ide, &p);
    let editor = page(&mut app, ide, &p, |m| m.editor);
    pick(&mut app, ide, &p, Mode::Split);
    assert!(!rendered(&mut app, ide, &p).contains("Brand new line"));
    app.with_taken_as::<CodeEdit, _>(editor.id(), |app, e| {
        e.insert_text(app, "## Brand new line\n\n")
    });
    app.pump(3);
    std::thread::sleep(Duration::from_millis(350));
    app.pump(3);
    assert!(rendered(&mut app, ide, &p).contains("Brand new line"));
    // Edited while hidden: the next switch shows it at once.
    pick(&mut app, ide, &p, Mode::Text);
    app.with_taken_as::<CodeEdit, _>(editor.id(), |app, e| e.insert_text(app, "Hidden edit\n\n"));
    app.pump(3);
    pick(&mut app, ide, &p, Mode::Rendered);
    assert!(rendered(&mut app, ide, &p).contains("Hidden edit"));
    // The file on disk was not touched.
    assert!(!std::fs::read_to_string(&p).unwrap().contains("Hidden edit"));
}

#[test]
fn the_command_flips_between_the_tabs() {
    let dir = folder("toggle");
    let (mut app, ide) = ide();
    let p = dir.join("README.md");
    open(&mut app, ide, &p);
    let run = |app: &mut App| {
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.execute(app, IdeCommand::Ext(ExtCommand(markdown::TOGGLE)))
        });
        app.pump(3);
    };
    run(&mut app);
    assert_eq!(page(&mut app, ide, &p, |m| m.mode), Mode::Rendered);
    let tabs = page(&mut app, ide, &p, |m| m.tabs);
    assert_eq!(app[tabs].tab_index(), 1);
    run(&mut app);
    assert_eq!(page(&mut app, ide, &p, |m| m.mode), Mode::Text);
    assert_eq!(app[tabs].tab_index(), 0);
}

#[test]
fn links_go_to_files_headings_and_the_web() {
    let dir = folder("links");
    let (mut app, ide) = ide();
    let p = dir.join("README.md");
    open(&mut app, ide, &p);
    pick(&mut app, ide, &p, Mode::Rendered);
    let follow = |app: &mut App, url: &str| {
        let (p, url) = (p.clone(), url.to_string());
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.with_feature::<MarkdownFeature, _>(app, |f, ide, app| f.follow(ide, app, &p, &url))
        });
        app.pump(3);
    };
    // A relative Markdown link opens in the IDE, at its heading.
    follow(&mut app, "docs/guide.md#details");
    let guide = dir.join("docs/guide.md");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |_, i| i.doc_index(&guide).is_some())
            .unwrap()
    );
    // `../` is resolved against the file's folder.
    follow(&mut app, "../README.md");
    // An anchor on the page scrolls, a missing one says so; the web does not open a file.
    follow(&mut app, "#second-part");
    follow(&mut app, "https://example.com/x");
    let last = app
        .with_taken_as::<Ide, _>(ide, |_, i| {
            i.feature::<MarkdownFeature>().unwrap().last_link.clone()
        })
        .unwrap();
    assert_eq!(last.as_deref(), Some("https://example.com/x"));
    let docs = app
        .with_taken_as::<Ide, _>(ide, |_, i| i.docs.len())
        .unwrap();
    follow(&mut app, "missing.md");
    assert_eq!(
        app.with_taken_as::<Ide, _>(ide, |_, i| i.docs.len())
            .unwrap(),
        docs
    );
}

#[test]
fn the_settings_choose_the_first_tab_and_can_turn_the_viewer_off() {
    let dir = folder("settings");
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(app, markdown::SET_DEFAULT, "rendered")
    });
    let p = dir.join("README.md");
    open(&mut app, ide, &p);
    let (mode, tabs, view) = page(&mut app, ide, &p, |m| (m.mode, m.tabs, m.view));
    assert_eq!(mode, Mode::Rendered);
    assert_eq!(app[tabs].tab_index(), 1);
    assert!(app[view].ctl.visible());
    assert!(rendered(&mut app, ide, &p).contains("Second part"));
    // Off: the next Markdown file is a plain code tab.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(app, markdown::SET_ENABLED, "false")
    });
    let g = dir.join("docs/guide.md");
    open(&mut app, ide, &g);
    assert!(
        app.with_taken_as::<Ide, _>(ide, |_, i| i
            .feature::<MarkdownFeature>()
            .unwrap()
            .page_of(&g)
            .is_none())
            .unwrap()
    );
}

#[test]
fn an_anchor_link_scrolls_to_its_heading() {
    let dir = folder("anchor");
    let long = dir.join("long.md");
    let mut text = String::from("# Top\n\n");
    for i in 0..120 {
        text.push_str(&format!("Paragraph number {i} with some words in it.\n\n"));
    }
    text.push_str("## The End\n\nlast\n");
    std::fs::write(&long, text).unwrap();
    let (mut app, ide) = ide();
    open(&mut app, ide, &long);
    pick(&mut app, ide, &long, Mode::Rendered);
    let view = page(&mut app, ide, &long, |m| m.view);
    app.pump(3);
    assert_eq!(app[view].top_offset(), 0);
    let p = long.clone();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.with_feature::<MarkdownFeature, _>(app, |f, ide, app| f.follow(ide, app, &p, "#the-end"))
    });
    app.pump(3);
    assert!(app[view].top_offset() > 500, "{}", app[view].top_offset());
}
