//! The IDE with the real web language servers (typescript-language-server
//! and vscode-langservers-extracted, installed with `npm install --global
//! vscode-langservers-extracted typescript typescript-language-server`):
//! a project made from the Web Application template gets diagnostics,
//! completion, hover and go to definition in its JavaScript, CSS, HTML
//! and JSON files, and F9 serves it.  Ignored by default (it needs Node.js
//! and the servers): `cargo test -p final-forge --test suite ide_web -- --ignored`.

use std::io::{Read, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use ccl::extra::{CodeEdit, TextPos};
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::{Ide, IdeCommand};
use final_forge::lang::{LanguageServer, ToolPaths, web};

fn pump_until(app: &mut App, secs: u64, what: &str, mut done: impl FnMut(&mut App) -> bool) {
    let end = Instant::now() + Duration::from_secs(secs);
    while !done(app) {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        app.pump(1);
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// Opens `path` and returns its editor.
fn open(app: &mut App, ide: Handle<Ide>, path: &Path) -> Handle<CodeEdit> {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, path, None));
    let i = app[ide]
        .docs
        .iter()
        .position(|d| d.path == path)
        .expect("opened");
    app[ide].docs[i].editor
}

/// Waits until the status bar says server `name` is ready.
fn wait_ready(app: &mut App, ide: Handle<Ide>, name: &str) {
    let sb = app[ide].status.unwrap();
    let want = format!("{name}: ready");
    pump_until(app, 60, &want.clone(), |app| {
        (0..app[sb].panels().len()).any(|i| app[sb].panel_text(i) == want)
    });
}

fn complete(app: &mut App, editor: Handle<CodeEdit>, pos: TextPos, trigger: Option<char>) {
    app.with_taken_as::<CodeEdit, _>(editor, |app, e| {
        e.set_caret(pos, false);
        let mut args = ccl::extra::CompletionRequestArgs {
            pos,
            trigger,
            manual: trigger.is_none(),
        };
        ccl::fire!(e.on_completion_request, app, e, &mut args);
    });
}

fn hover(app: &mut App, editor: Handle<CodeEdit>, pos: TextPos) {
    app.with_taken_as::<CodeEdit, _>(editor, |app, e| {
        let mut pos = pos;
        ccl::fire!(e.on_hover_request, app, e, &mut pos);
    });
}

#[test]
#[ignore = "external: the TypeScript, CSS, HTML and JSON language servers"]
fn web_language_servers_drive_web_files() {
    let missing: Vec<&str> = [
        &web::TsServer as &dyn LanguageServer,
        &web::CSS_SERVER,
        &web::HTML_SERVER,
        &web::JSON_SERVER,
    ]
    .iter()
    .filter(|s| s.command(&ToolPaths::default()).is_none())
    .map(|s| s.name())
    .collect();
    assert!(
        missing.is_empty(),
        "not installed: {missing:?} ({})",
        web::install_command()
    );
    let dir = std::env::temp_dir().join(format!("ccl_ide_web_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let index = web::create_template("web_application", &dir).unwrap();
    // A type error, for the TypeScript server's diagnostics (checkJs).
    let app_js = dir.join("app.js");
    let mut js = std::fs::read_to_string(&app_js).unwrap();
    js.push_str("\nconst answer = 42;\nanswer.toUpperCase();\ngreeting(\"x\");\n");
    std::fs::write(&app_js, &js).unwrap();
    let css = dir.join("style.css");
    std::fs::write(
        &css,
        ":root {\n  --accent: #b7410e;\n}\n\nh1 {\n  colr: red;\n  color: var(--accent);\n}\n",
    )
    .unwrap();
    let json = dir.join("data.json");
    std::fs::write(&json, "{\n  \"a\": 1\n  \"b\": 2\n}\n").unwrap();

    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));

    // JavaScript: typescript-language-server.
    let ed = open(&mut app, ide, &app_js);
    let h = ed;
    pump_until(&mut app, 90, "JavaScript diagnostics", |app| {
        app[h]
            .diagnostics()
            .iter()
            .any(|d| d.message.contains("toUpperCase"))
    });
    let lines: Vec<String> = js.lines().map(str::to_string).collect();
    let call = lines
        .iter()
        .position(|l| l.starts_with("greeting("))
        .unwrap();
    let def = lines
        .iter()
        .position(|l| l.starts_with("export function greeting"))
        .unwrap();
    hover(&mut app, ed, TextPos::new(call, 2));
    pump_until(&mut app, 30, "JavaScript hover", |app| {
        app[h].hover_visible()
    });
    assert!(
        app[h]
            .hover_lines()
            .join("\n")
            .contains("greeting(name: string): string"),
        "{:?}",
        app[h].hover_lines()
    );
    app[h].set_caret(TextPos::new(call, 2), false);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::OpenCode));
    pump_until(&mut app, 30, "JavaScript go to definition", |app| {
        app[h].caret().line == def
    });
    // `document.` completes the DOM.
    let end = lines.len();
    app.with_taken_as::<CodeEdit, _>(ed, |app, e| {
        e.set_caret(TextPos::new(end, 0), false);
        e.insert_text(app, "document.\n");
    });
    complete(&mut app, ed, TextPos::new(end, 9), Some('.'));
    pump_until(&mut app, 30, "JavaScript completion", |app| {
        app[h].completion_visible()
    });
    assert!(
        app[h]
            .completion_labels()
            .iter()
            .any(|l| l == "getElementById"),
        "{:?}",
        app[h].completion_labels()
    );
    app[h].hide_completions();

    // CSS: vscode-css-language-server.
    let ed = open(&mut app, ide, &css);
    let h = ed;
    pump_until(&mut app, 60, "CSS diagnostics", |app| {
        app[h]
            .diagnostics()
            .iter()
            .any(|d| d.message.contains("colr"))
    });
    hover(&mut app, ed, TextPos::new(5, 3));
    pump_until(&mut app, 30, "CSS hover", |app| app[h].hover_visible());
    app[h].set_caret(TextPos::new(6, 16), false);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::OpenCode));
    pump_until(&mut app, 30, "CSS go to definition", |app| {
        app[h].caret().line == 1
    });
    complete(&mut app, ed, TextPos::new(5, 4), None);
    pump_until(&mut app, 30, "CSS completion", |app| {
        app[h].completion_visible()
    });
    assert!(
        app[h].completion_labels().iter().any(|l| l == "color"),
        "{:?}",
        app[h].completion_labels()
    );
    app[h].hide_completions();

    // HTML: vscode-html-language-server.
    let ed = open(&mut app, ide, &index);
    let h = ed;
    let html = std::fs::read_to_string(&index).unwrap();
    let main = html.lines().position(|l| l.trim() == "<main>").unwrap();
    wait_ready(&mut app, ide, "vscode-html-language-server");
    hover(&mut app, ed, TextPos::new(main, 4));
    pump_until(&mut app, 60, "HTML hover", |app| app[h].hover_visible());
    assert!(
        app[h]
            .hover_lines()
            .join("\n")
            .to_lowercase()
            .contains("main"),
        "{:?}",
        app[h].hover_lines()
    );
    app.with_taken_as::<CodeEdit, _>(ed, |app, e| {
        e.set_caret(TextPos::new(main + 1, 0), false);
        e.insert_text(app, "    <\n");
    });
    complete(&mut app, ed, TextPos::new(main + 1, 5), Some('<'));
    pump_until(&mut app, 30, "HTML completion", |app| {
        app[h].completion_visible()
    });
    assert!(
        app[h].completion_labels().iter().any(|l| l == "section"),
        "{:?}",
        app[h].completion_labels()
    );
    app[h].hide_completions();

    // JSON: vscode-json-language-server.
    let ed = open(&mut app, ide, &json);
    let h = ed;
    pump_until(&mut app, 60, "JSON diagnostics", |app| {
        !app[h].diagnostics().is_empty()
    });

    // F9 with the page in the editor serves the folder.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.open_file(app, &index, None);
        i.execute(app, IdeCommand::RunApp)
    });
    let url = app[ide]
        .feature::<final_forge::designer::ide::features::web::WebFeature>()
        .and_then(|f| f.last_url().map(str::to_string))
        .expect("served");
    let port: u16 = url
        .trim_start_matches("http://127.0.0.1:")
        .split('/')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let mut c = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(c, "GET /index.html HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
    let mut body = String::new();
    c.read_to_string(&mut body).unwrap();
    assert!(
        body.starts_with("HTTP/1.1 200") && body.contains("app.js"),
        "{body}"
    );

    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::RestartLanguageServer)
    });
    let _ = std::fs::remove_dir_all(&dir);
}

/// The line of `editor` that is `text` once trimmed, if any.
fn line_of(app: &App, editor: Handle<CodeEdit>, text: &str) -> Option<usize> {
    (0..app[editor].line_count()).find(|&l| app[editor].line_text(l).trim() == text)
}

/// HTML as VS Code edits it, with the real vscode-html-language-server
/// (needs both it and emmet-language-server): closing tags and attribute quotes
/// typed for you, tag names renamed together, CSS completion in a
/// `<style>` element, Ctrl+Click on a link, formatting, Emmet
/// abbreviations, and color swatches in a style sheet.
#[test]
#[ignore = "external: vscode-html-language-server and emmet-language-server"]
fn html_editing_with_the_web_servers() {
    assert!(
        web::HTML_SERVER.command(&ToolPaths::default()).is_some(),
        "vscode-html-language-server is not installed ({})",
        web::install_command()
    );
    let emmet = web::EMMET_SERVER.command(&ToolPaths::default()).is_some();
    assert!(
        emmet,
        "emmet-language-server is not installed (npm install --global {})",
        web::EMMET_PACKAGE
    );
    let dir = std::env::temp_dir().join(format!("ccl_ide_html_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let index = dir.join("index.html");
    std::fs::write(&index, "<!DOCTYPE html>\n<html>\n<head>\n<style>\n  body {  }\n</style>\n</head>\n<body>\n\n\n\n</body>\n</html>\n").unwrap();
    std::fs::write(dir.join("other.html"), "<p>other</p>\n").unwrap();
    let css = dir.join("style.css");
    std::fs::write(&css, "a {\n  color: #ff0000;\n}\n").unwrap();

    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
    let ed = open(&mut app, ide, &index);
    wait_ready(&mut app, ide, "vscode-html-language-server");
    app.set_focus(ed.id());

    // `>` closes the element: `</section>` after the caret.
    app[ed].set_caret(TextPos::new(8, 0), false);
    app.type_text("<section>");
    pump_until(&mut app, 20, "the closing tag", |app| {
        app[ed].line_text(8) == "<section></section>"
    });
    assert_eq!(app[ed].caret(), TextPos::new(8, 9));
    // Enter between the tags: an indented line, the end tag below.
    app.key_down(VirtualKey::RETURN, ShiftState::empty());
    assert_eq!(
        (app[ed].line_text(9).trim(), app[ed].line_text(10).as_str()),
        ("", "</section>")
    );
    app.with_taken_as::<CodeEdit, _>(ed, |app, e| {
        e.run_action(app, &ccl::extra::EditorAction::Undo)
    });
    assert_eq!(app[ed].line_text(8), "<section></section>");

    // The start tag's name renamed renames the end tag's (linked editing).
    app[ed].set_caret(TextPos::new(8, 9), false);
    for _ in 0..4 {
        app.key_down(VirtualKey::LEFT, ShiftState::empty());
    }
    pump_until(&mut app, 20, "the linked tag names", |app| {
        app[ed].linked_ranges().len() == 2
    });
    app.type_text("x");
    assert_eq!(app[ed].line_text(8), "<sectxion></sectxion>");

    // `=` quotes the attribute value, `</` closes the element.
    app[ed].set_caret(TextPos::new(9, 0), false);
    app.type_text("<a href=");
    pump_until(&mut app, 20, "the attribute quotes", |app| {
        app[ed].line_text(9) == "<a href=\"\""
    });
    // Between them, the values: here the folder's files.
    pump_until(&mut app, 20, "the href completion", |app| {
        app[ed]
            .completion_labels()
            .iter()
            .any(|l| l == "other.html")
    });
    app[ed].hide_completions();
    app.type_text("other.html");
    app[ed].hide_completions();
    app.key_down(VirtualKey::TAB, ShiftState::empty());
    app.type_text(">go</");
    pump_until(&mut app, 20, "the end tag after </", |app| {
        app[ed].line_text(9) == "<a href=\"other.html\">go</a>"
    });

    // CSS completion in the page's style sheet.
    let style = line_of(&app, ed, "body {  }").unwrap();
    app[ed].set_caret(TextPos::new(style, 9), false);
    app.type_text("col");
    complete(&mut app, ed, TextPos::new(style, 12), None);
    pump_until(&mut app, 30, "CSS completion in <style>", |app| {
        app[ed].completion_labels().iter().any(|l| l == "color")
    });
    app[ed].hide_completions();
    app.with_taken_as::<CodeEdit, _>(ed, |app, e| {
        e.run_action(app, &ccl::extra::EditorAction::Undo)
    });

    // Ctrl+Click on the link opens the file.
    app.with_taken_as::<CodeEdit, _>(ed, |app, e| {
        let mut pos = TextPos::new(9, 12);
        ccl::fire!(e.on_definition_request, app, e, &mut pos);
    });
    pump_until(&mut app, 20, "the linked file", |app| {
        app[ide]
            .active_path(app)
            .is_some_and(|p| p.ends_with("other.html"))
    });
    open(&mut app, ide, &index);
    app.set_focus(ed.id());

    // Emmet: an abbreviation is a completion; Tab expands it.
    if emmet {
        app[ed].set_caret(TextPos::new(10, 0), false);
        app.type_text("ul>li*2");
        pump_until(&mut app, 30, "the Emmet abbreviation", |app| {
            app[ed].completion_labels().iter().any(|l| l == "ul>li*2")
        });
        let at = app[ed]
            .completion_labels()
            .iter()
            .position(|l| l == "ul>li*2")
            .unwrap();
        for _ in 0..at {
            app.key_down(VirtualKey::DOWN, ShiftState::empty());
        }
        app.key_down(VirtualKey::TAB, ShiftState::empty());
        let text = app[ed].text();
        assert!(
            text.contains("<ul>") && text.matches("<li></li>").count() == 2,
            "{text}"
        );
        // `!` and Tab: the page's boilerplate.
        let blank = dir.join("blank.html");
        std::fs::write(&blank, "").unwrap();
        let bed = open(&mut app, ide, &blank);
        app.set_focus(bed.id());
        app.type_text("!");
        pump_until(&mut app, 30, "the ! abbreviation", |app| {
            app[bed].completion_labels().iter().any(|l| l == "!")
        });
        let at = app[bed]
            .completion_labels()
            .iter()
            .position(|l| l == "!")
            .unwrap();
        for _ in 0..at {
            app.key_down(VirtualKey::DOWN, ShiftState::empty());
        }
        app.key_down(VirtualKey::TAB, ShiftState::empty());
        assert!(
            app[bed].text().starts_with("<!DOCTYPE html>") && app[bed].text().contains("<body>"),
            "{}",
            app[bed].text()
        );
        open(&mut app, ide, &index);
        app.set_focus(ed.id());
    }

    // Shift+Alt+F formats with the server's settings: the body's elements
    // are indented.
    let before = app[ed].text();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::FormatDocument));
    pump_until(&mut app, 30, "formatting", |app| app[ed].text() != before);
    let sect = line_of(&app, ed, "<sectxion></sectxion>").expect("still there");
    assert!(
        app[ed].line_text(sect).starts_with("  "),
        "{}",
        app[ed].text()
    );

    // Ctrl+/ comments the line out as HTML.
    app[ed].set_caret(TextPos::new(sect, 0), false);
    app.with_taken_as::<CodeEdit, _>(ed, |app, e| {
        e.run_action(app, &ccl::extra::EditorAction::ToggleComment)
    });
    assert_eq!(
        app[ed].line_text(sect).trim(),
        "<!-- <sectxion></sectxion> -->"
    );

    // A style sheet's colors get swatches.
    let ced = open(&mut app, ide, &css);
    // Its server's trigger characters: `:` asks for property values.
    pump_until(&mut app, 30, "the CSS trigger characters", |app| {
        app[ced].completion_triggers().contains(&':')
    });
    pump_until(&mut app, 30, "the color swatch", |app| {
        app[ced]
            .decorations("lsp-colors")
            .is_some_and(|d| d.ghost.len() == 1 && d.ghost[0].color == Some(Color::Rgb(255, 0, 0)))
    });

    let _ = std::fs::remove_dir_all(&dir);
}
