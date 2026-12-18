//! Package B: edits and text input (selection, clipboard, undo, CharCase,
//! NumbersOnly, LabeledEdit, NumberBox, SearchBox, DateEdit, HotKey,
//! RichEdit and friends).

use ccl::controls::EditCommand;
use ccl::lineedit::EditCharCase;
use ccl::prelude::*;

fn typed<T: Control>(app: &mut App, id: ComponentId, s: &str) {
    for ch in s.chars() {
        app.with_taken_as::<T, _>(id, |app, c| {
            c.key_press(app, &mut KeyPressArgs { ch: Some(ch) })
        });
    }
}

fn key<T: Control>(app: &mut App, id: ComponentId, key: VirtualKey, shift: &[ShiftKey]) {
    app.with_taken_as::<T, _>(id, |app, c| {
        c.key_down(
            app,
            &mut KeyArgs {
                key: Some(key),
                shift: ShiftState::of(shift),
            },
        )
    });
}

/// Streams a control with `props` set, loads it back and checks each.
pub fn round_trip<T: Control + Default>(props: &[(&str, Value)]) {
    round_trip_with::<T>(props, |app, f| app.create_control::<T>(Some(f), f).id());
}

/// [`round_trip`] for a non-visual component.
fn round_trip_component<T: Component + Default>(props: &[(&str, Value)]) {
    round_trip_with::<T>(props, |app, f| app.create::<T>(Some(f)).id());
}

fn round_trip_with<T>(
    props: &[(&str, Value)],
    make: impl FnOnce(&mut App, ComponentId) -> ComponentId,
) {
    let class = std::any::type_name::<T>();
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let c = make(&mut app, f.id());
    let obj = app.get_dyn_mut(c).unwrap();
    obj.set_prop("Name", Value::Str("C".into())).unwrap();
    for (n, v) in props {
        obj.set_prop(n, v.clone())
            .unwrap_or_else(|e| panic!("{class}.{n}: {e:?}"));
    }
    let text = ccl::rfm::write(&app, f);
    let mut app2 = App::headless();
    let r = ccl::rfm::load(&mut app2, &text).unwrap();
    let f2 = r.root.unwrap();
    let c2 = app2
        .find_component(f2, "C")
        .unwrap_or_else(|| panic!("{text}"));
    let obj2 = app2.get_dyn(c2).unwrap();
    for (n, v) in props {
        assert_eq!(
            obj2.get_prop(n).as_ref(),
            Some(v),
            "{class}.{n} after\n{text}"
        );
    }
}

// ---- B1: selection, clipboard, undo ------------------------------------------

#[test]
fn edit_selection_clipboard_and_undo() {
    let mut app = App::headless();
    let e = app.create::<Edit>(None);
    typed::<Edit>(&mut app, e.id(), "hello world");
    assert_eq!(app[e].text(), "hello world");
    assert!(app[e].modified() && app[e].can_undo());
    app[e].select(0, 5);
    assert_eq!(
        (app[e].sel_start(), app[e].sel_length(), app[e].sel_text()),
        (0, 5, "hello".to_string())
    );
    assert!(app.edit_command_enabled(e, EditCommand::Copy));
    assert!(app.edit_command(e, EditCommand::Copy));
    assert_eq!(app.clipboard_text(), "hello");
    assert!(app.edit_command(e, EditCommand::Cut));
    assert_eq!(app[e].text(), " world");
    assert!(!app.edit_command_enabled(e, EditCommand::Copy));
    app[e].set_sel_start(6);
    assert!(app.edit_command(e, EditCommand::Paste));
    assert_eq!(app[e].text(), " worldhello");
    // Undo steps back through the paste and the cut; typing was one step.
    assert!(app.edit_command(e, EditCommand::Undo));
    assert_eq!(app[e].text(), " world");
    assert!(app.edit_command(e, EditCommand::Undo));
    assert_eq!(app[e].text(), "hello world");
    assert!(app.edit_command(e, EditCommand::Undo));
    assert_eq!(app[e].text(), "hello");
    assert!(app.edit_command(e, EditCommand::Redo));
    assert_eq!(app[e].text(), "hello world");
    // Ctrl+Z from the keyboard; Text := clears the history.
    key::<Edit>(
        &mut app,
        e.id(),
        VirtualKey::from_char('z'),
        &[ShiftKey::Ctrl],
    );
    assert_eq!(app[e].text(), "hello");
    app[e].set_text("new");
    assert!(!app[e].can_undo() && !app[e].modified());
    assert!(app.edit_command(e, EditCommand::SelectAll));
    assert_eq!(app[e].sel_text(), "new");
    app.with_taken_as::<Edit, _>(e, |app, ed| ed.set_sel_text(app, "N"));
    assert_eq!(app[e].text(), "N");
    app[e].clear_undo();
    assert!(!app.edit_command_enabled(e, EditCommand::Undo));
}

#[test]
fn password_edit_does_not_copy() {
    let mut app = App::headless();
    let e = app.create::<Edit>(None);
    app[e].set_text("secret");
    app[e].set_password_char(Some('*'));
    app[e].select_all();
    app.set_clipboard_text("before");
    assert!(!app.edit_command(e, EditCommand::Copy));
    assert_eq!(app.clipboard_text(), "before");
    assert_eq!(app[e].echo_mode(), ccl::stdctrls::EchoMode::Password);
}

#[test]
fn memo_selection_clipboard_and_undo() {
    let mut app = App::headless();
    let m = app.create::<Memo>(None);
    typed::<Memo>(&mut app, m.id(), "one\rtwo");
    assert_eq!(app[m].lines().as_slice(), ["one", "two"]);
    assert_eq!(app[m].caret_pos(), Point::new(3, 1));
    app[m].select(2, 3);
    assert_eq!(app[m].sel_text(), "e\nt");
    assert!(app.edit_command(m, EditCommand::Cut));
    assert_eq!(app[m].lines().as_slice(), ["onwo"]);
    assert_eq!(app.clipboard_text(), "e\nt");
    assert!(app.edit_command(m, EditCommand::Undo));
    assert_eq!(app[m].lines().as_slice(), ["one", "two"]);
    key::<Memo>(&mut app, m.id(), VirtualKey::UP, &[]);
    assert_eq!(app[m].caret_pos().y, 0);
}

// ---- B2: CharCase, NumbersOnly, Alignment ------------------------------------

#[test]
fn char_case_transforms_typed_and_pasted_text() {
    let mut app = App::headless();
    let e = app.create::<Edit>(None);
    app[e].set_char_case(EditCharCase::UpperCase);
    typed::<Edit>(&mut app, e.id(), "abc");
    assert_eq!(app[e].text(), "ABC");
    app.set_clipboard_text("xy");
    app.edit_command(e, EditCommand::Paste);
    assert_eq!(app[e].text(), "ABCXY");
    app[e].set_char_case(EditCharCase::LowerCase);
    assert_eq!(app[e].text(), "abcxy");
}

#[test]
fn numbers_only_rejects_letters() {
    let mut app = App::headless();
    let e = app.create::<Edit>(None);
    app[e].set_numbers_only(true);
    typed::<Edit>(&mut app, e.id(), "a1b2c3");
    assert_eq!(app[e].text(), "123");
}

#[test]
fn auto_complete_fills_from_the_list() {
    let mut app = App::headless();
    let e = app.create::<Edit>(None);
    app[e].set_auto_complete(true);
    app[e].auto_complete_items_mut().add("Delphi");
    app[e].auto_complete_items_mut().add("Lazarus");
    typed::<Edit>(&mut app, e.id(), "la");
    assert_eq!(app[e].text(), "lazarus");
    assert_eq!(app[e].sel_text(), "zarus");
}

#[test]
fn edit_and_memo_properties_stream() {
    round_trip::<Edit>(&[
        ("CharCase", Value::Ident("ecUpperCase".into())),
        ("NumbersOnly", Value::Bool(true)),
        ("Alignment", Value::Ident("taRightJustify".into())),
        ("AutoSelect", Value::Bool(true)),
        ("HideSelection", Value::Bool(false)),
        ("EchoMode", Value::Ident("emPassword".into())),
        ("AutoComplete", Value::Bool(true)),
        (
            "AutoCompleteItems",
            Value::List(vec!["a".into(), "b".into()]),
        ),
    ]);
    round_trip::<Memo>(&[
        ("Alignment", Value::Ident("taCenter".into())),
        ("HideSelection", Value::Bool(false)),
        ("TextHint", Value::Str("notes".into())),
    ]);
}

// ---- B3: LabeledEdit ---------------------------------------------------------

#[test]
fn labeled_edit_streams_and_forwards_every_edit_property() {
    use ccl::extctrls::LabeledEdit;
    round_trip::<LabeledEdit>(&[
        ("ReadOnly", Value::Bool(true)),
        ("MaxLength", Value::Int(12)),
        ("PasswordChar", Value::Str("*".into())),
        ("TextHint", Value::Str("name".into())),
        ("CharCase", Value::Ident("ecLowerCase".into())),
        ("NumbersOnly", Value::Bool(true)),
        ("Alignment", Value::Ident("taCenter".into())),
        ("Text", Value::Str("42".into())),
    ]);
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let le = app.create_control::<LabeledEdit>(Some(f.id()), f.id());
    app.get_dyn_mut(le.id())
        .unwrap()
        .set_prop("Name", Value::Str("LE".into()))
        .unwrap();
    app[le].edit_label_mut().caption = "&Name".into();
    app[le].set_max_length(5);
    app[le].set_char_case(EditCharCase::UpperCase);
    app.idle();
    let text = ccl::rfm::write(&app, f);
    assert!(text.contains("EditLabel.Caption = '&Name'"), "{text}");
    assert!(!text.contains("LabelCaption"), "{text}");
    let e = app[le].edit().unwrap();
    let ed = app.get::<Edit>(e).unwrap();
    assert_eq!(
        (ed.max_length(), ed.char_case()),
        (5, EditCharCase::UpperCase)
    );
    // The old name still loads.
    let mut app2 = App::headless();
    let r = ccl::rfm::load(
        &mut app2,
        "object F: Form\n  object L: LabeledEdit\n    LabelCaption = 'Old'\n  end\nend\n",
    )
    .unwrap();
    let l = app2.find::<LabeledEdit>(r.root.unwrap(), "L").unwrap();
    assert_eq!(app2[l].label_caption(), "Old");
}

// ---- B4, B5, B6: MaskEdit, edit buttons, spin edits --------------------------

#[test]
fn mask_edit_streams_masks_typed_text_validates_and_copies_the_masked_text() {
    use ccl::maskedit::MaskEdit;
    round_trip::<MaskEdit>(&[
        ("EditMask", Value::Str("99:99;1;_".into())),
        ("SpaceChar", Value::Str("#".into())),
        ("TextHint", Value::Str("time".into())),
        ("MaxLength", Value::Int(5)),
    ]);
    let mut app = App::headless();
    let m = app.create::<MaskEdit>(None);
    app[m].set_edit_mask("00:00;1;_");
    app[m].set_space_char('#');
    assert_eq!(app[m].edit_text(), "##:##");
    typed::<MaskEdit>(&mut app, m.id(), "12");
    let errors = std::rc::Rc::new(std::cell::Cell::new(0));
    let e2 = errors.clone();
    app[m]
        .on_validate_error
        .set(move |_, _, _| e2.set(e2.get() + 1));
    assert!(
        !app.with_taken_as::<MaskEdit, _>(m, |app, e| e.validate_edit(app))
            .unwrap()
    );
    assert_eq!(errors.get(), 1);
    app[m].select_all();
    assert!(app.edit_command(m, EditCommand::Copy));
    assert_eq!(app.clipboard_text(), "12:##");
    assert!(app[m].is_masked());
}

#[test]
fn edit_buttons_stream_their_button_and_edit_settings() {
    use ccl::editbtn::{DirectoryEdit, EditButton, FileNameEdit};
    let common = |extra: &[(&'static str, Value)]| {
        let mut v = vec![
            ("ButtonCaption", Value::Str("Go".into())),
            ("ButtonHint", Value::Str("Browse".into())),
            ("ButtonOnlyWhenFocused", Value::Bool(true)),
            ("Flat", Value::Bool(true)),
            ("ImageIndex", Value::Int(3)),
            ("TextHint", Value::Str("pick".into())),
            ("MaxLength", Value::Int(80)),
            ("CharCase", Value::Ident("ecUpperCase".into())),
            ("NumbersOnly", Value::Bool(true)),
            ("Alignment", Value::Ident("taRightJustify".into())),
        ];
        v.extend_from_slice(extra);
        v
    };
    round_trip::<EditButton>(&common(&[]));
    round_trip::<FileNameEdit>(&common(&[
        ("FilterIndex", Value::Int(2)),
        ("DefaultExt", Value::Str("txt".into())),
        ("DialogOptions", Value::Set(vec!["ofFileMustExist".into()])),
    ]));
    round_trip::<DirectoryEdit>(&common(&[]));
}

#[test]
fn spin_edit_null_value_separator_and_read_only() {
    use ccl::spin::{FloatSpinEdit, SpinEdit};
    round_trip::<SpinEdit>(&[
        ("ReadOnly", Value::Bool(true)),
        ("Alignment", Value::Ident("taRightJustify".into())),
        ("ValueEmpty", Value::Bool(true)),
        ("ThousandSeparator", Value::Str(",".into())),
        ("UpDownVisible", Value::Bool(false)),
        ("MinRepeatValue", Value::Int(50)),
    ]);
    round_trip::<FloatSpinEdit>(&[
        ("ValueEmpty", Value::Bool(true)),
        ("AutoSelect", Value::Bool(true)),
    ]);
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let s = app.create_control::<SpinEdit>(Some(f.id()), f.id());
    app[s].set_max_value(1_000_000);
    app[s].set_thousand_separator(",");
    app[s].set_value(1_000_000);
    app.idle();
    let e = app[s].edit().unwrap();
    assert_eq!(app.get::<Edit>(e).unwrap().text(), "1,000,000");
    app[s].set_value_empty(true);
    app.idle();
    assert_eq!(app.get::<Edit>(e).unwrap().text(), "");
}

// ---- B7, B11: NumberBox, ValidateEdit ------------------------------------------

#[cfg(feature = "numberbox")]
#[test]
fn number_box_parses_expressions_and_clamps() {
    use ccl::numberbox::{NumberBox, NumberBoxMode};
    round_trip::<NumberBox>(&[
        ("Mode", Value::Ident("nbmFloat".into())),
        ("MinValue", Value::Float(-5.0)),
        ("MaxValue", Value::Float(50.0)),
        ("Value", Value::Float(12.5)),
        ("Decimal", Value::Int(3)),
        ("DisplayFormat", Value::Str("#,##0.00".into())),
        ("AcceptExpressions", Value::Bool(true)),
        ("SmallStep", Value::Float(0.5)),
        ("LargeStep", Value::Float(5.0)),
    ]);
    let mut app = App::headless();
    let n = app.create::<NumberBox>(None);
    app[n].set_max_value(100.0);
    app[n].set_accept_expressions(true);
    let changes = std::rc::Rc::new(std::cell::Cell::new(0));
    let c2 = changes.clone();
    app[n]
        .on_change_value
        .set(move |_, _, _| c2.set(c2.get() + 1));
    app.with_taken_as::<NumberBox, _>(n, |app, b| b.do_enter(app));
    typed::<NumberBox>(&mut app, n.id(), "2*(3+4)");
    key::<NumberBox>(&mut app, n.id(), VirtualKey::RETURN, &[]);
    assert_eq!(app[n].value(), 14.0);
    typed::<NumberBox>(&mut app, n.id(), "500");
    app.with_taken_as::<NumberBox, _>(n, |app, b| b.do_exit(app));
    assert_eq!(app[n].value(), 100.0);
    key::<NumberBox>(&mut app, n.id(), VirtualKey::DOWN, &[]);
    assert_eq!(app[n].value(), 99.0);
    assert_eq!(changes.get(), 3);
    app[n].set_mode(NumberBoxMode::Currency);
    assert_eq!(app[n].display_text(), "$99.00");
}

#[cfg(feature = "numberbox")]
#[test]
fn validate_edit_filters_and_formats() {
    use ccl::numberbox::{ValidateEdit, ValidateFormat};
    round_trip::<ValidateEdit>(&[
        ("DisplayFormat", Value::Ident("dfHex".into())),
        ("HasMaxValue", Value::Bool(true)),
        ("MaxValue", Value::Float(255.0)),
        ("ZeroEmpty", Value::Bool(true)),
        ("Text", Value::Str("1F".into())),
    ]);
    let mut app = App::headless();
    let v = app.create::<ValidateEdit>(None);
    app[v].set_display_format(ValidateFormat::Integer);
    app[v].set_has_max_value(true);
    app[v].set_max_value(10.0);
    typed::<ValidateEdit>(&mut app, v.id(), "4a2");
    assert_eq!(app[v].text(), "42");
    app.with_taken_as::<ValidateEdit, _>(v, |app, e| e.do_exit(app));
    assert_eq!(app[v].text(), "10");
    app[v].set_display_format(ValidateFormat::Hex);
    app[v].set_value(255.0);
    assert_eq!(app[v].text(), "A");
    app[v].set_has_max_value(false);
    app[v].set_value(255.0);
    assert_eq!(
        (app[v].text(), app[v].as_integer()),
        ("FF".to_string(), 255)
    );
}

// ---- B8: SearchBox -------------------------------------------------------------

#[cfg(feature = "searchbox")]
#[test]
fn search_box_invokes_search_on_enter_and_clears() {
    use ccl::searchbox::SearchBox;
    round_trip::<SearchBox>(&[
        ("Text", Value::Str("rust".into())),
        ("SearchIndicator", Value::Ident("sbiAudio".into())),
        ("ButtonWidth", Value::Int(30)),
        ("TextHint", Value::Str("Find".into())),
    ]);
    let mut app = App::headless();
    let s = app.create::<SearchBox>(None);
    let hits = std::rc::Rc::new(std::cell::Cell::new(0));
    let h = hits.clone();
    app[s]
        .on_invoke_search
        .set(move |_, _, _| h.set(h.get() + 1));
    typed::<SearchBox>(&mut app, s.id(), "abc");
    key::<SearchBox>(&mut app, s.id(), VirtualKey::RETURN, &[]);
    assert_eq!(hits.get(), 1);
    key::<SearchBox>(&mut app, s.id(), VirtualKey::ESCAPE, &[]);
    assert_eq!(app[s].text(), "");
}

// ---- B9, B10: DateEdit, TimeEdit -----------------------------------------------

/// `DefaultToday`: a running program shows today in a date edit loaded
/// without a date; the designer keeps it empty (no date in the form file).
#[cfg(feature = "dateedit")]
#[test]
fn date_edit_default_today_shows_today_when_loaded() {
    use ccl::dateedit::DateEdit;
    use ccl::datetime::Date;
    let src = "object F: Form\n  object D: DateEdit\n    DefaultToday = True\n  end\n  object E: DateEdit\n  end\nend\n";
    let mut app = App::headless();
    let f = ccl::rfm::load(&mut app, src).unwrap().root.unwrap();
    let (d, e) = (
        app.find::<DateEdit>(f, "D").unwrap(),
        app.find::<DateEdit>(f, "E").unwrap(),
    );
    assert_eq!(app[d].date(), Some(Date::today()));
    assert_eq!(app[d].text(), Date::today().to_string());
    assert_eq!(
        app[e].date(),
        None,
        "without DefaultToday the edit stays empty"
    );
}

/// A host that sets `DefaultToday` on the live component (Craw does, after
/// loading the form skeleton) gets today too; an explicit date still wins.
#[cfg(feature = "dateedit")]
#[test]
fn date_edit_default_today_set_after_load_shows_today() {
    use ccl::dateedit::DateEdit;
    use ccl::datetime::Date;
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let d = app.create_control::<DateEdit>(Some(f.id()), f.id());
    let e = app.create_control::<DateEdit>(Some(f.id()), f.id());
    let day = Date::new(2026, 10, 21).unwrap();
    app[e].set_date(Some(day));
    app[d].set_default_today(true);
    app[e].set_default_today(true);
    assert_eq!(app[d].date(), Some(Date::today()));
    assert_eq!(app[e].date(), Some(day), "an explicit date wins");
}

#[cfg(feature = "dateedit")]
#[test]
fn date_edit_picks_a_date_and_fires_on_accept_date() {
    use ccl::dateedit::DateEdit;
    use ccl::datetime::Date;
    round_trip::<DateEdit>(&[
        ("Date", Value::Str("2026-10-21".into())),
        ("DateFormat", Value::Str("dd/mm/yyyy".into())),
        ("MinDate", Value::Str("2026-01-01".into())),
        ("MaxDate", Value::Str("2026-12-31".into())),
        ("DefaultToday", Value::Bool(true)),
    ]);
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let d = app.create_control::<DateEdit>(Some(f.id()), f.id());
    app[d].set_date_format("dd/mm/yyyy");
    let accepted = std::rc::Rc::new(std::cell::Cell::new(None));
    let a = accepted.clone();
    app[d]
        .on_accept_date
        .set(move |_, _, args| a.set(Some(args.date)));
    let day = Date::new(2026, 10, 21).unwrap();
    app.with_taken_as::<DateEdit, _>(d, |app, e| e.accept_date(app, day));
    assert_eq!(accepted.get(), Some(day));
    assert_eq!(app[d].date(), Some(day));
    assert_eq!(app[d].text(), "21/10/2026");
    // A handler can refuse.
    app[d].on_accept_date.set(|_, _, args| args.accept = false);
    app.with_taken_as::<DateEdit, _>(d, |app, e| {
        e.accept_date(app, Date::new(2027, 1, 1).unwrap())
    });
    assert_eq!(app[d].date(), Some(day));
    // The drop-down is a calendar on the form.
    app.with_taken_as::<DateEdit, _>(d, |app, e| e.drop_down(app));
    assert!(app[d].dropped_down());
    app.with_taken_as::<DateEdit, _>(d, |app, e| e.drop_down(app));
    assert!(!app[d].dropped_down());
    // Typing a date, and the null date.
    app[d].set_date(None);
    typed::<DateEdit>(&mut app, d.id(), "01/02/2026");
    app.with_taken_as::<DateEdit, _>(d, |app, e| e.commit(app));
    assert_eq!(app[d].date(), Date::new(2026, 2, 1));
}

#[cfg(feature = "dateedit")]
#[test]
fn time_edit_steps_the_field_under_the_caret() {
    use ccl::dateedit::TimeEdit;
    use ccl::datetime::Time;
    round_trip::<TimeEdit>(&[
        ("Time", Value::Str("10:30:15".into())),
        ("ShowSeconds", Value::Bool(true)),
    ]);
    let mut app = App::headless();
    let t = app.create::<TimeEdit>(None);
    app[t].set_time(Time::new(23, 59, 0));
    key::<TimeEdit>(&mut app, t.id(), VirtualKey::HOME, &[]);
    key::<TimeEdit>(&mut app, t.id(), VirtualKey::UP, &[]);
    assert_eq!(app[t].text(), "00:59");
    key::<TimeEdit>(&mut app, t.id(), VirtualKey::END, &[]);
    key::<TimeEdit>(&mut app, t.id(), VirtualKey::UP, &[]);
    assert_eq!(app[t].time(), Time::new(1, 0, 0));
}

// ---- B12: HotKey ---------------------------------------------------------------

#[cfg(feature = "hotkey")]
#[test]
fn hot_key_captures_ctrl_shift_k() {
    use ccl::hotkey::HotKey;
    round_trip::<HotKey>(&[
        ("HotKey", Value::Str("Ctrl+F5".into())),
        ("InvalidKeys", Value::Set(vec!["hcNone".into()])),
        ("Modifiers", Value::Set(vec!["hkCtrl".into()])),
    ]);
    let mut app = App::headless();
    let h = app.create::<HotKey>(None);
    key::<HotKey>(&mut app, h.id(), VirtualKey(0x11), &[ShiftKey::Ctrl]);
    assert_eq!(app[h].text(), "Ctrl+");
    key::<HotKey>(
        &mut app,
        h.id(),
        VirtualKey::from_char('k'),
        &[ShiftKey::Ctrl, ShiftKey::Shift],
    );
    assert_eq!(app[h].hot_key(), ShortCut::parse("Ctrl+Shift+K").unwrap());
    key::<HotKey>(&mut app, h.id(), VirtualKey::BACK, &[]);
    assert_eq!(app[h].hot_key(), ShortCut::none());
}

// ---- B13: CalcEdit ---------------------------------------------------------------

#[cfg(feature = "calcedit")]
#[test]
fn calc_edit_accepts_values_and_expressions() {
    use ccl::calcedit::{CalcEdit, CalculatorDialog};
    round_trip::<CalcEdit>(&[
        ("Value", Value::Float(3.25)),
        ("DecimalPlaces", Value::Int(3)),
        ("DialogTitle", Value::Str("Calc".into())),
    ]);
    round_trip_component::<CalculatorDialog>(&[
        ("Value", Value::Float(7.0)),
        ("Precision", Value::Int(8)),
        ("Title", Value::Str("Sum".into())),
    ]);
    let mut app = App::headless();
    let c = app.create::<CalcEdit>(None);
    app[c].on_accept_value.set(|_, _, a| a.value *= 2.0);
    app.with_taken_as::<CalcEdit, _>(c, |app, e| e.accept_value(app, 21.0));
    assert_eq!(app[c].value(), 42.0);
    assert_eq!(app[c].text(), "42.00");
    app.edit_command(c, EditCommand::SelectAll);
    typed::<CalcEdit>(&mut app, c.id(), "6*7+1");
    app.with_taken_as::<CalcEdit, _>(c, |app, e| e.commit(app));
    assert_eq!(app[c].value(), 43.0);
}

// ---- B15: RichEdit ---------------------------------------------------------------

#[test]
fn rich_edit_find_text_links_numbering_and_properties() {
    use ccl::richedit::{NumberingStyle, RichEdit, RichPos, SearchType};
    round_trip::<RichEdit>(&[
        ("ScrollBars", Value::Ident("ssBoth".into())),
        ("HideSelection", Value::Bool(false)),
        ("MaxLength", Value::Int(100)),
        ("Zoom", Value::Int(150)),
        ("AutoURLDetect", Value::Bool(true)),
    ]);
    let mut app = App::headless();
    let r = app.create::<RichEdit>(None);
    app[r].set_text("Hello world\nsee https://example.com/x. Worldwide");
    let none = EnumSet::empty();
    assert_eq!(app[r].find_text("world", 0, 100, none), 6);
    assert_eq!(
        app[r].find_text("World", 7, 100, EnumSet::of(&[SearchType::MatchCase])),
        39
    );
    assert_eq!(
        app[r].find_text("world", 7, 100, EnumSet::of(&[SearchType::WholeWord])),
        -1
    );
    assert_eq!(app[r].find_text("nothing", 0, 100, none), -1);
    app[r].set_auto_url_detect(true);
    assert_eq!(
        app[r]
            .url_at(RichPos {
                para: 1,
                offset: 10
            })
            .as_deref(),
        Some("https://example.com/x")
    );
    assert_eq!(app[r].url_at(RichPos { para: 0, offset: 1 }), None);
    // MaxLength limits typing; clipboard commands.
    app[r].set_text("");
    app[r].set_max_length(5);
    app.with_taken_as::<RichEdit, _>(r, |app, e| e.insert_text(app, "abcdefgh"));
    assert_eq!(app[r].text(), "abcde");
    app[r].select(0, 2);
    assert!(app.edit_command(r, EditCommand::Cut));
    assert_eq!(
        (app[r].text(), app.clipboard_text()),
        ("cde".to_string(), "ab".to_string())
    );
    // Numbering survives RTF.
    app[r].set_max_length(0);
    app[r].set_text("one\ntwo");
    app[r].select_all();
    app.with_taken_as::<RichEdit, _>(r, |app, e| {
        e.set_paragraph(app, |p| p.numbering = NumberingStyle::Arabic)
    });
    let rtf = app[r].rtf();
    let copy = app.create::<RichEdit>(None);
    app[copy].load_rtf(&rtf);
    assert_eq!(
        app[copy].paragraph().numbering_style(),
        NumberingStyle::Arabic,
        "{rtf}"
    );
}

/// `AutoSelect` (true by default, as in the VCL) selects the text when the
/// keyboard brings the focus, not when a click does.
#[test]
fn auto_select_on_keyboard_entry_only() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let e1 = app.create_control::<Edit>(Some(f.id()), f.id());
    let e2 = app.create_control::<Edit>(Some(f.id()), f.id());
    app[e2].ctl.set_bounds(0, 40, 100, 24);
    app[e1].set_text("first");
    app[e2].set_text("second");
    assert!(app[e2].auto_select());
    app.show_form(f);
    app.set_focus(e1.id());
    app.key_down(VirtualKey::TAB, ShiftState::empty());
    assert_eq!(app.focused(), Some(e2.id()));
    assert_eq!(app[e2].sel_text(), "second", "Tab selects all");
    app.set_focus(e1.id());
    app.mouse_down(
        f.id(),
        MouseButton::Left,
        ShiftState::empty(),
        Point::new(10, 50),
    );
    app.mouse_up(
        f.id(),
        MouseButton::Left,
        ShiftState::empty(),
        Point::new(10, 50),
    );
    assert_eq!(app.focused(), Some(e2.id()));
    assert_eq!(app[e2].sel_text(), "", "a click places the caret");
}
