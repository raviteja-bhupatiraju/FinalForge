//! Python4Rust with the Python installed on this machine (ignored by
//! default: needs one installed): the engine loads, output reaches the memo, functions,
//! variables and the form wrapper work both ways, events take Python
//! handlers, and errors come back with their tracebacks.

use ccl::prelude::*;
use ccl::reflect::Value;
use ccl::widgetsets::text::TextWidgetset;
use python4rust::*;

fn set(app: &mut App, id: impl Into<ccl::component::ComponentId>, prop: &str, v: Value) {
    app.get_dyn_mut(id.into())
        .unwrap()
        .set_path(prop, v)
        .unwrap();
}

#[test]
#[ignore = "external: Python installed on this machine"]
fn python_drives_the_form_and_the_form_drives_python() {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    register_classes(&mut app.classes);
    let form = app.create_form::<Form>();
    let f = form.id();
    let memo = app.create_named::<Memo>(Some(f), "Output");
    app.set_parent(memo.id(), Some(f));
    let edit = app.create_named::<Edit>(Some(f), "Edit1");
    app.set_parent(edit.id(), Some(f));
    let button = app.create_named::<Button>(Some(f), "Button1");
    app.set_parent(button.id(), Some(f));
    let io = app.create_named::<PythonGUIInputOutput>(Some(f), "PythonIO");
    set(&mut app, io, "Output", Value::Ref(Some(memo.id())));
    let engine = app.create_named::<PythonEngine>(Some(f), "PythonEngine1");
    set(&mut app, engine, "IO", Value::Ref(Some(io.id())));
    set(
        &mut app,
        engine,
        "InitScript",
        Value::List(vec![
            "import demo".into(),
            "print('init', demo.__doc__)".into(),
        ]),
    );
    let module = app.create_named::<PythonModule>(Some(f), "Demo");
    set(&mut app, module, "ModuleName", Value::Str("demo".into()));
    set(
        &mut app,
        module,
        "DocString",
        Value::List(vec!["The demo module".into()]),
    );
    let add = app.create_named::<PythonFunction>(Some(f), "AddFunction");
    set(&mut app, add, "Module", Value::Ref(Some(module.id())));
    set(&mut app, add, "FunctionName", Value::Str("add".into()));
    app[add].on_execute.set(|_, _, a: &mut PyCallArgs| {
        let x = a.arg(0, "x").and_then(PyValue::as_i64).unwrap_or(0);
        let y = a.arg(1, "y").and_then(PyValue::as_i64).unwrap_or(0);
        if y == 13 {
            a.error = Some("13 is unlucky".into());
        }
        a.result = Some(PyValue::Int(x + y));
    });
    let var = app.create_named::<PythonRustVar>(Some(f), "Counter");
    set(&mut app, var, "Module", Value::Ref(Some(module.id())));
    set(&mut app, var, "VarName", Value::Str("counter".into()));
    let changes = std::rc::Rc::new(std::cell::Cell::new(0));
    let c2 = changes.clone();
    app[var].on_change.set(move |_, _, _| c2.set(c2.get() + 1));
    let wrapper = app.create_named::<PyRustWrapper>(Some(f), "Wrapper");
    set(&mut app, wrapper, "Module", Value::Ref(Some(module.id())));

    python4rust::load(&mut app).unwrap();
    eprintln!("Python {} from {:?}", version(), library());
    let lines = |app: &App| app[memo].lines().to_vec();
    assert!(
        lines(&app).iter().any(|l| l == "init The demo module"),
        "{:?}",
        lines(&app)
    );

    // A Rust function, with keywords and errors.
    exec_string(&mut app, "print(demo.add(2, y=3))").unwrap();
    assert_eq!(lines(&app).last().map(String::as_str), Some("5"));
    let e = exec_string(&mut app, "demo.add(1, 13)").unwrap_err();
    assert!(
        e.kind == "RuntimeError"
            && e.message.contains("unlucky")
            && e.traceback.contains("Traceback"),
        "{e:?}"
    );
    assert!(
        lines(&app)
            .iter()
            .any(|l| l.contains("RuntimeError: 13 is unlucky")),
        "the traceback goes to the IO too"
    );

    // EXT-11: output of another Python thread reaches the memo, with no error.
    exec_string(&mut app, "import threading\nt = threading.Thread(target=lambda: print('from thread'))\nt.start()\nt.join()\nprint('done')").unwrap();
    assert!(
        lines(&app).iter().any(|l| l == "from thread"),
        "{:?}",
        lines(&app)
    );
    assert!(lines(&app).iter().any(|l| l == "done"), "{:?}", lines(&app));

    // A variable, set from Python, read back from Rust.
    exec_string(
        &mut app,
        "demo.counter.Value = 41\ndemo.counter.Value = demo.counter.Value + 1",
    )
    .unwrap();
    assert_eq!(app[var].data, Some(PyValue::Int(42)));
    assert_eq!(changes.get(), 2);

    // The form: properties, owned components, a handler, a new control.
    exec_string(
        &mut app,
        "f = demo.MainForm\nf.Edit1.Text = 'from Python'\nf.Caption = 'Py ' + f.ClassName",
    )
    .unwrap();
    assert_eq!(app[edit].text(), "from Python");
    assert!(app.form(f).unwrap().caption().starts_with("Py "));
    assert_eq!(
        eval_string(
            &mut app,
            "[c.Name for c in demo.MainForm if c.Name.startswith('Edit')]"
        )
        .unwrap(),
        PyValue::List(vec![PyValue::Str("Edit1".into())])
    );
    exec_string(&mut app, "def clicked(Sender):\n    demo.MainForm.Edit1.Text = 'clicked ' + Sender.Name\ndemo.MainForm.Button1.OnClick = clicked").unwrap();
    app.click(button.id());
    assert_eq!(app[edit].text(), "clicked Button1");
    exec_string(&mut app, "b = demo.CreateComponent('Button', demo.MainForm, 'PyButton', Caption='Made in Python', Left=10)").unwrap();
    let made = app.find_component(f, "PyButton").expect("the new button");
    assert_eq!(
        app.get_dyn(made).unwrap().get_path("Caption"),
        Some(Value::Str("Made in Python".into()))
    );

    // Values both ways.
    assert_eq!(
        eval_string(&mut app, "{'a': [1, 2.5, None, True]}").unwrap(),
        PyValue::Dict(vec![(
            "a".into(),
            PyValue::List(vec![
                PyValue::Int(1),
                PyValue::Float(2.5),
                PyValue::None,
                PyValue::Bool(true)
            ])
        )])
    );
    assert!(exec_string(&mut app, "1/0").unwrap_err().kind == "ZeroDivisionError");
}
