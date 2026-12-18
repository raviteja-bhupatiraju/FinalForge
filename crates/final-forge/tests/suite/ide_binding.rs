//! The designer's binding workflow: the Bind dialog, bound rows in the
//! Object Inspector, removing a binding, dataset fields dropped on the
//! form, the Structure view's "Bindings" node and the bindings overview.

use ccl::prelude::*;
use ccl::reflect::Value;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::DesignSurface;
use final_forge::designer::bindings::{self, BindSpec};
use final_forge::designer::ide::Ide;
use final_forge::designer::propgrid::{build_rows, describe};

const FORM: &str = "object Form1: Form
  Caption = 'People'
  object Edit1: Edit
    Left = 16
    Top = 16
  end
  object ListBox1: ListBox
    Left = 200
    Top = 16
  end
  object People: MemDataSet
    FieldDefs = <
      item
        Name = 'name'
      end
      item
        Name = 'age'
        DataType = ftInteger
      end
      item
        Name = 'member'
        DataType = ftBoolean
      end
      item
        Name = 'price'
        DataType = ftFloat
      end
      item
        Name = 'notes'
        DataType = ftMemo
      end
      item
        Name = 'photo'
        DataType = ftBlob
      end>
  end
  object PeopleSource: DataSource
    DataSet = People
  end
  object Orders: MemDataSet
    FieldDefs = <
      item
        Name = 'total'
        DataType = ftFloat
      end>
  end
end
";

/// A host form with the designed form loaded from [`FORM`].
fn setup() -> (App, ComponentId, Handle<DesignSurface>) {
    let mut app = App::headless();
    let host = app.create_form::<Form>();
    app.control_mut(host).unwrap().ctl_mut().set_size(700, 500);
    let root = app.create::<Form>(None);
    app.get_mut::<Form>(root)
        .unwrap()
        .form
        .ctl
        .base
        .set_name("Form1");
    app.get_mut::<Form>(root)
        .unwrap()
        .form
        .ctl
        .set_bounds(20, 30, 500, 400);
    app.embed_form(root.id(), host.id());
    let surface = app.create::<DesignSurface>(Some(host.id()));
    app.set_parent(surface.id(), Some(host.id()));
    DesignSurface::attach(&mut app, surface, root.id());
    app.show_form(host);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.restore(app, FORM).unwrap());
    (app, root.id(), surface)
}

fn find(app: &App, root: ComponentId, name: &str) -> ComponentId {
    app.find_component(root, name)
        .unwrap_or_else(|| panic!("no {name}"))
}

fn prop(app: &App, id: ComponentId, name: &str) -> Value {
    app.get_dyn(id)
        .unwrap()
        .get_prop(name)
        .unwrap_or(Value::Nil)
}

fn reference(app: &App, id: ComponentId, name: &str) -> String {
    prop(app, id, name)
        .as_ref()
        .flatten()
        .and_then(|r| app.get_dyn(r))
        .map(|c| c.name().to_string())
        .unwrap_or_default()
}

fn tree(app: &App, root: ComponentId) -> Vec<String> {
    final_forge::designer::inspector::tree(app, root)
        .iter()
        .map(|r| format!("{}{}", "  ".repeat(r.depth), r.name))
        .collect()
}

#[test]
fn bind_dialog_creates_and_edits_a_binding() {
    let (mut app, root, surface) = setup();
    let edit = find(&app, root, "Edit1");
    let d = bindings::bind_dialog(&mut app, root, edit, "Text", None);
    // Data sources first; neither the target nor bindings.
    let sources = d.source_items(&app);
    assert_eq!(
        &sources[..3],
        ["People", "PeopleSource", "Orders"],
        "{sources:?}"
    );
    assert!(
        sources.contains(&"Form1".to_string())
            && sources.contains(&"ListBox1".to_string())
            && !sources.contains(&"Edit1".to_string()),
        "{sources:?}"
    );
    assert_eq!(
        d.spec(&app).source,
        "People",
        "a data source is picked to start with"
    );
    assert_eq!(d.spec(&app).mode, "bmTwoWay");
    // A data source offers its dataset's fields; any component its paths.
    d.set_source(&mut app, "PeopleSource");
    let paths = d.path_items(&app);
    for f in ["name", "age", "member", "price"] {
        assert!(paths.contains(&f.to_string()), "{f} not in {paths:?}");
    }
    d.set_source(&mut app, "Form1");
    assert!(d.path_items(&app).contains(&"Caption".to_string()));
    d.set_source(&mut app, "PeopleSource");
    d.set_path(&mut app, "{name} ({age})");
    d.set_mode(&mut app, "bmOneWay");
    d.set_format(&mut app, "");
    app.click(d.ok);
    assert_eq!(app.modal_result(d.form), Some(ModalResult::Ok));
    let b = bindings::finish_bind_dialog(&mut app, &d, surface.id(), "Text").unwrap();
    app.destroy(d.form);

    assert_eq!(app.get_dyn(b).unwrap().name(), "BindEdit1Text");
    assert_eq!(app.get_dyn(b).unwrap().class_name(), "Binding");
    assert_eq!(app.get_dyn(b).unwrap().owner(), Some(root));
    assert_eq!(reference(&app, b, "Source"), "PeopleSource");
    assert_eq!(reference(&app, b, "Target"), "Edit1");
    assert_eq!(prop(&app, b, "SourcePath").to_text(), "{name} ({age})");
    assert_eq!(prop(&app, b, "TargetProperty").to_text(), "Text");
    assert_eq!(prop(&app, b, "Mode").to_text(), "bmOneWay");
    assert!(app.get::<DesignSurface>(surface).unwrap().designer.modified);
    let text = app.get::<DesignSurface>(surface).unwrap().snapshot(&app);
    assert!(
        text.contains("object BindEdit1Text: Binding")
            && text.contains("SourcePath = '{name} ({age})'")
            && text.contains("Target = Edit1"),
        "{text}"
    );
    assert_eq!(
        bindings::binding_name(&app, root, edit, "Text"),
        "BindEdit1Text2"
    );
    assert_eq!(
        bindings::binding_name(&app, root, edit, "Font.Size"),
        "BindEdit1FontSize"
    );

    // Edit Binding...: the same dialog, filled in; OK changes it.
    let d = bindings::bind_dialog(&mut app, root, edit, "Text", Some(b));
    assert_eq!(
        d.spec(&app),
        BindSpec {
            source: "PeopleSource".into(),
            path: "{name} ({age})".into(),
            mode: "bmOneWay".into(),
            format: String::new()
        }
    );
    d.set_path(&mut app, "price");
    d.set_mode(&mut app, "bmTwoWay");
    d.set_format(&mut app, "{0:N2}");
    let again = bindings::finish_bind_dialog(&mut app, &d, surface.id(), "Text").unwrap();
    app.destroy(d.form);
    assert_eq!(again, b, "the binding is changed, not added");
    assert_eq!(bindings::form_bindings(&app, root).len(), 1);
    assert_eq!(prop(&app, b, "SourcePath").to_text(), "price");
    assert_eq!(prop(&app, b, "FormatString").to_text(), "{0:N2}");

    // A source that is not there is refused, nothing changes.
    let e = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_binding(
                app,
                edit,
                "Hint",
                &BindSpec {
                    source: "Nope".into(),
                    ..Default::default()
                },
            )
        })
        .unwrap();
    assert!(e.unwrap_err().contains("Nope"));
    assert_eq!(bindings::form_bindings(&app, root).len(), 1);

    // Undo: back to the first binding, then to none.
    assert!(
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app))
            .unwrap()
    );
    let b = find(&app, root, "BindEdit1Text");
    assert_eq!(prop(&app, b, "SourcePath").to_text(), "{name} ({age})");
    assert!(
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app))
            .unwrap()
    );
    assert!(bindings::form_bindings(&app, root).is_empty());
}

#[test]
fn bound_rows_are_marked_and_a_binding_is_removed() {
    let (mut app, root, surface) = setup();
    let edit = find(&app, root, "Edit1");
    let spec = BindSpec {
        source: "PeopleSource".into(),
        path: "name".into(),
        mode: "bmOneWay".into(),
        format: String::new(),
    };
    let b = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_binding(app, edit, "Text", &spec)
        })
        .unwrap()
        .unwrap();
    let rows = build_rows(&app, edit, false, &Default::default());
    let text = rows.iter().find(|r| r.path == "Text").unwrap();
    assert_eq!(
        text.bound.as_deref(),
        Some("PeopleSource.name -> Edit1.Text (OneWay)")
    );
    assert!(
        describe(text).1.starts_with("Bound: PeopleSource.name"),
        "{:?}",
        describe(text)
    );
    assert!(
        rows.iter()
            .filter(|r| r.path != "Text")
            .all(|r| r.bound.is_none())
    );
    assert_eq!(bindings::binding_for(&app, edit, "text"), Some(b));
    assert_eq!(
        bindings::bound_properties(&app, edit),
        vec![("Text".to_string(), b)]
    );

    // Not on the form's surface: in the Structure view, under Bindings.
    let names = tree(&app, root);
    let at = names
        .iter()
        .position(|n| n == "  Bindings")
        .expect("a Bindings node");
    assert_eq!(names[at + 1], "    BindEdit1Text");
    assert!(names.iter().any(|n| n == "  People") && names.iter().any(|n| n == "  PeopleSource"));
    let rows = final_forge::designer::inspector::tree(&app, root);
    assert!(final_forge::designer::inspector::is_group_row(&rows[at]) && rows[at].id == root);
    assert_eq!(
        app.get_dyn(b).unwrap().base().design_position(),
        Point::default()
    );

    // Remove Binding: one undo step.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.remove_binding(app, b))
        .unwrap()
        .unwrap();
    assert!(bindings::form_bindings(&app, root).is_empty());
    let rows = build_rows(&app, edit, false, &Default::default());
    assert!(rows.iter().all(|r| r.bound.is_none()));
    assert!(!tree(&app, root).iter().any(|n| n.trim() == "Bindings"));
    assert!(
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app))
            .unwrap()
    );
    let edit = find(&app, root, "Edit1");
    assert!(
        build_rows(&app, edit, false, &Default::default())
            .iter()
            .any(|r| r.path == "Text" && r.bound.is_some())
    );
    // Removing what is not a binding is refused.
    assert!(
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.remove_binding(app, edit))
            .unwrap()
            .is_err()
    );
}

#[test]
fn dropped_fields_get_a_label_a_control_and_a_binding() {
    let (mut app, root, surface) = setup();
    let people = find(&app, root, "People");
    let fields: Vec<String> = ["name", "age", "member", "price", "notes", "photo"]
        .map(String::from)
        .to_vec();
    let before = app.registry.owned_by(root).len();
    let drops = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.drop_fields(app, people, &fields, Point::new(16, 80))
        })
        .unwrap()
        .unwrap();
    assert_eq!(drops.len(), 6);
    let class = |app: &App, id: ComponentId| app.get_dyn(id).unwrap().class_name().to_string();
    let want = [
        ("Edit", "Text"),
        ("SpinEdit", "Value"),
        ("CheckBox", "Checked"),
        ("Edit", "Text"),
        ("Memo", "Lines"),
        ("Image", "Picture"),
    ];
    for (i, (d, (c, p))) in drops.iter().zip(want).enumerate() {
        assert_eq!(class(&app, d.control), c, "field {}", fields[i]);
        assert_eq!(prop(&app, d.binding, "TargetProperty").to_text(), p);
        assert_eq!(prop(&app, d.binding, "SourcePath").to_text(), fields[i]);
        // Through the data source the form has for the dataset.
        assert_eq!(reference(&app, d.binding, "Source"), "PeopleSource");
        assert_eq!(
            reference(&app, d.binding, "Target"),
            app.get_dyn(d.control).unwrap().name()
        );
        match d.label {
            Some(l) => assert_eq!(
                prop(&app, l, "Caption").to_text(),
                format!("{}:", fields[i])
            ),
            None => assert_eq!(c, "CheckBox"),
        }
        assert_eq!(app.control(d.control).unwrap().ctl().parent(), Some(root));
    }
    assert_eq!(prop(&app, drops[2].control, "Caption").to_text(), "member");
    assert_eq!(prop(&app, drops[5].binding, "Mode").to_text(), "bmOneWay");
    assert_eq!(prop(&app, drops[0].binding, "Mode").to_text(), "bmTwoWay");
    assert_eq!(
        app.get_dyn(drops[0].binding).unwrap().name(),
        "BindEdit2Text"
    );
    // One under the other.
    let top = |app: &App, id: ComponentId| app.control(id).unwrap().ctl().bounds().top;
    assert!(
        drops
            .windows(2)
            .all(|w| top(&app, w[0].control) < top(&app, w[1].control))
    );
    assert_eq!(app.registry.owned_by(root).len(), before + 6 + 5 + 6);
    assert_eq!(
        app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .selection()
            .len(),
        6
    );
    // One undo step.
    assert!(
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app))
            .unwrap()
    );
    assert_eq!(app.registry.owned_by(root).len(), before);

    // A dataset without a data source gets one.
    let orders = find(&app, root, "Orders");
    let d = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            let p = s.field_drop_point(app);
            s.drop_field(app, orders, "total", p)
        })
        .unwrap()
        .unwrap();
    let ds = reference(&app, d.binding, "Source");
    assert_eq!(ds, "DataSource1");
    let ds = find(&app, root, &ds);
    assert_eq!(reference(&app, ds, "DataSet"), "Orders");
    assert_eq!(class(&app, d.control), "Edit");
    assert!(
        app.control(d.control).unwrap().ctl().bounds().top > 16,
        "under the form's controls"
    );
    // Unknown fields are refused, nothing is left behind.
    let n = app.registry.owned_by(root).len();
    let e = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.drop_field(app, orders, "nope", Point::new(8, 8))
        })
        .unwrap();
    assert!(e.unwrap_err().contains("nope"));
    assert_eq!(app.registry.owned_by(root).len(), n);
    // The dataset's verbs offer it.
    let verbs = final_forge::designer::component_verbs(&app, orders);
    assert!(
        verbs.iter().any(|(c, _)| c == "Add Fields to Form..."),
        "{verbs:?}"
    );
    // The Binding pickers know the data source's fields.
    let sp = final_forge::designer::editors2::binding::candidates(&app, d.binding, "SourcePath")
        .unwrap();
    assert!(sp.contains(&"total".to_string()), "{sp:?}");
}

#[test]
fn bindings_overview_lists_every_binding() {
    let (mut app, root, surface) = setup();
    let edit = find(&app, root, "Edit1");
    let spec = BindSpec {
        source: "PeopleSource".into(),
        path: "name".into(),
        mode: String::new(),
        format: String::new(),
    };
    let b = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_binding(app, edit, "Text", &spec)
        })
        .unwrap()
        .unwrap();
    let spec = BindSpec {
        source: "Form1".into(),
        path: "Caption".into(),
        mode: "bmOneWay".into(),
        format: String::new(),
    };
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.add_binding(app, edit, "Hint", &spec)
    })
    .unwrap()
    .unwrap();
    // A list binding (its properties set by name, as far as it has them).
    let lb = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component(app, "ListBinding", Point::new(300, 300))
        })
        .flatten()
        .expect("ListBinding is registered");
    let list = find(&app, root, "ListBox1");
    let has = |app: &App, p: &str| app.get_dyn(lb).unwrap().has_prop(p);
    let mut props = vec![("Target".to_string(), "ListBox1".to_string())];
    let full = has(&app, "Source") && has(&app, "DisplayPath");
    if full {
        props.push(("Source".into(), "PeopleSource".into()));
        props.push(("DisplayPath".into(), "name".into()));
    }
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.set_properties(app, lb, &props))
        .unwrap()
        .unwrap();
    let lines: Vec<String> = bindings::overview(&app, root)
        .into_iter()
        .map(|(_, l)| l)
        .collect();
    assert_eq!(
        lines[..2],
        [
            "PeopleSource.name -> Edit1.Text (TwoWay)",
            "Form1.Caption -> Edit1.Hint (OneWay)"
        ]
    );
    if full {
        assert_eq!(lines[2], "PeopleSource[name] -> ListBox1 (list)");
    } else {
        assert!(lines[2].ends_with("-> ListBox1 (list)"), "{lines:?}");
    }
    // The list it fills shows as bound in the inspector.
    assert!(
        build_rows(&app, list, false, &Default::default())
            .iter()
            .any(|r| r.path == "Items" && r.bound.is_some())
    );
    let names = tree(&app, root);
    let at = names.iter().position(|n| n == "  Bindings").unwrap();
    assert_eq!(
        names[at + 1..],
        ["    BindEdit1Text", "    BindEdit1Hint", "    ListBinding1"]
    );

    // The dialog: the same lines; the line picked is the binding.
    let d = bindings::overview_dialog(&mut app, root);
    assert_eq!(bindings::overview_lines(&app, &d), lines);
    app.get_mut::<ListBox>(d.list).unwrap().set_item_index(0);
    assert_eq!(bindings::overview_pick(&app, &d), Some(b));
    app.destroy(d.form);
    // A form without bindings says so.
    for id in bindings::form_bindings(&app, root) {
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.remove_binding(app, id))
            .unwrap()
            .unwrap();
    }
    let d = bindings::overview_dialog(&mut app, root);
    assert_eq!(bindings::overview_lines(&app, &d).len(), 1);
    assert!(d.ids.is_empty() && bindings::overview_pick(&app, &d).is_none());
    app.destroy(d.form);
}

#[test]
fn bind_and_unbind_commands_mark_the_inspector_and_structure_tree() {
    final_forge::designer::ide::features::set_extra_features(None);
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    let cmd = |app: &mut App, line: &str| {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, line))
            .unwrap()
    };
    cmd(&mut app, "new Edit 16 16");
    let status = cmd(&mut app, "bind Text Form1 Caption bmOneWay");
    let root = app[ide].design_root.unwrap();
    assert_eq!(
        status,
        format!(
            "Bound: {}.Caption -> Edit1.Text (OneWay).",
            app.get_dyn(root).unwrap().name()
        )
    );
    let edit = app.find_component(root, "Edit1").unwrap();
    assert!(app.find_component(root, "BindEdit1Text").is_some());
    // The Properties grid marks the row; the Structure view has the node.
    let grid = app[ide].inspector.unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.refresh(app));
    assert_eq!(app[grid].targets(), [edit]);
    assert!(
        app[grid]
            .rows()
            .iter()
            .any(|r| r.path == "Text" && r.bound.is_some())
    );
    let structure = app[ide].structure.unwrap();
    let t = &app[structure];
    let texts: Vec<String> = t
        .items
        .iter_depth_first()
        .map(|(n, _)| t.items.get(n).unwrap().text.clone())
        .collect();
    assert!(
        texts.contains(&"Bindings".to_string())
            && texts.contains(&"BindEdit1Text: Binding".to_string()),
        "{texts:?}"
    );
    assert!(cmd(&mut app, "bindings").starts_with("1 binding"));
    assert_eq!(cmd(&mut app, "unbind Text"), "Text is no longer bound.");
    assert!(app.find_component(root, "BindEdit1Text").is_none());
    assert_eq!(cmd(&mut app, "unbind Text"), "Text is not bound.");
}

/// DESIGN-18: deleting a control takes its bindings; one undo brings both back.
#[test]
fn deleting_a_control_takes_its_bindings() {
    let (mut app, root, surface) = setup();
    let edit = find(&app, root, "Edit1");
    let spec = BindSpec {
        source: "PeopleSource".into(),
        path: "name".into(),
        mode: "bmOneWay".into(),
        format: String::new(),
    };
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.add_binding(app, edit, "Text", &spec).unwrap();
        s.select_one(app, edit);
        s.delete_selection(app);
    });
    assert!(bindings::form_bindings(&app, root).is_empty());
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app));
    assert_eq!(bindings::form_bindings(&app, root).len(), 1);
    assert!(app.find_component(root, "Edit1").is_some());
}

#[test]
fn a_freshly_loaded_form_and_a_new_binding_show_their_values_at_once() {
    final_forge::register_languages();
    // Not designing: the form a program loads.
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    ccl::rfm::load_into(&mut app, f, "object Form1: Form\n  object Name: Edit\n    Text = 'Ada'\n  end\n  object Shown: Label\n  end\n  object B: Binding\n    Source = Name\n    SourcePath = 'Text'\n    Target = Shown\n    TargetProperty = 'Caption'\n    Mode = bmOneWay\n  end\nend\n").unwrap();
    app.show_form(f);
    let shown = app.find::<Label>(f.id(), "Shown").unwrap();
    assert_eq!(
        app[shown].caption(),
        "Ada",
        "shown by the sync of show_form, no idle"
    );
    let copy = app.create_control::<Label>(Some(f.id()), f.id());
    let name = app.find::<Edit>(f.id(), "Name").unwrap();
    app.bind(copy, "Caption", name, "Text");
    app.sync();
    assert_eq!(app[copy].caption(), "Ada");
}
