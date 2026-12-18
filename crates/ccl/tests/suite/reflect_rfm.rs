//! Reflection and .rfm streaming.

use std::cell::RefCell;
use std::rc::Rc;

use ccl::prelude::*;
use ccl::reflect::PropKind;

#[test]
fn properties_read_and_write_by_name_with_typed_values() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let b = app.create_control::<Button>(Some(f.id()), f.id());
    let btn = app.get_mut::<Button>(b).unwrap();
    btn.set_prop("Caption", Value::Str("Go".into())).unwrap();
    btn.set_prop("Left", Value::Int(42)).unwrap();
    btn.set_prop(
        "Anchors",
        Value::Set(vec!["akLeft".into(), "akBottom".into()]),
    )
    .unwrap();
    btn.set_path("Font.Style", Value::Set(vec!["fsBold".into()]))
        .unwrap();
    btn.set_prop("ModalResult", Value::Ident("mrOk".into()))
        .unwrap();
    assert_eq!(btn.caption(), "Go");
    assert_eq!(btn.left(), 42);
    assert!(btn.anchors().contains(AnchorKind::Bottom));
    assert!(btn.font().style.contains(FontStyle::Bold));
    assert_eq!(btn.modal_result(), ModalResult::Ok);
    assert_eq!(btn.get_prop("Caption"), Some(Value::Str("Go".into())));
    assert_eq!(
        btn.get_path("Font.Style"),
        Some(Value::Set(vec!["fsBold".into()]))
    );
    assert_eq!(btn.prop_info("OnClick").unwrap().kind, PropKind::Event);
    assert!(btn.set_prop("Nope", Value::Nil).is_err());
    let names: Vec<&str> = btn.prop_list().iter().map(|p| p.name).collect();
    assert!(names.contains(&"Name") && names.contains(&"Width") && names.contains(&"Default"));
}

const FORM_RFM: &str = r"
object MainForm: Form
  Caption = 'It''s a demo'
  ClientWidth = 320
  ClientHeight = 200
  KeyPreview = True
  Font.Style = [fsBold]
  OnCloseQuery = FormCloseQuery
  object NameLabel: Label
    Left = 8
    Top = 12
    Caption = 'Name:'
  end
  object NameEdit: Edit
    Left = 60
    Top = 8
    Width = 200
    Anchors = [akLeft, akTop, akRight]
    AnchorSideLeft.Control = NameLabel
    AnchorSideLeft.Side = asrBottom
    TextHint = 'type here'
    OnChange = NameEditChange
  end
  object OkButton: Button
    Left = 200
    Top = 160
    Caption = 'OK'
    Default = True
    ModalResult = mrOk
    Action = SaveAction
    OnClick = OkButtonClick
  end
  object Choices: ListBox
    Left = 8
    Top = 40
    Items.Strings = (
      'alpha'
      'beta'#13#10'gamma'
    )
    ItemIndex = 1
  end
  object Actions: ActionList
    object SaveAction: Action
      Caption = 'Save'
      ShortCut = 'Ctrl+S'
      OnExecute = SaveActionExecute
    end
  end
  object Tick: Timer
    Enabled = False
    Interval = 250
  end
end
";

#[test]
fn load_rfm_into_form_and_bind_methods() {
    let mut app = App::headless();
    let log = Rc::new(RefCell::new(Vec::<String>::new()));
    let l1 = log.clone();
    app.methods
        .register::<()>("OkButtonClick", move |_, sender, _| {
            l1.borrow_mut().push(format!("click {}", sender.name()))
        });
    let l2 = log.clone();
    app.methods
        .register::<()>("NameEditChange", move |_, sender, _| {
            l2.borrow_mut().push(format!(
                "change {}",
                sender.downcast_ref::<Edit>().unwrap().text()
            ));
        });
    let l3 = log.clone();
    app.methods
        .register::<()>("SaveActionExecute", move |_, _, _| {
            l3.borrow_mut().push("save".into())
        });
    app.methods
        .register::<CloseQueryArgs>("FormCloseQuery", |_, _, a| a.can_close = false);

    let form = app.create_form::<Form>();
    let report = ccl::rfm::load_into(&mut app, form, FORM_RFM).expect("parses");
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    assert_eq!(app.get_dyn(form.id()).unwrap().name(), "MainForm");
    assert_eq!(app.form(form).unwrap().caption(), "It's a demo");
    assert_eq!(app.control(form).unwrap().ctl().size(), Size::new(320, 200));
    assert!(app.form(form).unwrap().form().key_preview());
    assert!(
        app.control(form)
            .unwrap()
            .ctl()
            .font()
            .style
            .contains(FontStyle::Bold)
    );

    let edit = app.find::<Button>(form.id(), "NameEdit");
    assert!(edit.is_none(), "wrong type");
    let edit = app.find::<Edit>(form.id(), "NameEdit").unwrap();
    let label = app.find::<Label>(form.id(), "NameLabel").unwrap();
    let ok = app.find::<Button>(form.id(), "OkButton").unwrap();
    let list = app.find::<ListBox>(form.id(), "Choices").unwrap();
    let action = app.find::<Action>(form.id(), "SaveAction").unwrap();
    let actions = app.find::<ActionList>(form.id(), "Actions").unwrap();
    let timer = app.find::<Timer>(form.id(), "Tick").unwrap();

    assert_eq!(app.control(edit).unwrap().ctl().parent(), Some(form.id()));
    assert_eq!(app.get::<Edit>(edit).unwrap().text_hint(), "type here");
    assert_eq!(
        app.control(edit)
            .unwrap()
            .ctl()
            .anchor_side(AnchorKind::Left)
            .control,
        Some(label.id())
    );
    assert_eq!(
        app.get::<ListBox>(list).unwrap().items().to_vec(),
        vec!["alpha", "beta\r\ngamma"]
    );
    assert_eq!(app.get::<ListBox>(list).unwrap().item_index(), 1);
    assert_eq!(
        app.get::<Action>(action).unwrap().action_list(),
        Some(actions.id())
    );
    assert_eq!(
        app.get::<Action>(action).unwrap().shortcut().to_string(),
        "Ctrl+S"
    );
    assert!(!app.get::<Timer>(timer).unwrap().enabled());
    assert_eq!(app.get::<Timer>(timer).unwrap().interval(), 250);
    assert_eq!(app.control(ok).unwrap().ctl().action(), Some(action.id()));
    assert_eq!(
        app.get::<Button>(ok).unwrap().caption(),
        "Save",
        "caption mirrored from the action"
    );

    // Anchor side was applied by the layout pass: edit sits right of the label.
    let lb = app.control(label).unwrap().ctl().bounds();
    assert_eq!(app.control(edit).unwrap().ctl().left(), lb.right);

    // Bound handlers.
    app.click(ok);
    app.show_form(form);
    app.set_focus(edit.id());
    app.type_text("Zed");
    assert_eq!(
        *log.borrow(),
        vec!["click OkButton", "change Z", "change Ze", "change Zed"]
    );
    assert!(!app.close_form(form), "FormCloseQuery vetoes");
    assert!(app.key_down(
        VirtualKey::from_char('S'),
        ShiftState::of(&[ShiftKey::Ctrl])
    ));
    assert_eq!(
        log.borrow().last().map(std::string::String::as_str),
        Some("save")
    );
}

#[test]
fn write_then_read_roundtrip() {
    let mut app = App::headless();
    app.methods.register::<()>("OkButtonClick", |_, _, _| {});
    app.methods.register::<()>("NameEditChange", |_, _, _| {});
    app.methods
        .register::<()>("SaveActionExecute", |_, _, _| {});
    app.methods
        .register::<CloseQueryArgs>("FormCloseQuery", |_, _, _| {});
    let form = app.create_form::<Form>();
    ccl::rfm::load_into(&mut app, form, FORM_RFM).unwrap();
    let text = ccl::rfm::write(&app, form);
    // Only non-default properties are written.
    assert!(text.contains("object MainForm: Form\n"), "{text}");
    assert!(text.contains("  Caption = 'It''s a demo'\n"));
    assert!(text.contains("  Font.Style = [fsBold]\n"));
    assert!(
        !text.contains("ParentColor"),
        "defaults are omitted:\n{text}"
    );
    assert!(text.contains("    OnClick = OkButtonClick\n"));
    assert!(text.contains("    Action = SaveAction\n"));
    assert!(text.contains("    AnchorSideLeft.Control = NameLabel\n"));
    assert!(text.contains("      'beta'#13#10'gamma'\n"));
    assert!(text.contains("  object Actions: ActionList\n    object SaveAction: Action\n"));

    // Load the written text into a second application and compare.
    let mut app2 = App::headless();
    app2.methods.register::<()>("OkButtonClick", |_, _, _| {});
    app2.methods.register::<()>("NameEditChange", |_, _, _| {});
    app2.methods
        .register::<()>("SaveActionExecute", |_, _, _| {});
    app2.methods
        .register::<CloseQueryArgs>("FormCloseQuery", |_, _, _| {});
    let report = ccl::rfm::load(&mut app2, &text).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let root = report.root.unwrap();
    let text2 = ccl::rfm::write(&app2, root);
    assert_eq!(text, text2);
}

#[test]
fn unknown_properties_and_methods_are_warnings_not_errors() {
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    let src = "object F: Form\n  LCLVersion = '3.0'\n  OnShow = Missing\n  object B: Button\n    Caption = 'x'\n    Bogus = 1\n  end\nend\n";
    let report = ccl::rfm::load_into(&mut app, form, src).unwrap();
    assert_eq!(report.warnings.len(), 3, "{:?}", report.warnings);
    assert!(report.warnings.iter().any(|w| w.contains("LCLVersion")));
    assert!(report.warnings.iter().any(|w| w.contains("Missing")));
    assert!(app.find::<Button>(form.id(), "B").is_some());
    let err = ccl::rfm::load(&mut app, "object X: TNoSuchClass\nend\n").unwrap_err();
    assert!(matches!(err, ccl::rfm::RfmError::UnknownClass { .. }));
    let err = ccl::rfm::load(&mut app, "object X: Form\n  Caption = \nend\n").unwrap_err();
    assert!(
        matches!(err, ccl::rfm::RfmError::Syntax { line: 2, .. }),
        "{err}"
    );
    assert!(err.to_string().contains("missing value"), "{err}");
}

#[test]
fn assign_copies_properties() {
    use ccl::reflect::Reflect;
    let mut src = Panel::default();
    src.set_caption("Source");
    src.set_bevel_inner(BevelKind::Lowered);
    src.font_mut().size = 14;
    let mut dst = Panel::default();
    assert_ne!(dst.caption(), "Source", "the target starts different");
    dst.assign_from(&src);
    assert_eq!(dst.caption(), "Source");
    assert_eq!(dst.bevel_inner(), BevelKind::Lowered);
    assert_eq!(dst.font().size, 14, "sub-objects are assigned too");
}

#[test]
fn forms_written_with_delphi_t_names_still_load_and_are_written_without() {
    let mut app = App::headless();
    let text = "object Form1: TForm\n  Caption = 'Old'\n  object Button1: TButton\n    Caption = 'OK'\n  end\nend\n";
    let form = ccl::rfm::load(&mut app, text).unwrap();
    let id = form.root.unwrap();
    assert!(app.find::<Button>(id, "Button1").is_some());
    let out = ccl::rfm::write(&app, id);
    assert!(
        out.starts_with("object Form1: Form\n") && out.contains("object Button1: Button\n"),
        "{out}"
    );
    assert!(
        ccl::component::same_class("TDBGrid", "DBGrid")
            && ccl::component::modern_class_name("Timer") == "Timer"
    );
}

// ---- visual form inheritance -------------------------------------------

const ANCESTOR: &str = "object Form1: Form\n  Caption = 'Form1'\n  Width = 400\n  object Panel1: Panel\n    Left = 8\n    Top = 8\n    object Label1: Label\n      Caption = 'In the panel'\n    end\n  end\n  object Button1: Button\n    Left = 8\n    Top = 100\n    Caption = 'OK'\n    Hint = 'Press it'\n    OnClick = Button1Click\n  end\nend\n";

#[test]
fn an_inherited_form_is_its_ancestor_with_the_differences_applied() {
    let mut app = App::headless();
    let delta = "inherited Form2: Form1\n  Caption = 'Form2'\n  inherited Button1: Button\n    Caption = 'Next'\n    Hint = ''\n    OnClick = nil\n  end\n  object Edit1: Edit\n    Left = 8\n    Top = 140\n  end\n  inherited Label1: Label\n  end\nend\n";
    let r = ccl::rfm::load_inherited(&mut app, &[ANCESTOR, delta]).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let f = r.root.unwrap();
    assert_eq!(app.get_dyn(f).unwrap().name(), "Form2");
    assert_eq!(
        app.get_dyn(f).unwrap().get_prop("Caption"),
        Some(Value::Str("Form2".into()))
    );
    assert_eq!(
        app.get_dyn(f).unwrap().get_prop("Width"),
        Some(Value::Int(400)),
        "inherited"
    );
    let b = app.find::<Button>(f, "Button1").unwrap();
    assert_eq!(app[b].caption(), "Next");
    assert_eq!(
        app.control(b).unwrap().ctl().bounds().top,
        100,
        "the ancestor's Top stays"
    );
    assert_eq!(
        app.get_dyn(b.id()).unwrap().get_prop("Hint"),
        Some(Value::Str(String::new())),
        "reset to the class default"
    );
    assert_eq!(
        app.get_dyn(b.id()).unwrap().get_prop("OnClick"),
        Some(Value::Method(None)),
        "nil clears the ancestor's handler"
    );
    assert!(
        app.find::<Edit>(f, "Edit1").is_some(),
        "added by the descendant"
    );
    // Label1 moved out of the panel onto the form.
    let l = app.find::<Label>(f, "Label1").unwrap();
    assert_eq!(app.control(l).unwrap().ctl().parent(), Some(f));
    assert_eq!(app[l].caption(), "In the panel");
    assert!(app.find::<Panel>(f, "Panel1").is_some());
    // Written out whole, it is an ordinary form.
    let out = ccl::rfm::write(&app, f);
    assert!(
        out.starts_with("object Form2: Form\n")
            && out.contains("Caption = 'Next'")
            && out.contains("object Edit1: Edit"),
        "{out}"
    );
}

#[test]
fn inheritance_chains_and_ancestor_changes_flow_into_descendants() {
    let mut app = App::headless();
    let form2 =
        "inherited Form2: Form1\n  inherited Button1: Button\n    Caption = 'Two'\n  end\nend\n";
    let form3 = "inherited Form3: Form2\n  Caption = 'Three'\n  object Memo1: Memo\n  end\nend\n";
    let f = ccl::rfm::load_inherited(&mut app, &[ANCESTOR, form2, form3])
        .unwrap()
        .root
        .unwrap();
    assert_eq!(app.get_dyn(f).unwrap().name(), "Form3");
    assert_eq!(
        app[app.find::<Button>(f, "Button1").unwrap()].caption(),
        "Two"
    );
    assert!(app.find::<Memo>(f, "Memo1").is_some() && app.find::<Label>(f, "Label1").is_some());
    // The ancestor changes: what the descendant does not override follows.
    let changed = ANCESTOR
        .replace("Hint = 'Press it'", "Hint = 'Changed'")
        .replace("Width = 400", "Width = 500");
    let g = ccl::rfm::load_inherited(&mut app, &[&changed, form2])
        .unwrap()
        .root
        .unwrap();
    let b = app.find::<Button>(g, "Button1").unwrap();
    assert_eq!(
        app.get_dyn(b.id()).unwrap().get_prop("Hint"),
        Some(Value::Str("Changed".into()))
    );
    assert_eq!(app[b].caption(), "Two", "the override stays");
    assert_eq!(app.control(g).unwrap().ctl().bounds().width(), 500);
}

#[test]
fn a_descendant_alone_does_not_load_and_says_why() {
    let mut app = App::headless();
    let e = ccl::rfm::load(&mut app, "inherited Form2: Form1\nend\n").unwrap_err();
    assert!(e.to_string().contains("load_inherited"), "{e}");
    assert!(
        ccl::rfm::check_syntax("inherited Form2: Form1\n  inherited Button1: Button\n  end\nend\n")
            .is_ok()
    );
    assert!(ccl::rfm::load_inherited(&mut app, &[]).is_err());
}

mod inherit_base {
    use ccl::prelude::*;
    ccl::form! {
        pub InhBase in "inherit_base.rfm" {
            Button1: Button,
        }
    }
}

mod inherit_child {
    use ccl::prelude::*;
    ccl::form! {
        pub InhChild in "inherit_child.rfm" inherits super::inherit_base::InhBase {
            Button1: Button,
            Edit1: Edit,
        }
    }
}

#[test]
fn an_inherited_form_struct_loads_its_ancestor_and_runs_the_ancestor_s_handlers() {
    use inherit_base::InhBase;
    use inherit_child::InhChild;
    let mut app = App::headless();
    let mut texts = Vec::new();
    InhChild::rfm_texts(&mut texts);
    assert_eq!(texts.len(), 2);
    assert!(texts[0].starts_with("object InhBase") && texts[1].starts_with("inherited InhChild"));
    // The ancestor's handler, written for the ancestor's view, runs on the
    // descendant's Button1: the view finds its components by name.
    let seen = Rc::new(RefCell::new(String::new()));
    let s = seen.clone();
    app.methods.register_form(
        "Button1Click",
        move |v: &mut InhBase, sender: &mut Button, _: &mut ()| {
            let form = v.controls().form;
            *s.borrow_mut() = v
                .get_dyn(form)
                .map(|c| c.name().to_string())
                .unwrap_or_default();
            sender.set_caption("Clicked");
        },
    );
    let f = InhChild::create(&mut app).unwrap();
    assert_eq!(app.get_dyn(f).unwrap().name(), "InhChild");
    assert_eq!(
        app.get_dyn(f).unwrap().get_prop("Caption"),
        Some(Value::Str("Child".into()))
    );
    let b = app.find::<Button>(f, "Button1").unwrap();
    assert_eq!(app[b].caption(), "Next");
    assert!(app.find::<Edit>(f, "Edit1").is_some());
    app.click(b);
    assert_eq!(*seen.borrow(), "InhChild");
    assert_eq!(app[b].caption(), "Clicked");
    // The ancestor's own form still loads alone.
    let base = InhBase::create(&mut app).unwrap();
    assert_eq!(
        app[app.find::<Button>(base, "Button1").unwrap()].caption(),
        "OK"
    );
}

/// The designer's text carries a non-visual component's place on the form
/// (`DesignInfo`, as Delphi's DFM carries `Left` and `Top`), so undo and
/// save keep the boxes where they were put; a program's form file does not.
#[test]
fn the_designers_text_keeps_a_non_visual_components_place() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let t = app.create::<Timer>(Some(f.id()));
    app.get_dyn_mut(t.id()).unwrap().base_mut().set_name("Tick");
    app.get_dyn_mut(t.id())
        .unwrap()
        .base_mut()
        .set_design_position(Point::new(24, 56));
    let plain = ccl::rfm::write(&app, f.id());
    assert!(
        !plain.contains("DesignInfo"),
        "a program's form file does not carry it:\n{plain}"
    );
    let designed = ccl::rfm::write_designed(&app, f.id());
    assert!(designed.contains("DesignInfo = "), "{designed}");
    // A button has its own Left and Top: no design info.
    let b = app.create_control::<Button>(Some(f.id()), f.id());
    app.get_dyn_mut(b.id()).unwrap().base_mut().set_name("Go");
    assert_eq!(
        ccl::rfm::write_designed(&app, f.id())
            .matches("DesignInfo")
            .count(),
        1
    );
    // Loaded again, the timer is where it was.
    let mut app2 = App::headless();
    let f2 = app2.create_form::<Form>();
    ccl::rfm::load_into(&mut app2, f2.id(), &designed).unwrap();
    let t2 = app2.find::<Timer>(f2.id(), "Tick").unwrap();
    assert_eq!(
        app2.get_dyn(t2.id()).unwrap().base().design_position(),
        Point::new(24, 56)
    );
}
