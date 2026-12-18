//! EditorConfig in the real IDE, headless: the `.editorconfig` files above a file set its indentation,
//! line ends, encoding, the tidying on save and the ruler when it opens and when they change; the
//! status bar says so and a click opens the governing file; what the user chose for a file wins, and
//! `editor.editorconfig` = `false` turns it all off.

use std::path::{Path, PathBuf};

use ccl::extra::{CodeEdit, TextPos};
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::{self, ExtCommand};
use final_forge::designer::ide::{Ide, IdeCommand};
use final_forge::designer::textfile::Eol;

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

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ccl_ide_ec_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    dir
}

fn open(app: &mut App, ide: Handle<Ide>, path: &Path) -> usize {
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, path, None))
            .unwrap(),
        "{path:?}"
    );
    app.pump(2);
    app[ide].doc_index(path).expect("the tab")
}

fn save(app: &mut App, ide: Handle<Ide>) {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Save));
    app.pump(2);
}

fn editor_of(app: &App, ide: Handle<Ide>, i: usize) -> Handle<CodeEdit> {
    app[ide].docs[i].editor
}

fn type_at(app: &mut App, ide: Handle<Ide>, i: usize, at: TextPos, text: &str) {
    let editor = editor_of(app, ide, i);
    app.with_taken_as::<CodeEdit, _>(editor, |app, e| {
        e.set_caret(at, false);
        e.insert_text(app, text);
    });
}

fn status_item(app: &App, ide: Handle<Ide>, id: &str) -> (String, String) {
    let i = app[ide]
        .status_item_index(id)
        .unwrap_or_else(|| panic!("no status item {id}"));
    let bar = &app[app[ide].status.unwrap()];
    (bar.panel_text(i).to_string(), bar.panel_tip(i).to_string())
}

fn write_config(dir: &Path, text: &str) {
    std::fs::write(dir.join(".editorconfig"), text).unwrap();
}

#[test]
fn tabs_and_sizes_from_the_file_override_what_the_text_looks_like() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = folder("indent");
    write_config(
        &dir,
        "root = true\n[*.rs]\nindent_style = tab\ntab_width = 8\n[*.toml]\nindent_style = space\nindent_size = 3\n",
    );
    // The text is indented with four spaces: EditorConfig still wins.
    let rs = dir.join("src/a.rs");
    std::fs::write(&rs, "fn f() {\n    let x = 1;\n}\n").unwrap();
    let toml = dir.join("t.toml");
    std::fs::write(&toml, "[a]\n    b = 1\n").unwrap();
    let i = open(&mut app, ide, &rs);
    let e = editor_of(&app, ide, i);
    assert!(!app[e].insert_spaces(), "tabs");
    assert_eq!(app[e].tab_width(), 8);
    // The Tab key writes a tab.
    app[e].set_caret(TextPos::new(0, 0), false);
    app.set_focus(e.id());
    app.key_down(VirtualKey::TAB, ShiftState::default());
    assert!(
        app[e].line_text(0).starts_with('\t'),
        "{:?}",
        app[e].line_text(0)
    );
    let j = open(&mut app, ide, &toml);
    let e2 = editor_of(&app, ide, j);
    assert!(app[e2].insert_spaces());
    assert_eq!(app[e2].tab_width(), 3);
    let (text, tip) = status_item(&app, ide, "files.editorconfig");
    assert_eq!(text, "EditorConfig");
    assert!(tip.starts_with("EditorConfig: 3 spaces"), "{tip}");
    assert!(tip.contains(".editorconfig"), "{tip}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn no_editorconfig_changes_nothing() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = folder("none");
    let rs = dir.join("src/a.rs");
    std::fs::write(&rs, "fn f() {\n  x();\n}\n").unwrap();
    let i = open(&mut app, ide, &rs);
    let e = editor_of(&app, ide, i);
    // Detected: two spaces.
    assert!(app[e].insert_spaces());
    assert_eq!(app[e].tab_width(), 2);
    assert_eq!(status_item(&app, ide, "files.editorconfig").0, "");
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand("Files.OpenEditorConfig")))
    });
    // Nothing governs it: the file stays in front.
    assert_eq!(app[ide].docs.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn line_ends_and_charset_are_written_on_save() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = folder("eol");
    write_config(
        &dir,
        "root = true\n[*.rs]\nend_of_line = crlf\n[*.txt]\ncharset = utf-8-bom\n[*.md]\ncharset = utf-16le\nend_of_line = lf\n",
    );
    let rs = dir.join("src/a.rs");
    std::fs::write(&rs, "a\nb\n").unwrap();
    let i = open(&mut app, ide, &rs);
    assert_eq!(app[ide].docs[i].format.eol, Eol::CrLf);
    assert_eq!(status_item(&app, ide, "files.eol").0, "CRLF");
    type_at(&mut app, ide, i, TextPos::new(0, 1), "!");
    save(&mut app, ide);
    assert_eq!(std::fs::read(&rs).unwrap(), b"a!\r\nb\r\n");

    let txt = dir.join("n.txt");
    std::fs::write(&txt, "caf\u{e9}\n").unwrap();
    let j = open(&mut app, ide, &txt);
    assert_eq!(status_item(&app, ide, "files.encoding").0, "UTF-8 with BOM");
    type_at(&mut app, ide, j, TextPos::new(0, 0), "x");
    save(&mut app, ide);
    assert_eq!(
        std::fs::read(&txt).unwrap(),
        "\u{feff}xcaf\u{e9}\n".as_bytes()
    );

    let md = dir.join("r.md");
    // UTF-16LE without a byte order mark, as the file declares.
    let raw: Vec<u8> = "hi\n".encode_utf16().flat_map(u16::to_le_bytes).collect();
    std::fs::write(&md, raw).unwrap();
    let k = open(&mut app, ide, &md);
    type_at(&mut app, ide, k, TextPos::new(0, 2), "!");
    save(&mut app, ide);
    let mut want = vec![0xFF, 0xFE];
    for u in "hi!\n".encode_utf16() {
        want.extend_from_slice(&u.to_le_bytes());
    }
    assert_eq!(std::fs::read(&md).unwrap(), want);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn latin1_declared_files_are_read_as_latin1_and_saved_the_same() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = folder("latin1");
    write_config(&dir, "root = true\n[*]\ncharset = latin1\n");
    let f = dir.join("old.txt");
    // Valid UTF-8 bytes, but the file is declared latin1.
    std::fs::write(&f, b"caf\xC3\xA9\n").unwrap();
    let i = open(&mut app, ide, &f);
    assert_eq!(app[editor_of(&app, ide, i)].text(), "caf\u{c3}\u{a9}\n");
    type_at(&mut app, ide, i, TextPos::new(0, 0), "x");
    save(&mut app, ide);
    assert_eq!(std::fs::read(&f).unwrap(), b"xcaf\xC3\xA9\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn trim_and_final_newline_are_one_undo_step_and_respect_read_only() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = folder("tidy");
    write_config(
        &dir,
        "root = true\n[*.rs]\ntrim_trailing_whitespace = true\ninsert_final_newline = true\n[*.txt]\ntrim_trailing_whitespace = true\ninsert_final_newline = false\n",
    );
    let rs = dir.join("src/a.rs");
    std::fs::write(&rs, "a  \nb\t\nc   ").unwrap();
    let i = open(&mut app, ide, &rs);
    let e = editor_of(&app, ide, i);
    type_at(&mut app, ide, i, TextPos::new(0, 0), "x");
    save(&mut app, ide);
    assert_eq!(std::fs::read(&rs).unwrap(), b"xa\nb\nc\n");
    assert_eq!(app[e].text(), "xa\nb\nc\n");
    // One undo brings back the blanks and the missing line break at once.
    app.with_taken_as::<CodeEdit, _>(e, |app, ed| ed.undo(app));
    assert_eq!(app[e].text(), "xa  \nb\t\nc   ");

    // `insert_final_newline = false` removes the last line break.
    let txt = dir.join("n.txt");
    std::fs::write(&txt, "p  \nq\n\n").unwrap();
    let j = open(&mut app, ide, &txt);
    type_at(&mut app, ide, j, TextPos::new(1, 1), "!");
    save(&mut app, ide);
    assert_eq!(std::fs::read(&txt).unwrap(), b"p\nq!");

    // A read-only editor is not tidied.
    let ro = dir.join("src/ro.rs");
    std::fs::write(&ro, "z  \n").unwrap();
    let k = open(&mut app, ide, &ro);
    let ek = editor_of(&app, ide, k);
    app[ek].set_modified(true);
    app[ek].set_read_only(true);
    save(&mut app, ide);
    assert_eq!(std::fs::read(&ro).unwrap(), b"z  \n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_ruler_follows_max_line_length() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = folder("ruler");
    write_config(
        &dir,
        "root = true\n[*.rs]\nmax_line_length = 72\n[*.txt]\nmax_line_length = off\n",
    );
    let rs = dir.join("src/a.rs");
    std::fs::write(&rs, "x\n").unwrap();
    let txt = dir.join("a.txt");
    std::fs::write(&txt, "x\n").unwrap();
    let plain = dir.join("b.md");
    std::fs::write(&plain, "x\n").unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(app, "editor.rulers", "100")
    });
    let i = open(&mut app, ide, &rs);
    assert_eq!(app[editor_of(&app, ide, i)].rulers(), &[72]);
    let j = open(&mut app, ide, &txt);
    assert!(
        app[editor_of(&app, ide, j)].rulers().is_empty(),
        "off: no ruler at all"
    );
    let k = open(&mut app, ide, &plain);
    assert_eq!(
        app[editor_of(&app, ide, k)].rulers(),
        &[100],
        "the options' ruler"
    );
    // Options reapplied: the file keeps its own.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(app, "editor.rulers", "90")
    });
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand("Editor.Minimap")))
    });
    assert_eq!(app[editor_of(&app, ide, i)].rulers(), &[72]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_nearest_file_wins_and_a_root_stops_the_search() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = folder("near");
    // A folder with a unicode name and a space, as users have.
    let sub = dir.join("src").join("módulo uno");
    std::fs::create_dir_all(&sub).unwrap();
    write_config(
        &dir,
        "root = true\n[*]\nindent_style = space\nindent_size = 8\n",
    );
    std::fs::write(
        dir.join("src").join(".editorconfig"),
        "[*.rs]\nindent_size = 5\n",
    )
    .unwrap();
    std::fs::write(
        sub.join(".editorconfig"),
        "root = true\n[*.rs]\nindent_size = 6\n",
    )
    .unwrap();
    let a = dir.join("src/a.rs");
    let b = sub.join("b.rs");
    for p in [&a, &b] {
        std::fs::write(p, "fn f() {}\n").unwrap();
    }
    let i = open(&mut app, ide, &a);
    assert_eq!(app[editor_of(&app, ide, i)].tab_width(), 5);
    let j = open(&mut app, ide, &b);
    assert_eq!(app[editor_of(&app, ide, j)].tab_width(), 6);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_explicit_choice_for_the_file_wins_over_the_properties() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = folder("user");
    write_config(
        &dir,
        "root = true\n[*]\nend_of_line = crlf\nindent_style = space\nindent_size = 4\n",
    );
    let f = dir.join("src/a.rs");
    std::fs::write(&f, "a\n").unwrap();
    let i = open(&mut app, ide, &f);
    // The user picks LF and tabs in the status bar's menus.
    app.with_taken_as::<Ide, _>(ide, |app, ide| {
        features::files::set_eol(ide, app, i, Eol::Lf);
        features::files::set_indent(
            ide,
            app,
            i,
            final_forge::designer::textfile::Indent {
                tabs: true,
                size: 2,
            },
        );
    });
    // An .editorconfig change does not take it back.
    std::thread::sleep(std::time::Duration::from_millis(30));
    write_config(
        &dir,
        "root = true\n[*]\nend_of_line = cr\nindent_size = 7\n",
    );
    app.with_taken_as::<Ide, _>(ide, |app, ide| ide.ec_recheck(app, i));
    assert_eq!(app[ide].docs[i].format.eol, Eol::Lf);
    assert!(!app[editor_of(&app, ide, i)].insert_spaces());
    save(&mut app, ide);
    assert_eq!(std::fs::read(&f).unwrap(), b"a\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_changed_editorconfig_applies_to_open_files() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = folder("watch");
    write_config(&dir, "root = true\n[*.rs]\nindent_size = 2\n");
    let f = dir.join("src/a.rs");
    std::fs::write(&f, "fn f() {}\n").unwrap();
    let i = open(&mut app, ide, &f);
    assert_eq!(app[editor_of(&app, ide, i)].tab_width(), 2);
    // Changed behind the IDE's back: noticed when the file is looked at again.
    std::thread::sleep(std::time::Duration::from_millis(30));
    write_config(
        &dir,
        "root = true\n[*.rs]\nindent_size = 6\nend_of_line = crlf\n",
    );
    app.with_taken_as::<Ide, _>(ide, |app, ide| ide.ec_recheck(app, i));
    assert_eq!(app[editor_of(&app, ide, i)].tab_width(), 6);
    assert_eq!(app[ide].docs[i].format.eol, Eol::CrLf);
    // Saved in the IDE: every open file takes it at once.
    let cfg = dir.join(".editorconfig");
    let c = open(&mut app, ide, &cfg);
    app.with_taken_as::<CodeEdit, _>(editor_of(&app, ide, c), |app, e| {
        e.select_all();
        e.insert_text(app, "root = true\n[*.rs]\nindent_size = 9\n");
    });
    save(&mut app, ide);
    assert_eq!(app[editor_of(&app, ide, i)].tab_width(), 9);
    assert_eq!(app[ide].docs[i].format.eol, Eol::Lf);
    // The status bar's click opens the governing file.
    app.with_taken_as::<Ide, _>(ide, |app, ide| {
        ide.execute(app, IdeCommand::Ext(ExtCommand("Files.OpenEditorConfig")))
    });
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_click_opens_the_governing_editorconfig() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = folder("click");
    write_config(
        &dir,
        "root = true\n[*.rs]\nindent_size = 4\nend_of_line = lf\ncharset = utf-8\n",
    );
    let f = dir.join("src/a.rs");
    std::fs::write(&f, "x\n").unwrap();
    open(&mut app, ide, &f);
    let (text, tip) = status_item(&app, ide, "files.editorconfig");
    assert_eq!(text, "EditorConfig");
    assert!(
        tip.starts_with("EditorConfig: indent 4, LF, utf-8"),
        "{tip}"
    );
    app.with_taken_as::<Ide, _>(ide, |app, ide| {
        ide.execute(app, IdeCommand::Ext(ExtCommand("Files.OpenEditorConfig")))
    });
    app.pump(2);
    let cfg = dir.join(".editorconfig");
    let at = app[ide].doc_index(&cfg).expect(".editorconfig opened");
    assert_eq!(app[ide].active_doc(&app), Some(at));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_setting_turns_everything_off_and_back_on() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = folder("off");
    write_config(
        &dir,
        "root = true\n[*.rs]\nindent_style = tab\ntab_width = 8\nend_of_line = crlf\ntrim_trailing_whitespace = true\n",
    );
    let f = dir.join("src/a.rs");
    std::fs::write(&f, "fn f() {\n  x();  \n}\n").unwrap();
    let i = open(&mut app, ide, &f);
    assert_eq!(app[editor_of(&app, ide, i)].tab_width(), 8);
    app.with_taken_as::<Ide, _>(ide, |app, ide| {
        ide.set_feature_setting(app, "editor.editorconfig", "false")
    });
    // Back to what the text says and the options' defaults.
    let e = editor_of(&app, ide, i);
    assert!(app[e].insert_spaces());
    assert_eq!(app[e].tab_width(), 2);
    assert_eq!(app[ide].docs[i].format.eol, Eol::Lf);
    assert_eq!(status_item(&app, ide, "files.editorconfig").0, "");
    type_at(&mut app, ide, i, TextPos::new(0, 0), "x");
    save(&mut app, ide);
    assert_eq!(std::fs::read(&f).unwrap(), b"xfn f() {\n  x();  \n}\n");
    // A file opened while it is off ignores the file too.
    let g = dir.join("src/b.rs");
    std::fs::write(&g, "y\n").unwrap();
    let j = open(&mut app, ide, &g);
    assert_eq!(app[ide].docs[j].format.eol, Eol::Lf);
    app.with_taken_as::<Ide, _>(ide, |app, ide| {
        ide.set_feature_setting(app, "editor.editorconfig", "")
    });
    assert_eq!(app[ide].docs[j].format.eol, Eol::CrLf);
    assert_eq!(app[editor_of(&app, ide, i)].tab_width(), 8);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_broken_editorconfig_does_not_break_opening() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = folder("broken");
    // A byte order mark, CRLF, junk lines, an invalid header, bad values.
    std::fs::write(
        dir.join(".editorconfig"),
        b"\xEF\xBB\xBFroot = true\r\njunk\r\n[*.rs\r\nindent_size = 9\r\n[*.rs]\r\nindent_size = lots\r\nend_of_line = lf\r\n",
    )
    .unwrap();
    let f = dir.join("src/a.rs");
    std::fs::write(&f, "a\n").unwrap();
    let i = open(&mut app, ide, &f);
    // `lots` is no size and the broken header's pair went nowhere: the IDE's default stays.
    assert_eq!(app[editor_of(&app, ide, i)].tab_width(), 4);
    assert_eq!(app[ide].docs[i].format.eol, Eol::Lf);
    let _ = std::fs::remove_dir_all(&dir);
}
