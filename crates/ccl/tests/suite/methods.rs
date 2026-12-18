//! Method and event-argument reflection (`ccl::methods`, feature
//! `reflect-methods`): component methods called by name, every event's
//! arguments read and written by field, the paint-time canvas surface.
#![cfg(feature = "reflect-methods")]

use std::cell::RefCell;
use std::rc::Rc;

use ccl::bitmap::control_image;
use ccl::checklst::CheckListBox;
use ccl::comctrls::{ListView, PageControl, TreeView};
use ccl::extctrls::{PaintBox, Timer};
use ccl::grids::StringGrid;
use ccl::methods::{self, Arg, ArgsReflect, DynHandler, MethodError, PaintCanvas};
use ccl::prelude::*;

fn s(t: &str) -> Arg {
    Arg::Str(t.into())
}
fn i(n: i64) -> Arg {
    Arg::Int(n)
}

fn app_form() -> (App, ComponentId) {
    let mut app = App::headless();
    let f = app.create_form::<Form>().id();
    (app, f)
}

fn call(app: &mut App, id: impl Into<ComponentId>, m: &str, args: &[Arg]) -> Arg {
    let id = id.into();
    methods::call(app, id, m, args).unwrap_or_else(|e| panic!("{m}: {e}"))
}

#[test]
fn list_box_items_by_name() {
    let (mut app, f) = app_form();
    let lb = app.create_control::<ListBox>(Some(f), f);
    assert_eq!(call(&mut app, lb, "Add", &[s("beta")]), i(0));
    assert_eq!(call(&mut app, lb, "add", &[s("gamma")]), i(1));
    call(&mut app, lb, "Insert", &[i(0), s("alpha")]);
    assert_eq!(call(&mut app, lb, "Count", &[]), i(3));
    assert_eq!(call(&mut app, lb, "Item", &[i(1)]), s("beta"));
    assert_eq!(call(&mut app, lb, "IndexOf", &[s("gamma")]), i(2));
    assert_eq!(call(&mut app, lb, "IndexOf", &[s("delta")]), i(-1));
    call(&mut app, lb, "Delete", &[i(0)]);
    assert_eq!(app[lb].items().to_vec(), vec!["beta", "gamma"]);
    assert_eq!(
        call(&mut app, lb, "Items", &[]),
        Arg::List(vec!["beta".into(), "gamma".into()])
    );
    call(
        &mut app,
        lb,
        "SetItems",
        &[Arg::List(vec!["x".into(), "y".into()])],
    );
    assert_eq!(app[lb].count(), 2);
    call(&mut app, lb, "Clear", &[]);
    assert_eq!(app[lb].count(), 0);

    // Errors: no method, a wrong number or type of arguments, a bad index.
    assert!(matches!(
        methods::call(&mut app, lb.id(), "Frobnicate", &[]),
        Err(MethodError::NoMethod(_))
    ));
    assert!(matches!(
        methods::call(&mut app, lb.id(), "Add", &[]),
        Err(MethodError::BadArgs(_))
    ));
    assert!(matches!(
        methods::call(&mut app, lb.id(), "Item", &[s("x")]),
        Err(MethodError::BadArgs(_))
    ));
    assert!(matches!(
        methods::call(&mut app, lb.id(), "Item", &[i(5)]),
        Err(MethodError::Failed(_))
    ));
    // The component is back in the registry after every call.
    assert!(app.get::<ListBox>(lb).is_some());
}

#[test]
fn tables_come_from_the_class_and_controls_share_a_base() {
    let (mut app, f) = app_form();
    let lb = app.create_control::<ListBox>(Some(f), f);
    let b = app.create_control::<Button>(Some(f), f);
    let t = app.create::<Timer>(Some(f));
    assert_eq!(
        app.get_dyn(lb.id())
            .unwrap()
            .method_table()
            .map(|t| t.class),
        Some("ListBox")
    );
    // No table of its own: the controls' (and the components' under it).
    assert!(app.get_dyn(b.id()).unwrap().method_table().is_none());
    assert_eq!(
        methods::methods_of(app.get_dyn(b.id()).unwrap()).class,
        "Control"
    );
    assert_eq!(methods::methods_of(app.get_dyn(f).unwrap()).class, "Form");
    assert!(
        methods::methods_of(app.get_dyn(t.id()).unwrap())
            .find("FireNow")
            .is_some()
    );
    // Inherited: a list box can SetBounds and tell its class.
    call(&mut app, lb, "SetBounds", &[i(4), i(5), i(100), i(80)]);
    assert_eq!(
        call(&mut app, lb, "BoundsRect", &[]),
        Arg::Rect(Rect::new(4, 5, 104, 85))
    );
    assert_eq!(call(&mut app, b, "ClassName", &[]), s("Button"));
    assert_eq!(call(&mut app, lb, "Parent", &[]), Arg::Ref(Some(f)));
    // Signatures for binding generators.
    let sig: Vec<String> = methods::methods_of(app.get_dyn(lb.id()).unwrap())
        .all()
        .iter()
        .map(|m| m.signature())
        .collect();
    assert!(sig.contains(&"Add(text: Str): Int".to_string()), "{sig:?}");
    assert!(sig.contains(&"SetFocus(): Bool".to_string()), "{sig:?}");
}

#[test]
fn tree_view_nodes_by_name() {
    let (mut app, f) = app_form();
    let tv = app.create_control::<TreeView>(Some(f), f);
    let root = call(&mut app, tv, "AddNode", &[i(-1), s("Animals")])
        .as_int()
        .unwrap();
    let cat = call(&mut app, tv, "AddNode", &[i(root), s("Cat")])
        .as_int()
        .unwrap();
    let dog = call(&mut app, tv, "AddNode", &[i(root), s("Dog")])
        .as_int()
        .unwrap();
    call(&mut app, tv, "AddNode", &[i(-1), s("Plants")]);
    assert_eq!(call(&mut app, tv, "NodeCount", &[]), i(4));
    assert_eq!(call(&mut app, tv, "NodeChildCount", &[i(-1)]), i(2));
    assert_eq!(call(&mut app, tv, "NodeChildCount", &[i(root)]), i(2));
    assert_eq!(call(&mut app, tv, "NodeChild", &[i(root), i(1)]), i(dog));
    assert_eq!(call(&mut app, tv, "NodeParent", &[i(cat)]), i(root));
    assert_eq!(call(&mut app, tv, "NodeParent", &[i(root)]), i(-1));
    assert_eq!(call(&mut app, tv, "NodeLevel", &[i(dog)]), i(1));
    call(&mut app, tv, "SetNodeText", &[i(dog), s("Wolf")]);
    assert_eq!(call(&mut app, tv, "NodeText", &[i(dog)]), s("Wolf"));
    assert_eq!(call(&mut app, tv, "FindNode", &[s("Cat")]), i(cat));
    call(&mut app, tv, "Select", &[i(cat)]);
    assert_eq!(call(&mut app, tv, "Selected", &[]), i(cat));
    call(&mut app, tv, "Expand", &[i(root), Arg::Bool(true)]);
    assert_eq!(
        call(&mut app, tv, "NodeExpanded", &[i(root)]),
        Arg::Bool(true)
    );
    call(&mut app, tv, "DeleteNode", &[i(cat)]);
    assert_eq!(call(&mut app, tv, "NodeChildCount", &[i(root)]), i(1));
    assert!(matches!(
        methods::call(&mut app, tv.id(), "NodeText", &[i(cat)]),
        Err(MethodError::Failed(_))
    ));
}

#[test]
fn grids_memos_checklists_list_views_pages() {
    let (mut app, f) = app_form();
    let g = app.create_control::<StringGrid>(Some(f), f);
    call(&mut app, g, "SetColCount", &[i(3)]);
    call(&mut app, g, "SetRowCount", &[i(4)]);
    call(&mut app, g, "SetCell", &[i(1), i(2), s("x")]);
    assert_eq!(call(&mut app, g, "Cell", &[i(1), i(2)]), s("x"));
    assert_eq!(app[g].cell(1, 2), "x");
    call(
        &mut app,
        g,
        "SetRowStrings",
        &[i(3), Arg::List(vec!["a".into(), "b".into(), "c".into()])],
    );
    assert_eq!(
        call(&mut app, g, "ColStrings", &[i(2)]),
        Arg::List(vec!["".into(), "".into(), "".into(), "c".into()])
    );

    let m = app.create_control::<Memo>(Some(f), f);
    call(&mut app, m, "Append", &[s("one")]);
    call(&mut app, m, "Append", &[s("three")]);
    call(&mut app, m, "InsertLine", &[i(1), s("two")]);
    assert_eq!(
        call(&mut app, m, "Lines", &[]),
        Arg::List(vec!["one".into(), "two".into(), "three".into()])
    );
    assert_eq!(call(&mut app, m, "LineCount", &[]), i(3));

    let c = app.create_control::<CheckListBox>(Some(f), f);
    call(&mut app, c, "Add", &[s("a")]);
    call(&mut app, c, "Add", &[s("b")]);
    call(&mut app, c, "SetChecked", &[i(1), Arg::Bool(true)]);
    assert_eq!(call(&mut app, c, "Checked", &[i(1)]), Arg::Bool(true));
    assert_eq!(
        call(&mut app, c, "CheckedIndexes", &[]),
        Arg::List(vec!["1".into()])
    );

    let lv = app.create_control::<ListView>(Some(f), f);
    call(&mut app, lv, "AddColumn", &[s("Name"), i(80)]);
    call(&mut app, lv, "AddColumn", &[s("Age"), i(40)]);
    call(
        &mut app,
        lv,
        "AddItem",
        &[s("Ada"), Arg::List(vec!["36".into()])],
    );
    call(
        &mut app,
        lv,
        "AddItem",
        &[s("Grace"), Arg::List(vec!["85".into()])],
    );
    assert_eq!(call(&mut app, lv, "SubItem", &[i(1), i(1)]), s("85"));
    call(&mut app, lv, "SetSubItem", &[i(0), i(1), s("37")]);
    assert_eq!(app[lv].items()[0].sub_items, vec!["37"]);
    call(&mut app, lv, "Sort", &[i(0), Arg::Bool(true)]);
    assert_eq!(call(&mut app, lv, "Caption", &[i(0)]), s("Grace"));

    let pc = app.create_control::<PageControl>(Some(f), f);
    let p1 = call(&mut app, pc, "AddPage", &[s("One")]);
    call(&mut app, pc, "AddPage", &[s("Two")]);
    assert_eq!(call(&mut app, pc, "PageCount", &[]), i(2));
    assert_eq!(call(&mut app, pc, "Pages", &[i(0)]), p1);
    assert_eq!(
        call(&mut app, pc, "SelectPageIndex", &[i(1)]),
        Arg::Bool(true)
    );
    assert_eq!(call(&mut app, pc, "ActivePageIndex", &[]), i(1));
}

#[test]
fn timer_and_form_methods() {
    let (mut app, f) = app_form();
    let t = app.create::<Timer>(Some(f));
    let fired = Rc::new(RefCell::new(0));
    let k = fired.clone();
    app[t].on_timer.set(move |_, _, _| *k.borrow_mut() += 1);
    call(&mut app, t, "FireNow", &[]);
    assert_eq!(*fired.borrow(), 1);
    call(&mut app, t, "Stop", &[]);
    assert!(!app[t].enabled());
    call(&mut app, t, "Start", &[]);
    assert!(app[t].enabled());

    call(&mut app, f, "Show", &[]);
    assert!(app.is_showing(f));
    // Closing asks OnCloseQuery, bound as a dynamic handler that refuses.
    let comp = app.get_dyn_mut(f).unwrap();
    let ty = methods::bind_dyn(
        comp,
        "OnCloseQuery",
        &DynHandler::event(|_, _, a| a.set_field("can_close", &Arg::Bool(false)).unwrap()),
    )
    .unwrap();
    assert_eq!(ty, "CloseQueryArgs");
    assert_eq!(call(&mut app, f, "Close", &[]), Arg::Bool(false));
    assert!(app.is_showing(f));
}

#[test]
fn event_arguments_by_field() {
    let (mut app, f) = app_form();
    let tv = app.create_control::<TreeView>(Some(f), f);
    let a = call(&mut app, tv, "AddNode", &[i(-1), s("A")])
        .as_int()
        .unwrap();
    let b = call(&mut app, tv, "AddNode", &[i(-1), s("B")])
        .as_int()
        .unwrap();
    let log = Rc::new(RefCell::new(Vec::<String>::new()));

    // OnChanging (TreeChangingArgs): refuse moving to B.
    let l = log.clone();
    let h = DynHandler::event(move |_, sender, args| {
        let node = args.get_field("node").unwrap().as_int().unwrap();
        l.borrow_mut().push(format!(
            "{} {} node={node}",
            sender.name(),
            args.type_name()
        ));
        if node == b {
            args.set_field("allow", &Arg::Bool(false)).unwrap();
        }
        // A wrong field or a wrong type fails cleanly.
        assert!(args.get_field("nope").is_none());
        assert!(args.set_field("allow", &Arg::Str("maybe".into())).is_err());
    });
    app[tv].set_name("Tree");
    assert_eq!(
        methods::bind_dyn(app.get_dyn_mut(tv.id()).unwrap(), "OnChanging", &h).unwrap(),
        "TreeChangingArgs"
    );
    // OnChange (TreeNodeArgs).
    let l = log.clone();
    let h2 = DynHandler::event(move |_, _, args| {
        l.borrow_mut()
            .push(format!("change {:?}", args.get_field("node")))
    });
    assert_eq!(
        methods::bind_dyn(app.get_dyn_mut(tv.id()).unwrap(), "OnChange", &h2).unwrap(),
        "TreeNodeArgs"
    );

    call(&mut app, tv, "Select", &[i(a)]);
    call(&mut app, tv, "Select", &[i(b)]);
    assert_eq!(
        call(&mut app, tv, "Selected", &[]),
        i(a),
        "{:?}",
        log.borrow()
    );
    let log = log.borrow();
    assert!(
        log.contains(&format!("Tree TreeChangingArgs node={a}")),
        "{log:?}"
    );
    assert!(
        log.contains(&format!("change {:?}", Some(Arg::Int(a)))),
        "{log:?}"
    );
    assert!(
        log.contains(&format!("Tree TreeChangingArgs node={b}")),
        "{log:?}"
    );

    // Field lists for every argument type.
    let all = methods::args_types();
    assert!(all.len() > 100, "{}", all.len());
    let mouse = all.iter().find(|(n, _)| *n == "MouseArgs").unwrap();
    assert_eq!(
        mouse.1.iter().map(|(n, _)| *n).collect::<Vec<_>>(),
        vec!["button", "shift", "x", "y"]
    );
    // Plain field round trip on a value.
    let mut ma = MouseArgs {
        button: MouseButton::Right,
        shift: Default::default(),
        x: 1,
        y: 2,
    };
    ma.set_field("x", &Arg::Int(40)).unwrap();
    assert_eq!(ma.x, 40);
    assert_eq!(
        ma.get_field("button"),
        Some(Arg::Int(MouseButton::Right.ord() as i64))
    );
    let mut ka = KeyArgs {
        key: Some(VirtualKey(13)),
        shift: Default::default(),
    };
    assert_eq!(ka.get_field("key"), Some(Arg::Int(13)));
    ka.set_field("key", &Arg::Int(0)).unwrap();
    assert_eq!(ka.key, None);
}

#[test]
fn every_event_of_every_class_binds_a_dynamic_handler() {
    let mut classes = ccl::component::ClassRegistry::new();
    ccl::register_standard_classes(&mut classes);
    let h = DynHandler::event(|_, _, _| {});
    let mut missing = Vec::new();
    let mut events = 0;
    for name in classes.names().to_vec() {
        let mut c = classes.construct(&name).unwrap();
        for p in c.prop_list() {
            if p.kind != ccl::reflect::PropKind::Event {
                continue;
            }
            events += 1;
            match c.event_binding(p.name, &h) {
                Some(b) => c
                    .bind_event(p.name, (b.factory)())
                    .unwrap_or_else(|e| panic!("{name}.{}: {e}", p.name)),
                None => missing.push(format!("{name}.{}", p.name)),
            }
        }
    }
    missing.dedup();
    assert!(events > 300, "{events}");
    assert!(
        missing.is_empty(),
        "events without argument reflection: {missing:?}"
    );
}

#[test]
fn paint_handlers_draw_through_the_canvas_methods() {
    let (mut app, f) = app_form();
    app[f.typed::<Form>()].set_bounds(0, 0, 200, 120);
    let pb = app.create_control::<PaintBox>(Some(f), f);
    app[pb].set_bounds(0, 0, 100, 60);
    let seen = Rc::new(RefCell::new(String::new()));
    let k = seen.clone();
    let h = DynHandler::paint(move |app, sender, canvas, args| {
        let rect = args.get_field("rect").unwrap();
        let mut pc = PaintCanvas::new(app, canvas, Font::default());
        let c = &mut pc;
        methods::canvas_call(c, "SetBrush", &[Arg::Int(0xFF0000)]).unwrap();
        methods::canvas_call(c, "FillRect", &[rect.clone()]).unwrap();
        methods::canvas_call(c, "SetPen", &[Arg::Str("clBlue".into()), Arg::Int(1)]).unwrap();
        methods::canvas_call(
            c,
            "Line",
            &[Arg::Int(0), Arg::Int(50), Arg::Int(99), Arg::Int(50)],
        )
        .unwrap();
        let w = methods::canvas_call(c, "TextWidth", &[Arg::Str("Hello".into())]).unwrap();
        methods::canvas_call(
            c,
            "TextOut",
            &[Arg::Int(4), Arg::Int(4), Arg::Str("Hello".into())],
        )
        .unwrap();
        assert!(methods::canvas_call(c, "Nope", &[]).is_err());
        *k.borrow_mut() = format!(
            "{} {} {:?} w>0:{}",
            sender.name(),
            args.type_name(),
            rect,
            w.as_int().unwrap() > 0
        );
    });
    app[pb].set_name("Box");
    assert_eq!(
        methods::bind_dyn(app.get_dyn_mut(pb.id()).unwrap(), "OnPaint", &h).unwrap(),
        "PaintArgs"
    );
    let img = control_image(&app, f);
    assert_eq!(
        *seen.borrow(),
        "Box PaintArgs Rect(Rect { left: 0, top: 0, right: 100, bottom: 60 }) w>0:true"
    );
    let px = |x, y| img.pixel(x, y) & 0xFFFFFF;
    assert_eq!(px(90, 20), 0xFF0000, "the brush filled the box");
    assert_eq!(px(90, 50), 0x0000FF, "the pen drew the line");
    assert_ne!(px(150, 20), 0xFF0000, "outside the box");
}

#[test]
fn methods_are_registered_by_name_for_rfm_loading() {
    let mut app = App::headless();
    let clicks = Rc::new(RefCell::new(0));
    let k = clicks.clone();
    // A probe component of the event's class makes the typed handler.
    let probe = <Button as Default>::default();
    let b = probe.event_binding(
        "OnClick",
        &DynHandler::event(move |_, _, a| {
            assert_eq!(a.type_name(), "()");
            *k.borrow_mut() += 1;
        }),
    );
    let b = b.unwrap();
    assert_eq!(b.args_type, "()");
    app.methods
        .register_erased("Button1Click", b.factory.clone());
    let f = ccl::rfm::load(
        &mut app,
        "object F: Form\n  object Button1: Button\n    OnClick = Button1Click\n  end\nend\n",
    )
    .unwrap()
    .root
    .unwrap();
    let btn = app.find_component(f, "Button1").unwrap();
    app.click(btn);
    assert_eq!(*clicks.borrow(), 1);
}
