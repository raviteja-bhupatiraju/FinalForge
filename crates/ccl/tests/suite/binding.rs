//! N1 object data binding: view models, `ObservableList`, `BindingSource`,
//! `Binding` and `ObjectDataSet` (with `DBGrid`).

use std::rc::Rc;

use ccl::binding::{
    Binding, BindingMode, BindingSource, ObservableList, UpdateSourceTrigger, binding_errors,
    converter, register_converter, shared,
};
use ccl::db::{self, DBGrid, DataOp, ObjectDataSet};
use ccl::prelude::*;

ccl::observable! {
    #[derive(Debug, Default, Clone)]
    pub struct Person {
        @validate Person::check;
        name, set_name: String => Name: Str;
        age, set_age: i64 => Age: Int;
        member, set_member: bool => Member: Bool;
        height, set_height: f64 => Height: Float;
    }
}

impl Person {
    fn new(name: &str, age: i64) -> Self {
        let mut p = Person::default();
        p.set_name(name.into());
        p.set_age(age);
        p
    }
    /// `IDataErrorInfo`: an age is never negative.
    fn check(&self, name: &str, value: &Value) -> Result<(), String> {
        match (name, value.as_int()) {
            ("Age", Some(a)) if a < 0 => Err("Age cannot be negative".into()),
            _ => Ok(()),
        }
    }
}

fn form_with(app: &mut App, controls: &[(&str, &str)]) -> ComponentId {
    let f = app.create_form::<Form>();
    let mut rfm = String::from("object Form1: Form\n");
    for (name, class) in controls {
        rfm.push_str(&format!("  object {name}: {class}\n  end\n"));
    }
    rfm.push_str("end\n");
    ccl::rfm::load_into(app, f, &rfm).unwrap();
    app.show_form(f);
    f.id()
}

#[test]
fn a_view_model_binds_two_way() {
    let mut app = App::headless();
    let f = form_with(
        &mut app,
        &[
            ("NameEdit", "Edit"),
            ("AgeEdit", "Edit"),
            ("MemberBox", "CheckBox"),
            ("Other", "Edit"),
        ],
    );
    let name = app.find::<Edit>(f, "NameEdit").unwrap();
    let age = app.find::<Edit>(f, "AgeEdit").unwrap();
    let member = app.find::<CheckBox>(f, "MemberBox").unwrap();
    let other = app.find::<Edit>(f, "Other").unwrap();

    let vm = shared(Person::new("Ada", 36));
    let changes = Rc::new(std::cell::RefCell::new(Vec::new()));
    let c = changes.clone();
    vm.borrow()
        .notifier()
        .subscribe(move |n| c.borrow_mut().push(n.to_string()));

    app.bind_object(name, "Text", vm.clone(), "Name");
    let b_age = app.bind_object(age, "Text", vm.clone(), "Age");
    app.bind_object(member, "Checked", vm.clone(), "Member");
    app.pump(1);
    assert_eq!(
        (app[name].text(), app[age].text(), app[member].checked()),
        ("Ada", "36", false)
    );

    // The object changes in code: the controls follow.
    vm.borrow_mut().set_name("Ada Lovelace".into());
    vm.borrow_mut().set_member(true);
    app.pump(1);
    assert_eq!(app[name].text(), "Ada Lovelace");
    assert!(app[member].checked());
    assert_eq!(*changes.borrow(), ["Name", "Member"]);

    // The user edits: written back when the edit is validated (focus leaves).
    app.set_focus(age.id());
    app[age].set_text("37");
    app.pump(1);
    assert_eq!(vm.borrow().age(), 36, "not before validation");
    assert!(app.set_focus(other.id()));
    assert_eq!(vm.borrow().age(), 37);
    // A check box writes on the next cycle (it is not focused).
    app[member].set_checked(false);
    app.pump(1);
    assert!(!vm.borrow().member());

    // Reflection writes notify too (the C ABI's `ccl_set_prop`).
    vm.borrow_mut().set_prop("Age", Value::Int(40)).unwrap();
    app.pump(1);
    assert_eq!(app[age].text(), "40");

    // PropertyChanged: every keystroke.
    app.get_mut::<Binding>(b_age).unwrap().update_source_trigger =
        UpdateSourceTrigger::PropertyChanged;
    app.set_focus(age.id());
    app[age].set_text("41");
    app.pump(1);
    assert_eq!(vm.borrow().age(), 41);
}

#[test]
fn conversion_and_validation_errors_surface_and_keep_focus() {
    let mut app = App::headless();
    let f = form_with(&mut app, &[("AgeEdit", "Edit"), ("Other", "Edit")]);
    let age = app.find::<Edit>(f, "AgeEdit").unwrap();
    let other = app.find::<Edit>(f, "Other").unwrap();
    let vm = shared(Person::new("Grace", 85));
    let b = app.bind_object(age, "Text", vm.clone(), "Age");
    let completes = Rc::new(std::cell::Cell::new(0));
    let c = completes.clone();
    app.get_mut::<Binding>(b).unwrap().on_binding_complete.add(
        move |_, _, a: &mut ccl::binding::BindingCompleteArgs| {
            if a.to_source && a.error.is_some() {
                c.set(c.get() + 1);
            }
        },
    );
    app.pump(1);

    app.set_focus(age.id());
    app[age].set_text("old");
    assert!(
        !app.set_focus(other.id()),
        "the value does not convert: focus stays"
    );
    assert_eq!(app.focused(), Some(age.id()));
    assert_eq!(
        binding_errors(&app, age.id()),
        ["'old' is not a whole number"]
    );
    assert_eq!(vm.borrow().age(), 85);
    assert_eq!(completes.get(), 1);

    // The model's own rule (`validate_property`).
    app[age].set_text("-3");
    assert!(!app.set_focus(other.id()));
    assert_eq!(binding_errors(&app, age.id()), ["Age cannot be negative"]);
    let (ok, why) = ccl::ctlext::validate_control(&mut app, age.id());
    assert!(!ok);
    assert_eq!(why, "Age cannot be negative");

    // Fixed: written, error gone, focus moves.
    app[age].set_text("86");
    assert!(app.set_focus(other.id()));
    assert_eq!(vm.borrow().age(), 86);
    assert!(binding_errors(&app, age.id()).is_empty());
    assert!(app.validate_children(f));
}

#[test]
fn a_value_that_does_not_convert_is_not_written_back() {
    let mut app = App::headless();
    let f = form_with(&mut app, &[("Bar", "TrackBar")]);
    let bar = app.find::<ccl::comctrls::TrackBar>(f, "Bar").unwrap();
    let vm = shared(Person::new("abc", 1));
    // A name is not a position: the binding reports it, and the control's
    // unchanged value is not taken for an edit of the user's.
    let b = app.bind_object(bar, "Position", vm.clone(), "Name");
    app.pump(3);
    assert!(app.get::<Binding>(b).unwrap().error().is_some());
    assert_eq!(vm.borrow().name(), "abc");
}

#[test]
fn a_property_changed_handler_may_read_the_object() {
    let mut app = App::headless();
    let f = form_with(&mut app, &[("AgeEdit", "Edit")]);
    let age = app.find::<Edit>(f, "AgeEdit").unwrap();
    let vm = shared(Person::new("Ada", 36));
    let seen = Rc::new(std::cell::Cell::new(0));
    let (v, s) = (Rc::downgrade(&vm), seen.clone());
    // A computed value refreshed on PropertyChanged reads the object while
    // the binding's write is still under way.
    vm.borrow()
        .notifier()
        .subscribe(move |_| s.set(v.upgrade().unwrap().borrow().age()));
    let b = app.bind_object(age, "Text", vm.clone(), "Age");
    app.get_mut::<Binding>(b).unwrap().update_source_trigger = UpdateSourceTrigger::PropertyChanged;
    app.pump(1);
    app[age].set_text("37");
    app.pump(1);
    assert_eq!(vm.borrow().age(), 37);
    assert_eq!(seen.get(), 37);
}

#[test]
fn converters_format_strings_and_modes() {
    let mut app = App::headless();
    let f = form_with(
        &mut app,
        &[
            ("HeightEdit", "Edit"),
            ("NameLabel", "Label"),
            ("Upper", "Edit"),
            ("Gated", "Edit"),
            ("Once", "Edit"),
            ("Fahrenheit", "Edit"),
            ("Toggle", "CheckBox"),
        ],
    );
    let height = app.find::<Edit>(f, "HeightEdit").unwrap();
    let label = app.find::<Label>(f, "NameLabel").unwrap();
    let upper = app.find::<Edit>(f, "Upper").unwrap();
    let gated = app.find::<Edit>(f, "Gated").unwrap();
    let once = app.find::<Edit>(f, "Once").unwrap();
    let fahr = app.find::<Edit>(f, "Fahrenheit").unwrap();
    let toggle = app.find::<CheckBox>(f, "Toggle").unwrap();
    let mut p = Person::new("Linus", 0);
    p.set_height(1.756);
    let vm = shared(p);

    let b = app.bind_object(height, "Text", vm.clone(), "Height");
    app.get_mut::<Binding>(b).unwrap().format_string = "{0:F2} m".into();
    let b = app.bind_object(label, "Caption", vm.clone(), "Name");
    app.get_mut::<Binding>(b).unwrap().format_string = "Hello %s".into();
    let b = app.bind_object(upper, "Text", vm.clone(), "Name");
    app.get_mut::<Binding>(b)
        .unwrap()
        .set_converter_name("Upper");
    // `Not`: the edit is enabled while the person is not a member.
    let b = app.bind_object(gated, "Enabled", vm.clone(), "Member");
    app.get_mut::<Binding>(b).unwrap().set_converter_name("Not");
    app.get_mut::<Binding>(b).unwrap().mode = BindingMode::OneWay;
    let b = app.bind_object(once, "Text", vm.clone(), "Name");
    app.get_mut::<Binding>(b).unwrap().mode = BindingMode::OneTime;
    // A converter of one's own, by name, with a parameter.
    register_converter(
        "Scale",
        converter(
            |v, p| {
                Ok(Value::Float(
                    v.as_float().unwrap_or(0.0) * p.parse::<f64>().unwrap_or(1.0),
                ))
            },
            |v, p| {
                Ok(Value::Float(
                    v.to_text()
                        .parse::<f64>()
                        .map_err(|_| "not a number".to_string())?
                        / p.parse::<f64>().unwrap_or(1.0),
                ))
            },
        ),
    );
    let b = app.bind_object(fahr, "Text", vm.clone(), "Height");
    {
        let b = app.get_mut::<Binding>(b).unwrap();
        b.set_converter_name("Scale");
        b.converter_parameter = "100".into();
        b.update_source_trigger = UpdateSourceTrigger::PropertyChanged;
    }
    app.bind_object(toggle, "Checked", vm.clone(), "Member");
    app.pump(1);
    assert_eq!(app[height].text(), "1.76 m");
    assert_eq!(app[label].caption(), "Hello Linus");
    assert_eq!(app[upper].text(), "LINUS");
    assert!(app[gated].ctl().enabled());
    assert_eq!(app[once].text(), "Linus");
    assert_eq!(app[fahr].text(), "175.6");

    vm.borrow_mut().set_name("Linus T".into());
    vm.borrow_mut().set_member(true);
    app.pump(1);
    assert_eq!(app[label].caption(), "Hello Linus T");
    assert!(!app[gated].ctl().enabled(), "Not");
    assert_eq!(app[once].text(), "Linus", "OneTime");

    // Back through the converter: 180 cm is 1.8 m.
    app[fahr].set_text("180");
    app.pump(1);
    assert!((vm.borrow().height() - 1.8).abs() < 1e-9);
    app.pump(1);
    assert_eq!(app[height].text(), "1.80 m");
}

#[test]
fn a_binding_source_list_drives_bindings_and_a_db_grid() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let rfm = "object Form1: Form
  object People: BindingSource
    Sort = 'Name'
  end
  object PeopleData: ObjectDataSet
    BindingSource = People
    FieldNames = 'Name;Age;Member'
    Active = True
  end
  object Source: DataSource
    DataSet = PeopleData
  end
  object Grid: DBGrid
    DataSource = Source
  end
  object NameEdit: Edit
    DataSource = Source
    DataField = 'Name'
  end
  object AgeEdit: Edit
  end
  object NameBinding: Binding
    Source = People
    SourcePath = 'Age'
    Target = AgeEdit
    TargetProperty = 'Text'
    UpdateSourceTrigger = ustPropertyChanged
  end
end
";
    let report = ccl::rfm::load_into(&mut app, f, rfm).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let people = ObservableList::from_vec(vec![Person::new("Grace", 85), Person::new("Ada", 36)]);
    let bs = app.find::<BindingSource>(f.id(), "People").unwrap();
    app[bs].set_observable_list(&people);
    app.show_form(f);
    app.pump(2);
    let ds = app.find_component(f.id(), "PeopleData").unwrap();
    let grid = app.find::<DBGrid>(f.id(), "Grid").unwrap();
    let name_edit = app.find::<Edit>(f.id(), "NameEdit").unwrap();
    let age_edit = app.find::<Edit>(f.id(), "AgeEdit").unwrap();

    let core = db::data_set(&app, ds).unwrap();
    assert_eq!(
        core.fields()
            .iter()
            .map(|f| (f.name.as_str(), f.kind))
            .collect::<Vec<_>>(),
        [
            ("Name", db::FieldKind::Text),
            ("Age", db::FieldKind::Integer),
            ("Member", db::FieldKind::Boolean)
        ]
    );
    assert_eq!(core.record_count(), 2);
    assert_eq!(app[grid].grid().cell(1, 0), "Name");
    assert_eq!(app[grid].grid().cell(1, 1), "Grace");
    // The binding source is sorted by name: Ada is its first item.
    assert_eq!(app[bs].count(), 2);
    assert_eq!(app[age_edit].text(), "36");

    // A list change in code reaches the grid.
    people.push(Person::new("Linus", 55));
    app.pump(2);
    assert_eq!(db::data_set(&app, ds).unwrap().record_count(), 3);
    assert_eq!(app[grid].grid().cell(1, 3), "Linus");
    people.update(0, |p| p.set_age(86));
    app.pump(2);
    assert_eq!(app[grid].grid().cell(2, 1), "86");
    people.remove(1);
    app.pump(2);
    assert_eq!(db::data_set(&app, ds).unwrap().record_count(), 2);
    assert_eq!(app[grid].grid().cell(1, 2), "Linus");

    // Edits through the dataset (a data-aware edit) reach the objects.
    db::apply(&mut app, ds, DataOp::First).unwrap();
    app.pump(1);
    assert_eq!(app[name_edit].text(), "Grace");
    app[name_edit].set_text("Grace Hopper");
    app.pump(1);
    db::apply(&mut app, ds, DataOp::Post).unwrap();
    app.pump(1);
    assert_eq!(people.with(0, |p| p.name()).unwrap(), "Grace Hopper");

    // The cursor and the binding source's current item follow each other.
    db::apply(&mut app, ds, DataOp::Last).unwrap();
    app.pump(2);
    assert_eq!(
        app[bs].current_value("Name"),
        Some(Value::Str("Linus".into()))
    );
    assert_eq!(app[age_edit].text(), "55");
    app[bs].move_first();
    app.pump(2);
    assert_eq!(
        db::data_set(&app, ds)
            .unwrap()
            .field_by_name("Name")
            .unwrap()
            .display(),
        "Grace Hopper"
    );

    // The binding writes through the binding source; the grid shows it.
    app[age_edit].set_text("90");
    app.pump(3);
    assert_eq!(people.with(0, |p| p.age()).unwrap(), 90);
    assert_eq!(app[grid].grid().cell(2, 1), "90");

    // Inserts and deletes through the dataset change the list.
    db::apply(&mut app, ds, DataOp::Append).unwrap();
    db::set_text(&mut app, ds, "Name", "Margaret").unwrap();
    db::set_text(&mut app, ds, "Age", "30").unwrap();
    db::apply(&mut app, ds, DataOp::Post).unwrap();
    app.pump(2);
    assert_eq!(people.len(), 3);
    assert_eq!(
        people.with(2, |p| (p.name(), p.age())).unwrap(),
        ("Margaret".to_string(), 30)
    );
    // The objects' own rule refuses a negative age.
    assert!(db::set_text(&mut app, ds, "Age", "-1").is_ok());
    assert!(db::apply(&mut app, ds, DataOp::Post).is_err());
    db::apply(&mut app, ds, DataOp::Cancel).unwrap();
    db::apply(&mut app, ds, DataOp::Delete).unwrap();
    app.pump(2);
    assert_eq!(people.len(), 2);
}

#[test]
fn binding_components_stream_in_rfm() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let rfm = "object Form1: Form
  object People: BindingSource
    Sort = 'Age DESC'
    AllowNew = False
    OnCurrentChanged = PeopleCurrentChanged
  end
  object PeopleData: ObjectDataSet
    BindingSource = People
    FieldNames = 'Name;Age'
  end
  object AgeEdit: Edit
  end
  object AgeBinding: Binding
    Source = People
    SourcePath = 'Age'
    Target = AgeEdit
    TargetProperty = 'Text'
    Mode = bmOneWay
    UpdateSourceTrigger = ustExplicit
    Converter = 'Trim'
    FormatString = '{0:N0}'
    FallbackValue = '-'
    NullValue = '(none)'
    OnBindingComplete = AgeBindingComplete
  end
end
";
    app.methods
        .register::<()>("PeopleCurrentChanged", |_, _, _| {});
    app.methods
        .register::<ccl::binding::BindingCompleteArgs>("AgeBindingComplete", |_, _, _| {});
    let report = ccl::rfm::load_into(&mut app, f, rfm).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let text = ccl::rfm::write(&app, f.id());
    for line in rfm.lines().filter(|l| l.contains(" = ")) {
        assert!(
            text.contains(&format!(
                "{line}
"
            )),
            "{line} in:
{text}"
        );
    }
    let mut app2 = App::headless();
    app2.methods
        .register::<()>("PeopleCurrentChanged", |_, _, _| {});
    app2.methods
        .register::<ccl::binding::BindingCompleteArgs>("AgeBindingComplete", |_, _, _| {});
    let r2 = ccl::rfm::load(&mut app2, &text).unwrap();
    assert!(r2.warnings.is_empty(), "{:?}", r2.warnings);
    assert_eq!(ccl::rfm::write(&app2, r2.root.unwrap()), text);
    let b = app.find::<Binding>(f.id(), "AgeBinding").unwrap();
    assert_eq!(app[b].mode, BindingMode::OneWay);
    assert_eq!(app[b].converter_name(), "Trim");
    // No current item: the fallback value shows.
    app.show_form(f);
    app.pump(1);
    let age = app.find::<Edit>(f.id(), "AgeEdit").unwrap();
    assert_eq!(app[age].text(), "-");
    let people = ObservableList::from_vec(vec![Person::new("A", 1), Person::new("B", 2000)]);
    let bs = app.find::<BindingSource>(f.id(), "People").unwrap();
    app[bs].set_list(&people);
    app.pump(1);
    assert_eq!(
        app[age].text(),
        "2,000",
        "sorted by age, descending; formatted"
    );
    assert_eq!(app[bs].add_new(), None, "AllowNew = False");
    // Created in code: the `DataBindings.Add` shorthand.
    let edit2 = app.create_control::<Edit>(Some(f.id()), f.id());
    let h = app.bind(edit2, "Text", bs, "Name");
    assert_eq!(app[h].target(), Some(edit2.id()));
    app.pump(1);
    assert_eq!(app[edit2].text(), "B");
    let _: Option<ccl::component::Handle<ObjectDataSet>> =
        app.find::<ObjectDataSet>(f.id(), "PeopleData");
}
