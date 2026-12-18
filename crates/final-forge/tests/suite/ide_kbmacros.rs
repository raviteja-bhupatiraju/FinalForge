//! Keyboard macros (`features/kbmacros.rs`, `ccl::extra::code_macros`): recording typing, movement
//! and editing actions from the real key routes, replay at a new caret and in another editor, one
//! undo step per replay, Unicode, multiline text and paste payloads, the limits, read-only targets,
//! unsupported actions, project switch, closed editors, no recursion and saved macros.

use std::path::PathBuf;

use ccl::extra::code_macros::{self as rec, MacroEvent, MacroProblem};
use ccl::extra::{CodeEdit, TextPos};
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::kbmacros::{self, KeyboardMacrosFeature};
use final_forge::designer::ide::features::{self};
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand};

fn folder(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rs_kbmacros_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// An IDE with `files` opened as tabs (the last one active), no project.
fn setup(name: &str, files: &[(&str, &str)]) -> (App, Handle<Ide>, PathBuf, Vec<Handle<CodeEdit>>) {
    final_forge::register_languages();
    features::set_extra_features(None);
    rec::cancel_recording();
    let dir = folder(name);
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    let mut eds = Vec::new();
    for (f, text) in files {
        let p = dir.join(f);
        std::fs::write(&p, text).unwrap();
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &p, None));
        eds.push(app[ide].active_editor(&app).unwrap());
    }
    let e = *eds.last().unwrap();
    app.set_focus(e.id());
    (app, ide, dir, eds)
}

fn exec(app: &mut App, ide: Handle<Ide>, cmd: &'static str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(cmd)))
    });
}

fn poll(app: &mut App, ide: Handle<Ide>) {
    features::with_feature::<KeyboardMacrosFeature, _>(app, ide.id(), |f, ide, app| {
        f.poll(ide, app)
    });
}

fn feature(app: &App, ide: Handle<Ide>) -> &KeyboardMacrosFeature {
    app[ide].feature::<KeyboardMacrosFeature>().unwrap()
}

fn msg(app: &App, ide: Handle<Ide>) -> String {
    app[ide].last_message.clone()
}

fn ctrl() -> ShiftState {
    ShiftState::of(&[ShiftKey::Ctrl])
}

fn undo(app: &mut App, e: Handle<CodeEdit>) {
    app.with_taken_as::<CodeEdit, _>(e, |app, ed| ed.undo(app));
}

fn redo(app: &mut App, e: Handle<CodeEdit>) {
    app.with_taken_as::<CodeEdit, _>(e, |app, ed| ed.redo(app));
}

#[test]
fn typing_movement_and_actions_are_recorded_and_replayed_at_a_new_caret() {
    let (mut app, ide, _dir, eds) = setup("basic", &[("a.txt", "one\ntwo\nthree\nfour\n")]);
    let e = eds[0];
    app[e].set_caret(TextPos::new(0, 0), false);
    exec(&mut app, ide, kbmacros::START);
    assert!(feature(&app, ide).recording());
    app.type_text("# ");
    app.key_down(VirtualKey::DOWN, ShiftState::empty());
    app.key_down(VirtualKey::HOME, ShiftState::empty());
    assert_eq!(rec::recording_len(), Some(4));
    poll(&mut app, ide);
    exec(&mut app, ide, kbmacros::STOP);
    assert!(!feature(&app, ide).recording());
    assert!(msg(&app, ide).contains("4 events"), "{}", msg(&app, ide));
    assert_eq!(app[e].text(), "# one\ntwo\nthree\nfour\n");
    assert_eq!(app[e].caret(), TextPos::new(1, 0));
    // Replay: at the new caret.
    exec(&mut app, ide, kbmacros::PLAY);
    assert_eq!(app[e].text(), "# one\n# two\nthree\nfour\n");
    assert_eq!(app[e].caret(), TextPos::new(2, 0));
    // N times (a status shows how many).
    feature(&app, ide);
    features::with_feature::<KeyboardMacrosFeature, _>(&mut app, ide.id(), |f, ide, app| {
        f.play(ide, app, 2)
    });
    assert_eq!(app[e].text(), "# one\n# two\n# three\n# four\n");
    assert!(msg(&app, ide).contains("2 times"), "{}", msg(&app, ide));
}

#[test]
fn a_mapped_key_is_recorded_once_as_its_action_and_the_menu_agrees() {
    let (mut app, ide, _dir, eds) = setup("mapped", &[("a.txt", "a\nb\nc\nd\n")]);
    let e = eds[0];
    app[e].set_caret(TextPos::new(0, 0), false);
    exec(&mut app, ide, kbmacros::START);
    // The editor's key for Delete Line (whatever the profile): the key is not recorded as well.
    let key = app[e]
        .key_map()
        .key_of(&ccl::extra::EditorAction::DeleteLines)
        .expect("Delete Line has a key");
    app.key_down(key.key.unwrap(), key.shift);
    if let Some((k, s)) = key.then {
        app.key_down(k, s);
    }
    assert_eq!(app[e].text(), "b\nc\nd\n");
    assert_eq!(rec::recording_len(), Some(1));
    // The Edit menu's Select All and the key give the same event.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::SelectAll));
    app.key_down(VirtualKey::from_char('A'), ctrl());
    assert_eq!(rec::recording_len(), Some(3));
    exec(&mut app, ide, kbmacros::STOP);
    let last = feature(&app, ide).last_macro().to_vec();
    assert_eq!(last.len(), 3);
    assert_eq!(last[1], last[2]);
    assert!(matches!(&last[0], MacroEvent::Action(a) if a.name() == "DeleteLines"));
}

#[test]
fn unicode_multiline_and_a_paste_payload_replay_unchanged() {
    let (mut app, ide, _dir, eds) = setup("payload", &[("a.txt", "x\ny\n")]);
    let e = eds[0];
    app[e].set_caret(TextPos::new(0, 0), false);
    app.set_clipboard_text("P1\nP2");
    exec(&mut app, ide, kbmacros::START);
    app.type_text("é你😀");
    app.key_down(VirtualKey::RETURN, ShiftState::empty());
    app.key_down(VirtualKey::from_char('V'), ctrl());
    exec(&mut app, ide, kbmacros::STOP);
    assert_eq!(app[e].text(), "é你😀\nP1\nP2x\ny\n");
    // The clipboard changed since: replay still pastes what was recorded.
    app.set_clipboard_text("OTHER");
    app[e].set_caret(TextPos::new(3, 0), false);
    exec(&mut app, ide, kbmacros::PLAY);
    assert_eq!(app[e].text(), "é你😀\nP1\nP2x\né你😀\nP1\nP2y\n");
    assert_eq!(app.clipboard_text(), "OTHER");
}

#[test]
fn a_macro_recorded_in_one_tab_replays_in_another() {
    let (mut app, ide, _dir, eds) = setup("tabs", &[("a.txt", "alpha\n"), ("b.txt", "beta\n")]);
    let (a, b) = (eds[0], eds[1]);
    // The second tab is active: record there, replay in the first.
    app[b].set_caret(TextPos::new(0, 4), false);
    exec(&mut app, ide, kbmacros::START);
    app.type_text("!!");
    exec(&mut app, ide, kbmacros::STOP);
    assert_eq!(app[b].text(), "beta!!\n");
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        let doc = i.docs.iter().position(|d| d.editor == a).unwrap();
        let page = i.docs[doc].page;
        app.with_taken_as::<ccl::comctrls::PageControl, _>(
            i.active_group(app).unwrap(),
            |app, pc| pc.select_page(app, Some(page.id())),
        );
        i.editor_page_changed(app);
    });
    assert_eq!(app[ide].active_editor(&app), Some(a));
    app[a].set_caret(TextPos::new(0, 5), false);
    exec(&mut app, ide, kbmacros::PLAY);
    assert_eq!(app[a].text(), "alpha!!\n");
    assert_eq!(app[b].text(), "beta!!\n", "the source tab is untouched");
}

#[test]
fn a_replay_is_one_undo_step_and_keeps_the_earlier_history() {
    let (mut app, ide, _dir, eds) = setup("undo", &[("a.txt", "")]);
    let e = eds[0];
    exec(&mut app, ide, kbmacros::START);
    app.type_text("ab");
    app.key_down(VirtualKey::RETURN, ShiftState::empty());
    exec(&mut app, ide, kbmacros::STOP);
    assert_eq!(app[e].text(), "ab\n");
    features::with_feature::<KeyboardMacrosFeature, _>(&mut app, ide.id(), |f, ide, app| {
        f.play(ide, app, 3)
    });
    assert_eq!(app[e].text(), "ab\nab\nab\nab\n");
    undo(&mut app, e);
    assert_eq!(app[e].text(), "ab\n", "three repeats are one step");
    redo(&mut app, e);
    assert_eq!(app[e].text(), "ab\nab\nab\nab\n");
    // The recording's own typing and Enter are two steps of their own history.
    undo(&mut app, e);
    undo(&mut app, e);
    assert_eq!(app[e].text(), "ab");
    undo(&mut app, e);
    assert_eq!(app[e].text(), "", "the history before the replay is intact");
    redo(&mut app, e);
    redo(&mut app, e);
    redo(&mut app, e);
    assert_eq!(app[e].text(), "ab\nab\nab\nab\n");
}

#[test]
fn an_empty_recording_keeps_the_last_macro() {
    let (mut app, ide, _dir, eds) = setup("empty", &[("a.txt", "")]);
    let e = eds[0];
    exec(&mut app, ide, kbmacros::PLAY);
    assert!(
        msg(&app, ide).contains("No macro to replay"),
        "{}",
        msg(&app, ide)
    );
    exec(&mut app, ide, kbmacros::START);
    app.type_text("q");
    exec(&mut app, ide, kbmacros::STOP);
    exec(&mut app, ide, kbmacros::START);
    exec(&mut app, ide, kbmacros::STOP);
    assert!(
        msg(&app, ide).contains("Nothing was recorded"),
        "{}",
        msg(&app, ide)
    );
    assert_eq!(feature(&app, ide).last_macro().len(), 1);
    exec(&mut app, ide, kbmacros::PLAY);
    assert_eq!(app[e].text(), "qq");
    exec(&mut app, ide, kbmacros::STOP);
    assert!(
        msg(&app, ide).contains("No macro is being recorded"),
        "{}",
        msg(&app, ide)
    );
    exec(&mut app, ide, kbmacros::CLEAR);
    assert!(feature(&app, ide).last_macro().is_empty());
}

#[test]
fn actions_a_macro_cannot_replay_end_the_recording_with_a_message() {
    let (mut app, ide, _dir, eds) = setup("unsupported", &[("a.txt", "abc")]);
    let e = eds[0];
    exec(&mut app, ide, kbmacros::START);
    app.type_text("x");
    app.key_down(VirtualKey::from_char('Z'), ctrl());
    assert!(matches!(rec::recording_problem(), Some(MacroProblem::Unsupported(w)) if w == "Undo"));
    poll(&mut app, ide);
    assert!(!feature(&app, ide).recording());
    assert!(
        msg(&app, ide).contains("Undo cannot be part of a macro"),
        "{}",
        msg(&app, ide)
    );
    assert!(
        feature(&app, ide).last_macro().is_empty(),
        "nothing is kept"
    );
    // The same through the Edit menu.
    exec(&mut app, ide, kbmacros::START);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Undo));
    poll(&mut app, ide);
    assert!(!feature(&app, ide).recording());
    assert!(
        msg(&app, ide).contains("Undo cannot be part of a macro"),
        "{}",
        msg(&app, ide)
    );
    let _ = e;
}

#[test]
fn a_read_only_target_is_refused_before_anything_changes() {
    let (mut app, ide, _dir, eds) = setup("readonly", &[("a.txt", "keep\n")]);
    let e = eds[0];
    exec(&mut app, ide, kbmacros::START);
    app.type_text("z");
    exec(&mut app, ide, kbmacros::STOP);
    assert_eq!(app[e].text(), "zkeep\n");
    app[e].set_read_only(true);
    exec(&mut app, ide, kbmacros::PLAY);
    assert_eq!(app[e].text(), "zkeep\n");
    assert!(msg(&app, ide).contains("read-only"), "{}", msg(&app, ide));
    exec(&mut app, ide, kbmacros::START);
    assert!(!feature(&app, ide).recording());
    assert!(msg(&app, ide).contains("read-only"), "{}", msg(&app, ide));
    // A macro that only moves the caret plays in a read-only editor.
    app[e].set_read_only(false);
    app[e].set_caret(TextPos::new(0, 0), false);
    exec(&mut app, ide, kbmacros::START);
    app.key_down(VirtualKey::END, ShiftState::empty());
    exec(&mut app, ide, kbmacros::STOP);
    app[e].set_read_only(true);
    app[e].set_caret(TextPos::new(0, 0), false);
    exec(&mut app, ide, kbmacros::PLAY);
    assert_eq!(app[e].caret(), TextPos::new(0, 5));
}

#[test]
fn the_event_and_text_limits_end_the_recording_visibly() {
    let (mut app, ide, _dir, eds) = setup("limits", &[("a.txt", "")]);
    let e = eds[0];
    exec(&mut app, ide, kbmacros::START);
    app.type_text(&"a".repeat(rec::MAX_EVENTS));
    assert_eq!(rec::recording_len(), Some(rec::MAX_EVENTS));
    assert_eq!(rec::recording_problem(), None);
    app.type_text("b");
    assert_eq!(rec::recording_problem(), Some(MacroProblem::TooManyEvents));
    poll(&mut app, ide);
    assert!(!feature(&app, ide).recording());
    assert!(
        msg(&app, ide).contains("at most 2000 events"),
        "{}",
        msg(&app, ide)
    );
    assert!(feature(&app, ide).last_macro().is_empty());
    // Text: one huge paste.
    app[e].set_text("");
    app.set_clipboard_text(&"x".repeat(rec::MAX_BYTES + 1));
    exec(&mut app, ide, kbmacros::START);
    app.key_down(VirtualKey::from_char('V'), ctrl());
    assert_eq!(rec::recording_problem(), Some(MacroProblem::TooMuchText));
    exec(&mut app, ide, kbmacros::STOP);
    assert!(msg(&app, ide).contains("256 KB"), "{}", msg(&app, ide));
    // A replay too large is refused.
    exec(&mut app, ide, kbmacros::START);
    app.type_text("ab");
    exec(&mut app, ide, kbmacros::STOP);
    features::with_feature::<KeyboardMacrosFeature, _>(&mut app, ide.id(), |f, ide, app| {
        f.play(ide, app, kbmacros::MAX_TIMES + 1)
    });
    assert!(msg(&app, ide).contains("too much"), "{}", msg(&app, ide));
}

#[test]
fn a_project_switch_or_a_closed_editor_stops_the_recording_and_keeps_what_is_usable() {
    let (mut app, ide, _dir, eds) = setup("switch", &[("a.txt", "")]);
    let e = eds[0];
    exec(&mut app, ide, kbmacros::START);
    app.type_text("hi");
    let other = folder("switch_other");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(other.clone())));
    assert!(!feature(&app, ide).recording());
    assert_eq!(feature(&app, ide).last_macro().len(), 2);
    assert!(
        msg(&app, ide).contains("Macro recorded"),
        "{}",
        msg(&app, ide)
    );
    // The editor closes while recording.
    let p = _dir.join("a.txt");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &p, None));
    let e2 = app[ide].active_editor(&app).unwrap();
    let _ = (e, e2);
    exec(&mut app, ide, kbmacros::START);
    assert!(feature(&app, ide).recording());
    app.type_text("z");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::CloseTab));
    poll(&mut app, ide);
    assert!(!feature(&app, ide).recording());
    assert_eq!(feature(&app, ide).last_macro().len(), 1);
}

#[test]
fn replaying_does_not_record_itself() {
    let (mut app, ide, _dir, eds) = setup("recursion", &[("a.txt", "")]);
    let e = eds[0];
    exec(&mut app, ide, kbmacros::START);
    app.type_text("ab");
    exec(&mut app, ide, kbmacros::STOP);
    let events = feature(&app, ide).last_macro().to_vec();
    // Recording on, a replay straight into the recorded editor: its events are not recorded.
    assert!(rec::start_recording(e.id()));
    app.with_taken_as::<CodeEdit, _>(e, |app, ed| ed.play_macro(app, &events, 2))
        .unwrap()
        .unwrap();
    assert_eq!(rec::recording_len(), Some(0));
    assert_eq!(app[e].text(), "ababab");
    rec::cancel_recording();
    // And the feature refuses to replay while a recording is on.
    exec(&mut app, ide, kbmacros::START);
    exec(&mut app, ide, kbmacros::PLAY);
    assert!(
        msg(&app, ide).contains("Stop recording"),
        "{}",
        msg(&app, ide)
    );
    assert_eq!(app[e].text(), "ababab");
    exec(&mut app, ide, kbmacros::STOP);
}

#[test]
fn saved_macros_keep_unicode_and_payloads_and_obey_the_rules() {
    let (mut app, ide, _dir, eds) = setup("saved", &[("a.txt", "")]);
    let e = eds[0];
    app.set_clipboard_text("l1\nl2\\x");
    exec(&mut app, ide, kbmacros::START);
    app.type_text("é😀");
    app.key_down(VirtualKey::from_char('V'), ctrl());
    exec(&mut app, ide, kbmacros::STOP);
    let before = app[e].text();
    features::with_feature::<KeyboardMacrosFeature, _>(&mut app, ide.id(), |f, ide, app| {
        f.save_as(ide, app, "  header ");
        f.save_as(ide, app, "");
        assert!(ide.last_message.contains("1 to 40"));
        f.save_as(ide, app, "tab\there");
    });
    assert_eq!(kbmacros::saved_names(&app[ide]), ["header"]);
    // Clear, then replay the saved one.
    exec(&mut app, ide, kbmacros::CLEAR);
    app.set_clipboard_text("changed");
    features::with_feature::<KeyboardMacrosFeature, _>(&mut app, ide.id(), |f, ide, app| {
        f.play_saved(ide, app, "header", 1)
    });
    assert_eq!(app[e].text(), format!("{before}{before}"));
    assert_eq!(feature(&app, ide).last_macro().len(), 3);
    features::with_feature::<KeyboardMacrosFeature, _>(&mut app, ide.id(), |f, ide, app| {
        f.play_saved(ide, app, "nope", 1);
        assert!(ide.last_message.contains("no usable saved macro"));
        f.delete_saved(ide, app, "header");
    });
    assert!(kbmacros::saved_names(&app[ide]).is_empty());
    // A damaged value is not played.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(app, "macros.saved.bad", "Z nonsense")
    });
    features::with_feature::<KeyboardMacrosFeature, _>(&mut app, ide.id(), |f, ide, app| {
        f.play_saved(ide, app, "bad", 1);
        assert!(ide.last_message.contains("no usable saved macro"));
    });
}

#[test]
fn the_commands_are_in_the_palette_and_the_edit_submenu() {
    let (app, ide, _dir, _eds) = setup("commands", &[("a.txt", "")]);
    let _ = (&app, ide);
    for id in [
        kbmacros::START,
        kbmacros::STOP,
        kbmacros::PLAY,
        kbmacros::PLAY_TIMES,
        kbmacros::SAVE,
        kbmacros::PLAY_SAVED,
        kbmacros::DELETE_SAVED,
        kbmacros::CLEAR,
    ] {
        let spec = app[ide]
            .feature_command_specs()
            .into_iter()
            .find(|s| s.id == id)
            .unwrap_or_else(|| panic!("{id} is registered"));
        assert!(spec.key.is_empty(), "{id} takes no default key");
        assert!(
            spec.menu.is_empty() || spec.menu == "&Edit/Hotkey Macros",
            "{id}: {}",
            spec.menu
        );
    }
}

/// Runs the feature's idle ticks until the sliced replay is over.
fn idle_until_replayed(app: &mut App, ide: Handle<Ide>, max: usize) -> usize {
    for n in 0..max {
        features::with_feature::<KeyboardMacrosFeature, _>(app, ide.id(), |f, ide, app| {
            use final_forge::designer::ide::features::IdeFeature;
            f.idle(ide, app)
        });
        if !msg(app, ide).is_empty() && msg(app, ide).starts_with("Macro replay") {
            return n;
        }
    }
    max
}

#[test]
fn a_long_replay_runs_in_slices_as_one_undo_step_feata_29() {
    let (mut app, ide, _dir, eds) = setup("slices", &[("a.txt", "")]);
    let e = eds[0];
    exec(&mut app, ide, kbmacros::START);
    app.type_text("xyz");
    exec(&mut app, ide, kbmacros::STOP);
    assert_eq!(app[e].text(), "xyz");
    // 6,000 events: sliced.
    features::with_feature::<KeyboardMacrosFeature, _>(&mut app, ide.id(), |f, ide, app| {
        f.play(ide, app, 2_000)
    });
    assert_eq!(
        app[e].text(),
        "xyz",
        "nothing played before the first idle tick"
    );
    exec(&mut app, ide, kbmacros::CLEAR);
    assert!(
        msg(&app, ide).contains("being replayed"),
        "{}",
        msg(&app, ide)
    );
    let ticks = idle_until_replayed(&mut app, ide, 100);
    assert!(ticks > 1 && ticks < 100, "{ticks}");
    assert_eq!(app[e].text().len(), 6_003);
    undo(&mut app, e);
    assert_eq!(app[e].text(), "xyz", "one Undo takes the whole replay back");
}

#[test]
fn esc_stops_a_long_replay_feata_29() {
    let (mut app, ide, _dir, eds) = setup("esc", &[("a.txt", "")]);
    let e = eds[0];
    exec(&mut app, ide, kbmacros::START);
    app.type_text("xyz");
    exec(&mut app, ide, kbmacros::STOP);
    features::with_feature::<KeyboardMacrosFeature, _>(&mut app, ide.id(), |f, ide, app| {
        f.play(ide, app, 2_000)
    });
    features::with_feature::<KeyboardMacrosFeature, _>(&mut app, ide.id(), |f, ide, app| {
        use final_forge::designer::ide::features::IdeFeature;
        f.idle(ide, app)
    });
    app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
    idle_until_replayed(&mut app, ide, 100);
    assert!(msg(&app, ide).contains("stopped"), "{}", msg(&app, ide));
    let n = app[e].text().len();
    assert!(n > 3 && n < 6_003, "{n}");
    undo(&mut app, e);
    assert_eq!(app[e].text(), "xyz");
}
