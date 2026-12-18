//! The components added after the first set: each streams through
//! `.rfm` and paints on the text widgetset; the pickers, editors, panels,
//! chart, dialogs and the printer work through the application.

use std::cell::RefCell;
use std::rc::Rc;

use ccl::calendar::{DateTimePicker, MonthCalendar};
use ccl::datetime::Date;
use ccl::extdlgs::{
    FindDialog, FindOption, TaskDialog, TaskDialogCommonButton, TaskDialogCommonButtons,
};
use ccl::panels::FlowPanel;
use ccl::prelude::*;
use ccl::richedit::RichEdit;
use ccl::widgetsets::text::TextWidgetset;

const CLASSES: &[&str] = &[
    "MaskEdit",
    "MonthCalendar",
    "DateTimePicker",
    "RichEdit",
    "ValueListEditor",
    "HeaderControl",
    "ColorBox",
    "ColorListBox",
    "FlowPanel",
    "GridPanel",
    "WebView",
    "FontDialog",
    "FindDialog",
    "ReplaceDialog",
    "PrintDialog",
    "PrinterSetupDialog",
    "PageSetupDialog",
    "TaskDialog",
];

#[test]
fn every_new_class_streams_and_paints() {
    final_forge::register_languages();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let form = app.create_form::<Form>();
    app.form_mut(form).unwrap().ctl_mut().set_size(640, 480);
    for (i, class) in CLASSES.iter().enumerate() {
        let c = app
            .classes
            .construct(class)
            .unwrap_or_else(|| panic!("{class} is registered"));
        let id = app.insert_boxed(c, Some(form.id()));
        app.get_dyn_mut(id)
            .unwrap()
            .base_mut()
            .set_name(format!("{class}1"));
        if app.control(id).is_some() {
            app.set_parent(id, Some(form.id()));
            app.control_mut(id)
                .unwrap()
                .ctl_mut()
                .set_bounds(4, 4 + i as i32 * 10, 200, 60);
        }
    }
    app.show_form(form);
    app.sync();
    let text = ccl::rfm::write(&app, form.id());
    for class in CLASSES {
        assert!(
            text.contains(&format!("object {class}1: {class}")),
            "{class}: {text}"
        );
    }
    // It loads back.
    let mut copy = App::headless();
    let r = ccl::rfm::load(&mut copy, &text).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
}

#[test]
fn the_date_picker_drops_a_calendar_and_takes_the_day() {
    final_forge::register_languages();
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    app.form_mut(form).unwrap().ctl_mut().set_size(400, 300);
    let p = app.create_control::<DateTimePicker>(Some(form.id()), form.id());
    app[p].set_date(Date::new(2026, 10, 21).unwrap());
    app.show_form(form);
    app.sync();
    let changes = Rc::new(RefCell::new(0));
    let c2 = changes.clone();
    app[p].on_change.set(move |_, _, _| *c2.borrow_mut() += 1);
    app.with_taken_as::<DateTimePicker, _>(p, |app, d| d.drop_down(app));
    let cal = app
        .registry
        .ids()
        .into_iter()
        .find(|id| app.get::<MonthCalendar>(*id).is_some())
        .expect("the calendar is shown");
    assert_eq!(app.control(cal).unwrap().ctl().parent(), Some(form.id()));
    // A day further on in the grid, then the mouse up closes it.
    app.with_taken_as::<MonthCalendar, _>(cal, |app, c| {
        c.key_down(
            app,
            &mut KeyArgs {
                key: Some(VirtualKey::RIGHT),
                shift: ShiftState::empty(),
            },
        );
        c.key_down(
            app,
            &mut KeyArgs {
                key: Some(VirtualKey::RETURN),
                shift: ShiftState::empty(),
            },
        );
    });
    app.process_messages();
    app.sync();
    assert_eq!(app[p].date(), Date::new(2026, 10, 22).unwrap());
    assert!(!app.exists(cal), "the calendar closed");
    assert!(*changes.borrow() >= 1);
}

#[test]
fn flow_panels_place_their_children() {
    final_forge::register_languages();
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    let fp = app.create_control::<FlowPanel>(Some(form.id()), form.id());
    app.control_mut(fp.id())
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 200, 100);
    let mut kids = Vec::new();
    for _ in 0..3 {
        let b = app.create_control::<Button>(Some(form.id()), fp.id());
        app[b].ctl_mut().set_size(80, 25);
        kids.push(b);
    }
    app.show_form(form);
    app.sync();
    let pos: Vec<(i32, i32)> = kids
        .iter()
        .map(|b| (app[*b].ctl().bounds().left, app[*b].ctl().bounds().top))
        .collect();
    let inset = app[kids[0]].ctl().bounds().left;
    assert_eq!(pos[1].0, inset + 80);
    assert_eq!(
        pos[2],
        (inset, pos[0].1 + 25),
        "the third wraps under the first"
    );
}

#[test]
fn a_rich_edit_takes_typing_through_the_application() {
    final_forge::register_languages();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let form = app.create_form::<Form>();
    app.form_mut(form).unwrap().ctl_mut().set_size(400, 200);
    let r = app.create_control::<RichEdit>(Some(form.id()), form.id());
    app[r].ctl_mut().set_bounds(0, 0, 300, 100);
    app.show_form(form);
    app.set_focus(r.id());
    app.type_text("Hi there");
    app.key_down(VirtualKey::HOME, ShiftState::of(&[ShiftKey::Shift]));
    app.key_down(
        VirtualKey::from_char('b'),
        ShiftState::of(&[ShiftKey::Ctrl]),
    );
    assert_eq!(app[r].text(), "Hi there");
    app[r].select(0, 2);
    assert!(app[r].sel_attributes().bold, "Ctrl+B made it bold");
}

#[test]
fn a_task_dialog_answers_with_its_button_and_choices() {
    final_forge::register_languages();
    let ws = TextWidgetset::scripted(["click No"]).silent();
    let mut app = App::new(Box::new(ws));
    let main = app.create_form::<Form>();
    app.show_form(main);
    let d = app.create::<TaskDialog>(None);
    {
        let t = &mut app[d];
        t.title = "Save the changes?".into();
        t.text = "The document has changed.".into();
        t.common_buttons = TaskDialogCommonButtons::of(&[
            TaskDialogCommonButton::Yes,
            TaskDialogCommonButton::No,
            TaskDialogCommonButton::Cancel,
        ]);
        t.verification_text = "Do not ask again".into();
        t.radio_buttons_mut().add().caption = "Keep a backup".into();
        t.radio_buttons_mut().add().caption = "No backup".into();
    }
    let ok = app
        .with_taken_as::<TaskDialog, _>(d, |app, t| t.execute(app))
        .unwrap();
    assert!(ok);
    assert_eq!(app[d].modal_result, ModalResult::No as i32);
    assert_eq!(app[d].radio_button, 0);
}

#[test]
fn the_find_dialog_reports_what_to_find() {
    final_forge::register_languages();
    let mut app = App::headless();
    let d = app.create::<FindDialog>(None);
    app[d].find_text = "needle".into();
    let found = Rc::new(RefCell::new(Vec::new()));
    let f2 = found.clone();
    app[d].on_find.set(move |_, sender, _| {
        let d = sender.as_any().downcast_ref::<FindDialog>().unwrap();
        f2.borrow_mut().push((
            d.find_text.clone(),
            d.options.contains(FindOption::MatchCase),
        ));
    });
    app.with_taken_as::<FindDialog, _>(d, |app, d| d.execute(app));
    let next = app
        .registry
        .ids()
        .into_iter()
        .find(|id| app.get_dyn(*id).is_some_and(|c| c.name() == "FindNext"))
        .expect("the Find Next button");
    app.click(next);
    app.process_messages();
    assert_eq!(found.borrow().as_slice(), &[("needle".to_string(), false)]);
}

#[test]
#[ignore = "tool: prints the palette properties"]
fn print_palette_props() {
    final_forge::register_languages();
    let app = App::headless();
    for class in final_forge::designer::ide::palette_classes() {
        let Some(c) = app.classes.construct(&class) else {
            continue;
        };
        let names: Vec<String> = c
            .prop_list()
            .iter()
            .filter(|p| {
                ![
                    "Left",
                    "Top",
                    "Width",
                    "Height",
                    "Name",
                    "Tag",
                    "Hint",
                    "ShowHint",
                    "Visible",
                    "Enabled",
                    "Align",
                    "Anchors",
                    "Cursor",
                    "Font",
                    "Color",
                    "ParentFont",
                    "ParentColor",
                    "TabOrder",
                    "TabStop",
                    "PopupMenu",
                    "Constraints",
                    "BorderSpacing",
                    "AutoSize",
                    "HelpContext",
                    "DragMode",
                    "ParentShowHint",
                    "OnMouseDown",
                    "OnMouseUp",
                    "OnMouseMove",
                    "OnMouseEnter",
                    "OnMouseLeave",
                    "OnKeyDown",
                    "OnKeyUp",
                    "OnKeyPress",
                    "OnEnter",
                    "OnExit",
                    "OnResize",
                    "OnMouseWheel",
                    "OnDblClick",
                    "OnChangeBounds",
                    "Action",
                    "ChildSizing",
                ]
                .contains(&p.name)
            })
            .map(|p| format!("{}:{:?}", p.name, p.kind))
            .collect();
        println!("{class}: {}", names.join(" "));
    }
}
