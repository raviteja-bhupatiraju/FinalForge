//! The in-memory dataset: editing, saving, events, calculated and lookup fields, filters, master-detail and data sources.
#![cfg(feature = "db-csv")]

use super::db_support::{PEOPLE, add_people, form, temp, texts};
use ccl::db::{self, DataOp, DataSetState, FieldValue, MemDataSet};
use ccl::prelude::*;

#[test]
fn a_mem_dataset_is_created_edited_saved_and_loaded() {
    let mut app = App::headless();
    let f = form(&mut app, PEOPLE);
    let people = app.find_component(f, "People").unwrap();
    assert!(
        db::data_set(&app, people).unwrap().active(),
        "opened from its FieldDefs"
    );
    assert!(db::data_set(&app, people).unwrap().is_empty());
    add_people(&mut app, people);
    let core = db::data_set(&app, people).unwrap();
    assert_eq!(core.record_count(), 4);
    assert_eq!(
        core.fields()
            .iter()
            .map(|f| (f.name.as_str(), f.kind))
            .collect::<Vec<_>>(),
        [
            ("id", db::FieldKind::Integer),
            ("name", db::FieldKind::Text),
            ("age", db::FieldKind::Integer)
        ]
    );
    // A bound control edits it.
    db::apply(&mut app, people, DataOp::First).unwrap();
    app.idle();
    let edit = app.find::<Edit>(f, "NameEdit").unwrap();
    assert_eq!(app[edit].text(), "Ada");
    app[edit].set_text("Ada L.");
    app.idle();
    db::apply(&mut app, people, DataOp::Post).unwrap();
    assert_eq!(
        db::data_set(&app, people).unwrap().get("name").as_string(),
        "Ada L."
    );
    // `Required`: a record without a name is not posted.
    db::apply(&mut app, people, DataOp::Insert).unwrap();
    db::set_text(&mut app, people, "id", "9").unwrap();
    let e = db::apply(&mut app, people, DataOp::Post).unwrap_err();
    assert!(e.contains("must have a value"), "{e}");
    assert_eq!(
        db::data_set(&app, people).unwrap().state(),
        DataSetState::Insert
    );
    db::apply(&mut app, people, DataOp::Cancel).unwrap();
    // Saved and loaded, as JSON and binary.
    let json = temp("people.json", "");
    let bin = json.with_extension("bin");
    let m = app.get::<MemDataSet>(people).unwrap();
    m.save_to_file(&json.to_string_lossy()).unwrap();
    m.save_to_file(&bin.to_string_lossy()).unwrap();
    assert!(
        std::fs::read_to_string(&json)
            .unwrap()
            .contains("\"Ada L.\"")
    );
    for file in [&json, &bin] {
        let copy = app.create::<MemDataSet>(Some(f));
        app.get_mut::<MemDataSet>(copy)
            .unwrap()
            .load_from_file(&file.to_string_lossy())
            .unwrap();
        assert_eq!(
            texts(&app, copy.id(), "name"),
            ["Ada L.", "Grace", "Linus", "Alan"]
        );
        assert_eq!(
            db::data_set(&app, copy.id()).unwrap().get("age"),
            FieldValue::Integer(36)
        );
        assert_eq!(
            app[copy].field_defs.len(),
            3,
            "the field definitions come along"
        );
    }
    // A JSON array of objects (`TJSONDataset`'s form).
    let other = app.create::<MemDataSet>(Some(f));
    app.get_mut::<MemDataSet>(other)
        .unwrap()
        .load_from_json(r#"[{"code": "NO", "pop": 5.5}, {"code": "SE", "pop": 10.6}]"#)
        .unwrap();
    assert_eq!(texts(&app, other.id(), "code"), ["NO", "SE"]);
    // `CopyFromDataSet` (the records shown).
    let core = db::data_set(&app, people).unwrap();
    let copied = {
        let mut m = MemDataSet::default();
        m.copy_from_data_set(core, true).unwrap();
        m.data().record_count()
    };
    assert_eq!(copied, 4);
    // `FileName`: loaded on open.
    let rfm = format!(
        "object Form2: Form\n  object Loaded: MemDataSet\n    FileName = '{}'\n    Active = True\n  end\nend\n",
        json.display()
    );
    let f2 = form(&mut app, &rfm);
    let loaded = app.find_component(f2, "Loaded").unwrap();
    assert_eq!(db::data_set(&app, loaded).unwrap().record_count(), 4);
    // The field definitions stream.
    let text = ccl::rfm::write(&app, f);
    assert!(
        text.contains("DataType = ftInteger") && text.contains("Required = True"),
        "{text}"
    );
    let _ = std::fs::remove_dir_all(json.parent().unwrap());
}

#[test]
fn events_fire_around_operations_and_before_post_vetoes() {
    let mut app = App::headless();
    let f = form(&mut app, PEOPLE);
    let people = app.find_component(f, "People").unwrap();
    let log: std::rc::Rc<std::cell::RefCell<Vec<String>>> = Default::default();
    {
        let m = app.get_mut::<MemDataSet>(people).unwrap();
        let l = log.clone();
        m.before_insert
            .set(move |_, _, _| l.borrow_mut().push("BeforeInsert".into()));
        let l = log.clone();
        m.on_new_record.set(move |_, sender, _| {
            l.borrow_mut().push("OnNewRecord".into());
            // Defaults of a new record.
            let ds = sender.as_data_set_mut().unwrap();
            let i = ds.core().field_index("age").unwrap();
            ds.core_mut().set_value(i, FieldValue::Integer(18)).unwrap();
        });
        let l = log.clone();
        m.after_insert
            .set(move |_, _, _| l.borrow_mut().push("AfterInsert".into()));
        let l = log.clone();
        m.before_post.set(move |_, sender, a| {
            l.borrow_mut().push("BeforePost".into());
            // No one under 20.
            a.abort = sender.as_data_set().unwrap().core().get("age").as_integer() < 20;
        });
        let l = log.clone();
        m.after_post
            .set(move |_, _, _| l.borrow_mut().push("AfterPost".into()));
        let l = log.clone();
        m.before_scroll
            .set(move |_, _, _| l.borrow_mut().push("BeforeScroll".into()));
        let l = log.clone();
        m.after_scroll
            .set(move |_, _, _| l.borrow_mut().push("AfterScroll".into()));
        let l = log.clone();
        m.on_field_change
            .set(move |_, _, field| l.borrow_mut().push(format!("Change {field}")));
    }
    db::apply(&mut app, people, DataOp::Insert).unwrap();
    assert_eq!(
        db::data_set(&app, people).unwrap().get("age"),
        FieldValue::Integer(18),
        "OnNewRecord set it"
    );
    db::set_text(&mut app, people, "name", "Kid").unwrap();
    assert_eq!(
        db::apply(&mut app, people, DataOp::Post).unwrap_err(),
        db::ABORTED
    );
    assert_eq!(
        db::data_set(&app, people).unwrap().state(),
        DataSetState::Insert,
        "the veto keeps the record in insert state"
    );
    db::set_text(&mut app, people, "age", "30").unwrap();
    db::apply(&mut app, people, DataOp::Post).unwrap();
    assert_eq!(
        log.borrow().join(","),
        "BeforeInsert,OnNewRecord,AfterInsert,Change name,BeforePost,Change age,BeforePost,AfterPost"
    );
    log.borrow_mut().clear();
    db::append_record(
        &mut app,
        people,
        &[Some(2.into()), Some("Grace".into()), Some(85.into())],
    )
    .unwrap();
    log.borrow_mut().clear();
    db::apply(&mut app, people, DataOp::First).unwrap();
    assert_eq!(log.borrow().join(","), "BeforeScroll,AfterScroll");
    // A field's checks: `OnFieldValidate` refuses a value.
    app.get_mut::<MemDataSet>(people)
        .unwrap()
        .on_field_validate
        .set(|_, _, a| {
            if a.field == "name" && a.value.as_string().is_empty() {
                a.error = Some("a name, please".into());
            }
        });
    assert_eq!(
        db::set_text(&mut app, people, "name", "").unwrap_err(),
        "a name, please"
    );
    // `OnPostError` can turn a failure into a silent abort.
    app.get_mut::<MemDataSet>(people)
        .unwrap()
        .on_post_error
        .set(|_, _, a| a.action = db::DataAction::Abort);
    db::apply(&mut app, people, DataOp::Insert).unwrap();
    assert_eq!(
        db::apply(&mut app, people, DataOp::Post).unwrap_err(),
        db::ABORTED,
        "the Required check is part of the post"
    );
}

#[test]
fn calculated_and_lookup_fields_compute() {
    let rfm = "object Form1: Form
  object Cities: MemDataSet
    FieldDefs = <
      item
        Name = 'code'
      end
      item
        Name = 'city'
      end>
    Active = True
  end
  object People: MemDataSet
    FieldDefs = <
      item
        Name = 'name'
      end
      item
        Name = 'born'
        DataType = ftInteger
      end
      item
        Name = 'home'
      end>
    Fields = <
      item
        FieldName = 'name'
      end
      item
        FieldName = 'age'
        FieldKind = fkCalculated
        DataType = ftInteger
      end
      item
        FieldName = 'city'
        FieldKind = fkLookup
        LookupDataSet = 'Cities'
        KeyFields = 'home'
        LookupKeyFields = 'code'
        LookupResultField = 'city'
      end>
    Active = True
  end
end
";
    let mut app = App::headless();
    let f = form(&mut app, rfm);
    let cities = app.find_component(f, "Cities").unwrap();
    let people = app.find_component(f, "People").unwrap();
    db::append_record(&mut app, cities, &[Some("OSL".into()), Some("Oslo".into())]).unwrap();
    db::append_record(&mut app, cities, &[Some("LIM".into()), Some("Lima".into())]).unwrap();
    app.get_mut::<MemDataSet>(people)
        .unwrap()
        .on_calc_fields
        .set(|_, sender, _| {
            let ds = sender.as_data_set_mut().unwrap();
            let born = ds.core().get("born");
            let i = ds.core().field_index("age").unwrap();
            let age = if born.is_null() {
                FieldValue::Null
            } else {
                FieldValue::Integer(2026 - born.as_integer())
            };
            ds.core_mut().set_value(i, age).unwrap();
        });
    db::append_record(
        &mut app,
        people,
        &[Some("Ada".into()), Some(1990.into()), Some("OSL".into())],
    )
    .unwrap();
    db::append_record(
        &mut app,
        people,
        &[Some("Ann".into()), Some(2000.into()), Some("LIM".into())],
    )
    .unwrap();
    app.idle();
    assert_eq!(texts(&app, people, "age"), ["36", "26"]);
    assert_eq!(texts(&app, people, "city"), ["Oslo", "Lima"]);
    // Editing a key looks up again; the calculated field follows its field.
    db::apply(&mut app, people, DataOp::First).unwrap();
    db::set_text(&mut app, people, "home", "LIM").unwrap();
    db::set_text(&mut app, people, "born", "2001").unwrap();
    let core = db::data_set(&app, people).unwrap();
    assert_eq!(
        (core.get("city").as_string(), core.get("age").as_integer()),
        ("Lima".to_string(), 25)
    );
    db::apply(&mut app, people, DataOp::Post).unwrap();
    assert_eq!(texts(&app, people, "city"), ["Lima", "Lima"]);
    // A calculated field takes no edits.
    assert!(db::set_text(&mut app, people, "age", "3").is_err());
    // The lookup dataset changed: computed again on idle.
    db::locate(
        &mut app,
        cities,
        "code",
        &["LIM".into()],
        db::LocateOptions::empty(),
    );
    db::set_text(&mut app, cities, "city", "Lima (PE)").unwrap();
    db::apply(&mut app, cities, DataOp::Post).unwrap();
    app.idle();
    assert_eq!(texts(&app, people, "city"), ["Lima (PE)", "Lima (PE)"]);
    // The persistent field extras stream back; the others stay out.
    let text = ccl::rfm::write(&app, f);
    assert!(
        text.contains("FieldKind = fkLookup") && text.contains("LookupDataSet = 'Cities'"),
        "{text}"
    );
    assert!(
        !text.contains("MinValue"),
        "defaults are not written: {text}"
    );
}

#[test]
fn filters_sorting_and_searching() {
    let mut app = App::headless();
    let f = form(&mut app, PEOPLE);
    let people = app.find_component(f, "People").unwrap();
    add_people(&mut app, people);
    let set = |app: &mut App, path: &str, v: Value| {
        app.get_dyn_mut(people).unwrap().set_prop(path, v).unwrap()
    };
    // `Filter` + `Filtered`.
    set(
        &mut app,
        "Filter",
        Value::Str("age > 30 and name like 'A%'".into()),
    );
    set(&mut app, "Filtered", Value::Bool(true));
    assert_eq!(texts(&app, people, "name"), ["Ada", "Alan"]);
    set(&mut app, "Filter", Value::Str("name = 'a*'".into()));
    set(
        &mut app,
        "FilterOptions",
        Value::Set(vec!["foCaseInsensitive".into()]),
    );
    assert_eq!(
        texts(&app, people, "name"),
        ["Ada", "Alan"],
        "a partial, case-insensitive match"
    );
    // `OnFilterRecord` too (applied on idle).
    app.get_mut::<MemDataSet>(people)
        .unwrap()
        .on_filter_record
        .set(|_, sender, a| {
            a.accept = sender.as_data_set().unwrap().core().get("id").as_integer() != 4
        });
    set(&mut app, "Filter", Value::Str(String::new()));
    app.idle();
    assert_eq!(texts(&app, people, "name"), ["Ada", "Grace", "Linus"]);
    set(&mut app, "Filtered", Value::Bool(false));
    app.idle();
    assert_eq!(db::data_set(&app, people).unwrap().record_count(), 4);
    // `IndexFieldNames`.
    set(&mut app, "IndexFieldNames", Value::Str("age:D".into()));
    assert_eq!(
        texts(&app, people, "name"),
        ["Grace", "Alan", "Ada", "Linus"]
    );
    set(&mut app, "IndexFieldNames", Value::Str("name".into()));
    assert_eq!(
        texts(&app, people, "name"),
        ["Ada", "Alan", "Grace", "Linus"]
    );
    // `Locate`, `Lookup`, bookmarks, `MoveBy`.
    assert!(db::locate(
        &mut app,
        people,
        "name",
        &["gr".into()],
        db::LocateOptions::of(&[
            db::LocateOption::CaseInsensitive,
            db::LocateOption::PartialKey
        ])
    ));
    assert_eq!(db::data_set(&app, people).unwrap().rec_no(), 2);
    assert!(!db::locate(
        &mut app,
        people,
        "name",
        &["Bob".into()],
        db::LocateOptions::empty()
    ));
    let b = db::data_set(&app, people).unwrap().bookmark().unwrap();
    assert_eq!(
        db::lookup(&app, people, "id", &[3.into()], "name;age"),
        Some(vec!["Linus".into(), 21.into()])
    );
    db::apply(&mut app, people, DataOp::MoveBy(-2)).unwrap();
    assert_eq!(
        db::data_set(&app, people).unwrap().get("name").as_string(),
        "Ada"
    );
    db::goto_bookmark(&mut app, people, b).unwrap();
    assert_eq!(
        db::data_set(&app, people).unwrap().get("name").as_string(),
        "Grace"
    );
    // `FindFirst` / `FindNext` with an unapplied filter.
    set(&mut app, "Filter", Value::Str("age < 50".into()));
    assert!(db::find(&mut app, people, db::Find::First));
    assert_eq!(
        db::data_set(&app, people).unwrap().get("name").as_string(),
        "Ada"
    );
    assert!(db::find(&mut app, people, db::Find::Next));
    assert_eq!(
        db::data_set(&app, people).unwrap().get("name").as_string(),
        "Alan"
    );
    assert!(db::find(&mut app, people, db::Find::Next));
    assert!(
        !db::find(&mut app, people, db::Find::Next),
        "Linus was the last"
    );
    // `DisableControls`: bound controls wait.
    app.idle();
    let edit = app.find::<Edit>(f, "NameEdit").unwrap();
    db::disable_controls(&mut app, people);
    db::apply(&mut app, people, DataOp::First).unwrap();
    app.idle();
    assert_eq!(app[edit].text(), "Linus");
    db::enable_controls(&mut app, people);
    app.idle();
    assert_eq!(app[edit].text(), "Ada");
    // Aggregates.
    let core = db::data_set(&app, people).unwrap();
    assert_eq!(
        core.aggregate("age", db::Aggregate::Sum),
        FieldValue::Integer(183)
    );
    assert_eq!(
        core.aggregate("age", db::Aggregate::Max),
        FieldValue::Integer(85)
    );
    // Streamed.
    let text = ccl::rfm::write(&app, f);
    assert!(
        text.contains("Filter = 'age < 50'")
            && text.contains("IndexFieldNames = 'name'")
            && text.contains("FilterOptions = [foCaseInsensitive]"),
        "{text}"
    );
}

#[test]
fn a_csv_dataset_filters_too() {
    let file = temp("cities.csv", "city,pop\nOslo,709\nLima,9750\nBergen,285\n");
    let mut app = App::headless();
    let rfm = format!(
        "object Form1: Form\n  object T: CSVDataSet\n    FileName = '{}'\n    Filter = 'pop < 1000'\n    Filtered = True\n    IndexFieldNames = 'city'\n    Active = True\n  end\nend\n",
        file.display()
    );
    let f = form(&mut app, &rfm);
    let t = app.find_component(f, "T").unwrap();
    assert_eq!(texts(&app, t, "city"), ["Bergen", "Oslo"]);
    // An edit of a filtered dataset writes the whole file, hidden records too.
    db::set_text(&mut app, t, "pop", "290").unwrap();
    db::apply(&mut app, t, DataOp::Post).unwrap();
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(
        saved.contains("Lima,9750") && saved.contains("Bergen,290"),
        "{saved}"
    );
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn a_detail_follows_its_master() {
    let rfm = "object Form1: Form
  object Customers: MemDataSet
    FieldDefs = <
      item
        Name = 'id'
        DataType = ftInteger
      end
      item
        Name = 'name'
      end>
    Active = True
  end
  object CustomerSource: DataSource
    DataSet = Customers
  end
  object Orders: MemDataSet
    FieldDefs = <
      item
        Name = 'customer'
        DataType = ftInteger
      end
      item
        Name = 'item'
      end>
    MasterSource = CustomerSource
    MasterFields = 'customer=id'
    Active = True
  end
end
";
    let mut app = App::headless();
    let f = form(&mut app, rfm);
    let customers = app.find_component(f, "Customers").unwrap();
    let orders = app.find_component(f, "Orders").unwrap();
    for (id, name) in [(1, "Ada"), (2, "Grace")] {
        db::append_record(&mut app, customers, &[Some(id.into()), Some(name.into())]).unwrap();
    }
    db::apply(&mut app, customers, DataOp::First).unwrap();
    app.idle();
    // A new detail record takes the master's key.
    for item in ["pen", "ink"] {
        db::append_record(&mut app, orders, &[None, Some(item.into())]).unwrap();
    }
    db::apply(&mut app, customers, DataOp::Next).unwrap();
    app.idle();
    assert!(
        db::data_set(&app, orders).unwrap().is_empty(),
        "Grace has no orders"
    );
    db::append_record(&mut app, orders, &[None, Some("paper".into())]).unwrap();
    assert_eq!(texts(&app, orders, "item"), ["paper"]);
    db::apply(&mut app, customers, DataOp::First).unwrap();
    app.idle();
    assert_eq!(texts(&app, orders, "item"), ["pen", "ink"]);
    assert_eq!(texts(&app, orders, "customer"), ["1", "1"]);
    let text = ccl::rfm::write(&app, f);
    assert!(
        text.contains("MasterSource = CustomerSource")
            && text.contains("MasterFields = 'customer=id'"),
        "{text}"
    );
}

#[test]
fn a_data_source_reports_changes() {
    let mut app = App::headless();
    let f = form(&mut app, PEOPLE);
    let people = app.find_component(f, "People").unwrap();
    let s = app.find::<db::DataSource>(f, "S").unwrap();
    let log: std::rc::Rc<std::cell::RefCell<Vec<String>>> = Default::default();
    let l = log.clone();
    app[s].on_state_change.set(move |app, sender, _| {
        let st = sender.downcast_ref::<db::DataSource>().unwrap().state(app);
        l.borrow_mut().push(format!("{st:?}"));
    });
    let l = log.clone();
    app[s]
        .on_data_change
        .set(move |_, _, field| l.borrow_mut().push(format!("data {field}")));
    let l = log.clone();
    app[s]
        .on_update_data
        .set(move |_, _, _| l.borrow_mut().push("update".into()));
    app.idle();
    log.borrow_mut().clear();
    db::apply(&mut app, people, DataOp::Insert).unwrap();
    app.idle();
    db::set_text(&mut app, people, "name", "Ada").unwrap();
    app.idle();
    db::apply(&mut app, people, DataOp::Post).unwrap();
    app.idle();
    assert_eq!(app[s].state(&app), DataSetState::Browse);
    assert_eq!(
        log.borrow().join(","),
        "Insert,data ,data name,update,Browse,data "
    );
}
