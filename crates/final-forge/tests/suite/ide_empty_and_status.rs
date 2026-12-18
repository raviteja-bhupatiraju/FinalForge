//! Empty states of the panes (one helper: a glyph, one sentence, one primary button) and the
//! status bar's problems counter, stable panel ids and working dot.

use ccl::emptystate::EmptyState;
use ccl::graphics::TextMetrics;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::codegen::BuildMessage;
use final_forge::designer::ide::empty_state::{empty_state, set_empty_state};
use final_forge::designer::ide::{Ide, IdeCommand};

struct Px;
impl TextMetrics for Px {
    fn text_extent(&self, text: &str, _font: &Font) -> Size {
        Size::new(text.chars().count() as i32 * 8, 16)
    }
}

fn ide() -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

#[test]
fn the_empty_state_has_a_sentence_and_an_accessible_button() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let me = ide.id();
    let e = empty_state(&mut app, me, me, "circle-check", "No problems", None);
    assert_eq!(app[e].text(), "No problems");
    assert!(!app[e].has_button(), "no action, no button");
    assert!(app[e].title().is_empty(), "one sentence, no title");
    let e = empty_state(
        &mut app,
        me,
        me,
        "git-branch",
        "No repository",
        Some(("Initialize", IdeCommand::New)),
    );
    assert!(app[e].has_button());
    assert_eq!(app[e].button_caption(), "Initialize");
    // Reachable by Tab (it has a button) and by a screen reader (the sentence is its name).
    assert!(app[e].ctl.tab_stop && app[e].can_focus());
    // Its layout puts the glyph, the sentence and the button in the control, button last.
    app[e].ctl.set_bounds(0, 0, 280, 200);
    let l = app[e].layout(&Px, &Font::default());
    let b = l.button.expect("the button");
    assert!(
        !l.icon.is_empty()
            && !l.text.is_empty()
            && l.icon.bottom <= l.text[0].0.top
            && l.text.last().unwrap().0.bottom <= b.top,
        "{l:?}"
    );
    assert!(b.left >= 0 && b.right <= 280 && b.bottom <= 200);
    // The sentence and the button change in place.
    set_empty_state(&mut app, e, "Looking for the repository...", None);
    assert_eq!(
        (app[e].text(), app[e].has_button()),
        ("Looking for the repository...", false)
    );
}

#[test]
fn the_panes_use_it_where_they_had_a_plain_hint() {
    final_forge::register_languages();
    let (app, ide) = ide();
    // No form open, nothing open: the Structure pane and the editor area say what to do.
    let st: Handle<EmptyState> = app[ide].empty_structure.unwrap();
    assert!(app[st].text().contains("No form is open") && app[st].button_caption() == "New Form");
    let ed: Handle<EmptyState> = app[ide].empty_editor.unwrap();
    assert!(
        app[ed].text().contains("Nothing is open") && app[ed].button_caption() == "Open Project"
    );
}

#[test]
fn the_status_bar_counts_the_problems_at_its_left_and_the_panels_have_ids() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let status = app[ide].status.unwrap();
    // The panels are found by name.
    for (id, i) in [
        ("position", 0),
        ("language", 1),
        ("modified", 2),
        ("message", 3),
    ] {
        assert_eq!(app[status].panel_by_id(id), Some(i), "{id}");
    }
    assert!(
        app[status].panel_by_id("files.indent").is_some()
            || app[status].panel_by_id("remote.remote").is_some()
    );
    // The counter follows the Problems model (not its filters).
    let dir = std::env::temp_dir().join(format!("ccl-status-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("main.rs");
    std::fs::write(&f, "fn main() {\n    let a = x;\n}\n").unwrap();
    app[ide].build_messages.push(Some(BuildMessage {
        level: "error[E0425]".into(),
        text: "cannot find value `x`".into(),
        file: Some(f.clone()),
        line: 2,
        column: 13,
        detail: String::new(),
    }));
    app[ide].build_messages.push(Some(BuildMessage {
        level: "warning".into(),
        text: "unused variable: `a`".into(),
        file: Some(f.clone()),
        line: 2,
        column: 9,
        detail: String::new(),
    }));
    app.idle();
    assert_eq!(app[status].problems(), Some((1, 1)));
    assert_eq!(app[status].problems_text(), "1 error, 1 warning");
    app[status].ctl.set_bounds(0, 0, 1200, 23);
    app[status].measure_panels(&Px, &Font::default());
    let lead = app[status].lead_width();
    assert!(lead > 0 && app[status].panel_rects()[0].left == lead);
    // None: the counter stays, at zero.
    app[ide].build_messages.clear();
    app.idle();
    assert_eq!(app[status].problems(), Some((0, 0)));
    let _ = std::fs::remove_file(&f);
}

#[test]
fn a_language_server_that_is_working_pulses_and_one_that_is_ready_does_not() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let status = app[ide].status.unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_lsp_status(app, "rust-analyzer: indexing (4/120)")
    });
    let p = app[ide].lsp_status_panel();
    assert!(app[status].panels().get(p).unwrap().pulse);
    assert!(app[status].panels().get(p).unwrap().clickable);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_lsp_status(app, "rust-analyzer: ready"));
    assert!(!app[status].panels().get(p).unwrap().pulse);
    assert!(!app[status].pulsing(), "idle: no timer");
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_lsp_status(app, "rust-analyzer: crashed")
    });
    assert!(
        !app[status].panels().get(p).unwrap().pulse,
        "a failure is red and still"
    );
}

#[test]
fn a_debug_session_tints_the_bar_and_the_text_stays() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let status = app[ide].status.unwrap();
    assert_eq!(app[status].tint(), None);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_status_item(app, "debug", "Debug: running")
    });
    assert!(app[status].tint().is_some());
    let d = app[ide].status_item_index("debug").unwrap();
    assert_eq!(app[status].panel_text(d), "Debug: running");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_status_item(app, "debug", ""));
    assert_eq!(app[status].tint(), None);
}
