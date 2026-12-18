//! Designer events: handler stubs, names and the event drop-down.

use ccl::prelude::*;
use final_forge::designer::codegen;

/// Every event of every palette class gets a stub whose argument type is
/// the one the `.rfm` loader binds with.
#[test]
fn every_palette_event_gets_the_right_argument_type() {
    final_forge::register_languages();
    let app = App::headless();
    let mut wrong = Vec::new();
    for class in final_forge::designer::ide::palette_classes() {
        let Some(c) = app.classes.construct(&class) else {
            continue;
        };
        for p in c
            .prop_list()
            .into_iter()
            .filter(|p| p.kind == ccl::reflect::PropKind::Event)
        {
            let args = codegen::event_args_type_for(&app, &class, p.name);
            if args == codegen::event_args_type(p.name) && args == "()" {
                // Could be a guess; check it binds.
                let mut table = ccl::MethodTable::new();
                table.register::<()>("X", |_, _, _| {});
                let mut c = app.classes.construct(&class).unwrap();
                if c.bind_event(p.name, table.handler("X").unwrap()).is_err() {
                    wrong.push(format!("{class}.{}", p.name));
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "events with an unknown argument type: {wrong:?}"
    );
    assert_eq!(
        codegen::event_args_type_for(&app, "TreeView", "OnChange"),
        "ccl::comctrls::TreeNodeArgs"
    );
    assert_eq!(
        codegen::event_args_type_for(&app, "UpDown", "OnClick"),
        "ccl::comctrls::UpDownClickArgs"
    );
    assert_eq!(
        codegen::event_args_type_for(&app, "Button", "OnClick"),
        "()"
    );
}

/// A handler is found however its name is spelled: the function's
/// (`button1_click`) or Delphi's (`Button1Click`, older forms).
#[test]
fn handler_names_match_without_case_or_underscores() {
    final_forge::register_languages();
    let mut app = App::headless();
    app.methods.register::<()>("Button1Click", |_, _, _| {});
    assert!(
        app.methods.handler("button1_click").is_some()
            && app.methods.handler("BUTTON1CLICK").is_some()
    );
    assert!(app.methods.handler("button2_click").is_none());
    let mut form = ccl::forms::Form::default();
    assert!(
        form.bind_event("OnCreate", app.methods.handler("button1_click").unwrap())
            .is_ok()
    );
}

/// The event drop-down offers the handlers that fit: the form's and the
/// unit's (assigned or not), with the same arguments and a sender of the
/// component's class or any.
#[test]
fn the_event_drop_down_offers_compatible_handlers() {
    final_forge::register_languages();
    let mut app = App::headless();
    let form = app.create_form::<Form>().id();
    let mk = |app: &mut App, class: &str, name: &str| {
        let c = app.classes.construct(class).unwrap();
        let id = app.insert_boxed(c, Some(form));
        app.get_dyn_mut(id).unwrap().base_mut().set_name(name);
        app.set_parent(id, Some(form));
        id
    };
    let b1 = mk(&mut app, "Button", "Button1");
    let b2 = mk(&mut app, "Button", "Button2");
    let edit = mk(&mut app, "Edit", "Edit1");
    let tree = mk(&mut app, "TreeView", "TreeView1");
    app.get_dyn_mut(b1)
        .unwrap()
        .set_prop("OnClick", Value::Method(Some("button1_click".into())))
        .unwrap();
    let unit = "ccl::form! {\n    pub Form1 in \"unit1.rfm\" {}\n}\n\n#[ccl::handlers]\nimpl Form1 {\n    fn button1_click(&mut self, sender: &mut Button) {\n    }\n\n    /// Not assigned to anything yet.\n    fn any_click(&mut self, sender: &mut dyn Component) {\n    }\n\n    fn tree_change(&mut self, sender: &mut TreeView, args: &mut ccl::comctrls::TreeNodeArgs) {\n    }\n\n    #[handler(\"KeyHandler\")]\n    fn keys(&mut self, sender: &mut dyn Component, args: &mut KeyArgs) {\n    }\n}\n";
    let offered = |app: &App, id, event| {
        final_forge::designer::handler_candidates(app, form, id, event, Some(unit))
    };
    assert_eq!(
        offered(&app, b2, "OnClick"),
        ["", "any_click", "button1_click"]
    );
    // A handler of Buttons is not offered to an Edit; one of any sender is.
    assert_eq!(offered(&app, edit, "OnClick"), ["", "any_click"]);
    assert_eq!(offered(&app, edit, "OnKeyDown"), ["", "KeyHandler"]);
    assert_eq!(offered(&app, tree, "OnChange"), ["", "tree_change"]);
    // Without the unit: the form's own handlers.
    assert_eq!(
        final_forge::designer::handler_candidates(&app, form, b2, "OnClick", None),
        ["", "button1_click"]
    );
}
