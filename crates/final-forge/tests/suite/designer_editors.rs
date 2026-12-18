//! The design-time editors of the newer components: page stacks, grid panels, collections, task dialogs, charts, image lists and tree items.

use crate::designer::{e2_add, e2_undo, e2_verb, host_point, setup};
use ccl::prelude::*;
use final_forge::designer::{DesignSurface, bounds_in_root};

#[test]
fn page_stack_verbs_add_turn_and_delete_pages() {
    final_forge::register_languages();
    use final_forge::designer::component_verbs;
    use final_forge::designer::editors2::{Verb2, containers};
    let (mut app, _host, root, surface) = setup();
    let cp = e2_add(&mut app, surface, "CardPanel", 16, 16);
    let captions: Vec<String> = component_verbs(&app, cp)
        .into_iter()
        .map(|(c, _)| c)
        .collect();
    assert!(
        captions.iter().any(|c| c == "Add Card") && captions.iter().any(|c| c == "Next Card"),
        "{captions:?}"
    );
    assert!(
        !captions.iter().any(|c| c == "Delete Card"),
        "no card shown yet"
    );
    e2_verb(&mut app, surface, cp, Verb2::AddPage);
    e2_verb(&mut app, surface, cp, Verb2::AddPage);
    let cp = app.find_component(root, "CardPanel1").unwrap();
    let (c1, c2) = (
        app.find_component(root, "Card1").unwrap(),
        app.find_component(root, "Card2").unwrap(),
    );
    assert_eq!(containers::pages(&app, cp), [c1, c2]);
    assert_eq!(
        containers::active(&app, cp),
        Some(c2),
        "a new card is shown"
    );
    assert_eq!(
        app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .selected(),
        Some(c2)
    );
    assert_eq!(app.control(c2).unwrap().ctl().caption(), "Card2");
    // The verbs work from a card too; Next wraps around.
    e2_verb(&mut app, surface, c2, Verb2::NextPage);
    assert_eq!(containers::active(&app, cp), Some(c1));
    e2_verb(&mut app, surface, c1, Verb2::DeletePage);
    assert!(app.find_component(root, "Card1").is_none());
    e2_undo(&mut app, surface);
    assert!(
        app.find_component(root, "Card1").is_some(),
        "delete is one undo step"
    );
    // Every page stack makes its own pages.
    for (class, caption, page) in [
        ("Notebook", "Add Page", "Page"),
        ("PageList", "Add Page", "Card"),
        ("Wizard", "Add Wizard Page", "WizardPage"),
        ("NavigationPane", "Add Page", "NavPanePage"),
        ("CategoryPanelGroup", "Add Category", "CategoryPanel"),
    ] {
        let id = e2_add(&mut app, surface, class, 200, 16);
        let verbs = component_verbs(&app, id);
        assert!(
            verbs.iter().any(|(c, _)| c == caption),
            "{class}: {verbs:?}"
        );
        e2_verb(&mut app, surface, id, Verb2::AddPage);
        let sel = app
            .get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .selected()
            .unwrap();
        assert_eq!(app.get_dyn(sel).unwrap().class_name(), page, "{class}");
        assert_eq!(
            app.control(sel).unwrap().ctl().parent(),
            Some(id),
            "{class}"
        );
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.select_one(app, id);
            s.delete_selection(app);
        });
    }
}

#[test]
fn clicks_turn_navigation_pane_and_wizard_pages_and_fold_categories() {
    final_forge::register_languages();
    use ccl::categorypanel::CategoryPanel;
    use ccl::wizard::{Wizard, WizardButton};
    use final_forge::designer::editors2::{Verb2, containers};
    let (mut app, host, root, surface) = setup();
    let nav = e2_add(&mut app, surface, "NavigationPane", 16, 8);
    e2_verb(&mut app, surface, nav, Verb2::AddPage);
    e2_verb(&mut app, surface, nav, Verb2::AddPage);
    app.sync();
    let nav = app.find_component(root, "NavigationPane1").unwrap();
    let (p1, p2) = (
        app.find_component(root, "NavPanePage1").unwrap(),
        app.find_component(root, "NavPanePage2").unwrap(),
    );
    assert_eq!(containers::active(&app, nav), Some(p2));
    // The first page's button: the first of the two at the bottom.
    let r = bounds_in_root(&app, root, nav);
    let at = Point::new(r.left + 30, r.bottom - 2 * 28 + 10);
    app.click_at(host, host_point(&app, host, surface, at));
    assert_eq!(
        containers::active(&app, nav),
        Some(p1),
        "the page button turns the page"
    );
    assert_eq!(
        app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .selected(),
        Some(p1)
    );
    // A wizard's Back and Next buttons turn its pages.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.select_one(app, nav);
        s.delete_selection(app);
    });
    let wiz = e2_add(&mut app, surface, "Wizard", 8, 8);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property(app, wiz, "Width", "380").unwrap();
        s.set_property(app, wiz, "Height", "270").unwrap();
    });
    let wiz = app.find_component(root, "Wizard1").unwrap();
    e2_verb(&mut app, surface, wiz, Verb2::AddPage);
    e2_verb(&mut app, surface, wiz, Verb2::AddPage);
    app.sync();
    let wiz = app.find_component(root, "Wizard1").unwrap();
    let (w1, w2) = (
        app.find_component(root, "WizardPage1").unwrap(),
        app.find_component(root, "WizardPage2").unwrap(),
    );
    assert_eq!(containers::active(&app, wiz), Some(w2));
    let back = app
        .get::<Wizard>(wiz)
        .unwrap()
        .button(WizardButton::Back)
        .unwrap();
    let b = bounds_in_root(&app, root, back);
    app.click_at(
        host,
        host_point(
            &app,
            host,
            surface,
            Point::new((b.left + b.right) / 2, (b.top + b.bottom) / 2),
        ),
    );
    assert_eq!(containers::active(&app, wiz), Some(w1), "Back");
    // A category header folds the category: one undo step.
    let wiz = app.find_component(root, "Wizard1").unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.select_one(app, wiz);
        s.delete_selection(app);
    });
    let group = e2_add(&mut app, surface, "CategoryPanelGroup", 16, 16);
    e2_verb(&mut app, surface, group, Verb2::AddPage);
    app.sync();
    let cat = app.find_component(root, "CategoryPanel1").unwrap();
    assert!(!app.get::<CategoryPanel>(cat).unwrap().collapsed());
    let r = bounds_in_root(&app, root, cat);
    app.click_at(
        host,
        host_point(&app, host, surface, Point::new(r.left + 30, r.top + 6)),
    );
    let cat = app.find_component(root, "CategoryPanel1").unwrap();
    assert!(
        app.get::<CategoryPanel>(cat).unwrap().collapsed(),
        "the header click folds it"
    );
    e2_undo(&mut app, surface);
    let cat = app.find_component(root, "CategoryPanel1").unwrap();
    assert!(!app.get::<CategoryPanel>(cat).unwrap().collapsed());
}

#[test]
fn a_control_dropped_in_a_grid_panel_takes_the_cell_and_add_unlisted_lists_the_rest() {
    final_forge::register_languages();
    use final_forge::designer::editors2::{collection, gridpanel};
    let (mut app, _host, root, surface) = setup();
    let gp = e2_add(&mut app, surface, "GridPanel", 16, 16);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property(app, gp, "Width", "200").unwrap();
        s.set_property(app, gp, "Height", "100").unwrap();
    });
    let gp = app.find_component(root, "GridPanel1").unwrap();
    let r = bounds_in_root(&app, root, gp);
    // The lower right cell of the 2 x 2 grid.
    e2_add(&mut app, surface, "Button", r.left + 150, r.top + 70);
    let gp = app.find_component(root, "GridPanel1").unwrap();
    let list = collection::items(&app, gp, "ControlCollection");
    assert_eq!(list.len(), 1);
    assert_eq!(
        gridpanel::label(0, &list[0], true),
        "0 - Button1  (column 1, row 1)"
    );
    // The same cell again: the next free one (a new row).
    let r = bounds_in_root(&app, root, gp);
    e2_add(&mut app, surface, "Button", r.left + 150, r.top + 70);
    let gp = app.find_component(root, "GridPanel1").unwrap();
    let list = collection::items(&app, gp, "ControlCollection");
    assert_eq!(
        gridpanel::label(1, &list[1], true),
        "1 - Button2  (column 0, row 2)"
    );
    // Undo takes the control and its item away together.
    e2_undo(&mut app, surface);
    let gp = app.find_component(root, "GridPanel1").unwrap();
    assert_eq!(collection::items(&app, gp, "ControlCollection").len(), 1);
    // Unlisted controls get the free cells, in one undo step.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property_value(app, gp, "ControlCollection", Value::Items(Vec::new()))
    })
    .unwrap()
    .unwrap();
    let gp = app.find_component(root, "GridPanel1").unwrap();
    assert_eq!(gridpanel::unlisted(&app, gp), ["Button1"]);
    let n = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| gridpanel::add_unlisted(app, s, gp))
        .unwrap()
        .unwrap();
    assert_eq!(n, 1);
    let gp = app.find_component(root, "GridPanel1").unwrap();
    let list = collection::items(&app, gp, "ControlCollection");
    assert_eq!(
        gridpanel::label(0, &list[0], true),
        "0 - Button1  (column 0, row 0)"
    );
    let text = app.get::<DesignSurface>(surface).unwrap().snapshot(&app);
    assert!(text.contains("Control = Button1"), "{text}");
    e2_undo(&mut app, surface);
    let gp = app.find_component(root, "GridPanel1").unwrap();
    assert!(collection::items(&app, gp, "ControlCollection").is_empty());
}

#[test]
fn collection_editors_label_add_move_and_preview_each_change_one_undo_step() {
    final_forge::register_languages();
    use final_forge::designer::component_verbs;
    use final_forge::designer::editors2::Verb2;
    use final_forge::designer::editors2::collection::{
        self, add_item, clone_preview, delete_item, move_item, spec_for,
    };
    let (mut app, _host, root, surface) = setup();
    let sg = e2_add(&mut app, surface, "StringGrid", 16, 16);
    assert!(
        component_verbs(&app, sg)
            .iter()
            .any(|(c, v)| c == "Columns Editor..."
                && *v == final_forge::designer::Verb::Ext(Verb2::Collection("Columns".into())))
    );
    // StringGrid Columns: From Cells makes a column per grid column
    // (titled from the fixed row); Add titles the new column.
    app.get_mut::<ccl::grids::StringGrid>(sg)
        .unwrap()
        .set_cell(1, 0, "Name");
    let spec = spec_for(&app, sg, "Columns");
    let from_cells = spec
        .extras
        .iter()
        .find(|e| e.caption == "From Cells")
        .unwrap()
        .job
        .clone();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| from_cells(app, s, sg, 0))
        .unwrap()
        .unwrap();
    let sg = app.find_component(root, "StringGrid1").unwrap();
    let cols = collection::items(&app, sg, "Columns");
    assert_eq!(
        cols.len(),
        4,
        "a column per grid column after the fixed one"
    );
    assert_eq!(
        ((spec.label)(0, &cols[0]), (spec.label)(1, &cols[1])),
        ("0 - Name".to_string(), "1 - Column2".to_string())
    );
    let item = (spec.new_item)(&app, sg, &cols);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| add_item(app, s, sg, "Columns", item))
        .unwrap()
        .unwrap();
    let sg = app.find_component(root, "StringGrid1").unwrap();
    let cols = collection::items(&app, sg, "Columns");
    assert_eq!((spec.label)(4, &cols[4]), "4 - Column5");
    // The preview is a live copy that follows the designed grid.
    let host = app.create_form::<Form>();
    let p = clone_preview(&mut app, host.id(), host.id(), sg).unwrap();
    assert_eq!(collection::items(&app, p, "Columns").len(), 5);
    assert!(!app.get_dyn(p).unwrap().base().is_designing());
    e2_undo(&mut app, surface);
    let sg = app.find_component(root, "StringGrid1").unwrap();
    collection::sync_preview(&mut app, p, sg);
    assert_eq!(
        collection::items(&app, p, "Columns").len(),
        4,
        "undo, and the preview follows"
    );
    // ValueListEditor: an item property for each key.
    let vle = e2_add(&mut app, surface, "ValueListEditor", 16, 200);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property_value(
            app,
            vle,
            "Strings",
            Value::List(vec!["Colour=Red".into(), "Size=10".into()]),
        )
    })
    .unwrap()
    .unwrap();
    let vle = app.find_component(root, "ValueListEditor1").unwrap();
    let spec = spec_for(&app, vle, "ItemProps");
    let keys = spec.extras[0].job.clone();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| keys(app, s, vle, -1))
        .unwrap()
        .unwrap();
    let vle = app.find_component(root, "ValueListEditor1").unwrap();
    let props = collection::items(&app, vle, "ItemProps");
    assert_eq!(
        props
            .iter()
            .enumerate()
            .map(|(i, p)| (spec.label)(i, p))
            .collect::<Vec<_>>(),
        ["0 - Colour", "1 - Size"]
    );
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property(app, vle, "ItemProps[0].EditStyle", "esPickList")
    })
    .unwrap()
    .unwrap();
    let vle = app.find_component(root, "ValueListEditor1").unwrap();
    assert_eq!(
        (spec.label)(0, &collection::items(&app, vle, "ItemProps")[0]),
        "0 - Colour  [PickList]"
    );
    // ComboBoxEx ItemsEx: indent and pictures show in the list; moves.
    let cbx = e2_add(&mut app, surface, "ComboBoxEx", 200, 200);
    let spec = spec_for(&app, cbx, "ItemsEx");
    for _ in 0..2 {
        let cbx = app.find_component(root, "ComboBoxEx1").unwrap();
        let item = (spec.new_item)(&app, cbx, &collection::items(&app, cbx, "ItemsEx"));
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
            add_item(app, s, cbx, "ItemsEx", item)
        })
        .unwrap()
        .unwrap();
    }
    let cbx = app.find_component(root, "ComboBoxEx1").unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property(app, cbx, "ItemsEx[1].Indent", "1").unwrap();
        s.set_property(app, cbx, "ItemsEx[1].ImageIndex", "3")
            .unwrap();
    });
    let cbx = app.find_component(root, "ComboBoxEx1").unwrap();
    assert_eq!(
        (spec.label)(1, &collection::items(&app, cbx, "ItemsEx")[1]),
        "    1 - Item2  [image 3]"
    );
    assert_eq!(
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| move_item(
            app, s, cbx, "ItemsEx", 1, -1
        ))
        .unwrap(),
        Some(0)
    );
    let cbx = app.find_component(root, "ComboBoxEx1").unwrap();
    assert_eq!(
        collection::text(&collection::items(&app, cbx, "ItemsEx")[0], "Caption"),
        "Item2"
    );
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| delete_item(app, s, cbx, "ItemsEx", 0))
        .unwrap()
        .unwrap();
    let cbx = app.find_component(root, "ComboBoxEx1").unwrap();
    assert_eq!(collection::items(&app, cbx, "ItemsEx").len(), 1);
    // ListView columns show their width or auto size.
    let lv = e2_add(&mut app, surface, "ListView", 16, 300);
    let spec = spec_for(&app, lv, "Columns");
    let item = (spec.new_item)(&app, lv, &[]);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| add_item(app, s, lv, "Columns", item))
        .unwrap()
        .unwrap();
    let lv = app.find_component(root, "ListView1").unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property(app, lv, "Columns[0].AutoSize", "True")
    })
    .unwrap()
    .unwrap();
    let lv = app.find_component(root, "ListView1").unwrap();
    assert_eq!(
        (spec.label)(0, &collection::items(&app, lv, "Columns")[0]),
        "0 - Column1  (auto size)"
    );
    let lp = clone_preview(&mut app, host.id(), host.id(), lv).unwrap();
    assert_eq!(
        app.get_dyn(lp).unwrap().get_prop("ViewStyle"),
        Some(Value::Ident("vsReport".into())),
        "the preview shows the columns"
    );
}

#[test]
fn plain_collections_of_holders_and_storages_edit_and_stream() {
    final_forge::register_languages();
    use final_forge::designer::editors2::collection::{self, add_item};
    use final_forge::designer::editors2::{Verb2, default_verb};
    let (mut app, _host, root, surface) = setup();
    for (class, path, set, value) in [
        ("MultiStringHolder", "MultipleStrings", "Name", "Greetings"),
        ("ChangeNotify", "Notifications", "Directory", "C:\\Temp"),
        ("FormStorage", "StoredValues", "Name", "Volume"),
    ] {
        let id = e2_add(&mut app, surface, class, 300, 300);
        let name = app.get_dyn(id).unwrap().name().to_string();
        assert_eq!(
            default_verb(&app, id),
            Some(Verb2::Collection(path.into())),
            "{class}"
        );
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
            add_item(app, s, id, path, Vec::new())
        })
        .unwrap()
        .unwrap();
        let id = app.find_component(root, &name).unwrap();
        assert_eq!(collection::items(&app, id, path).len(), 1, "{class}");
        if !set.is_empty() {
            app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
                s.set_property(app, id, &format!("{path}[0].{set}"), value)
            })
            .unwrap()
            .unwrap();
            let id = app.find_component(root, &name).unwrap();
            assert_eq!(
                collection::text(&collection::items(&app, id, path)[0], set),
                value,
                "{class}"
            );
        }
        let text = app.get::<DesignSurface>(surface).unwrap().snapshot(&app);
        assert!(text.contains(&format!("{path} = <")), "{class}: {text}");
        e2_undo(&mut app, surface);
        if !set.is_empty() {
            e2_undo(&mut app, surface);
        }
        let id = app.find_component(root, &name).unwrap();
        assert!(collection::items(&app, id, path).is_empty(), "{class}");
    }
    // A string list inside an item (MultipleStrings[0].Strings).
    let holder = app.find_component(root, "MultiStringHolder1").unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        add_item(app, s, holder, "MultipleStrings", Vec::new())
    })
    .unwrap()
    .unwrap();
    let holder = app.find_component(root, "MultiStringHolder1").unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property_value(
            app,
            holder,
            "MultipleStrings[0].Strings",
            Value::List(vec!["a".into(), "b".into()]),
        )
    })
    .unwrap()
    .unwrap();
    let holder = app.find_component(root, "MultiStringHolder1").unwrap();
    assert_eq!(
        collection::prop(
            &collection::items(&app, holder, "MultipleStrings")[0],
            "Strings"
        )
        .and_then(|v| v.as_list()),
        Some(vec!["a".to_string(), "b".to_string()])
    );
}

#[test]
fn task_dialog_flags_buttons_and_progress_bar_are_undo_steps() {
    final_forge::register_languages();
    use final_forge::designer::editors2::collection::{self, add_item};
    use final_forge::designer::editors2::taskdialog::{set_members, toggle_member};
    use final_forge::designer::editors2::{Verb2, collection_verb, verbs};
    let (mut app, _host, root, surface) = setup();
    let td = e2_add(&mut app, surface, "TaskDialog", 300, 300);
    let v = verbs(&app, td);
    assert!(
        v.iter()
            .any(|(c, v)| c == "Task Dialog Editor..." && *v == Verb2::TaskDialogEditor)
    );
    assert_eq!(
        collection_verb(&app, td, "Buttons"),
        Verb2::TaskDialogEditor
    );
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        toggle_member(app, s, td, "Flags", "tfShowProgressBar", true)
    })
    .unwrap()
    .unwrap();
    let td = app.find_component(root, "TaskDialog1").unwrap();
    assert!(
        set_members(&app, td, "Flags")
            .iter()
            .any(|f| f == "tfShowProgressBar")
    );
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        toggle_member(app, s, td, "CommonButtons", "tcbCancel", true).unwrap();
        add_item(
            app,
            s,
            td,
            "Buttons",
            vec![
                ("Caption".into(), Value::Str("Save".into())),
                ("ModalResult".into(), Value::Int(100)),
            ],
        )
        .unwrap();
        add_item(
            app,
            s,
            td,
            "RadioButtons",
            vec![("Caption".into(), Value::Str("Once".into()))],
        )
        .unwrap();
        s.set_property(app, td, "ProgressBar.Max", "50").unwrap();
    });
    let text = app.get::<DesignSurface>(surface).unwrap().snapshot(&app);
    for want in [
        "tfShowProgressBar",
        "tcbCancel",
        "'Save'",
        "'Once'",
        "ProgressBar.Max = 50",
    ] {
        assert!(text.contains(want), "{want}: {text}");
    }
    e2_undo(&mut app, surface);
    let td = app.find_component(root, "TaskDialog1").unwrap();
    assert_eq!(
        app.get_dyn(td).unwrap().get_path("ProgressBar.Max"),
        Some(Value::Int(100))
    );
    assert_eq!(collection::items(&app, td, "RadioButtons").len(), 1);
}

#[test]
fn chart_series_values_and_axes_edit_through_the_designer() {
    final_forge::register_languages();
    use final_forge::designer::editors2::chart::{format_point, set_values, values};
    use final_forge::designer::editors2::collection;
    use final_forge::designer::editors2::{Verb2, collection_verb, default_verb};
    let (mut app, _host, root, surface) = setup();
    let ch = e2_add(&mut app, surface, "Chart", 16, 16);
    assert_eq!(default_verb(&app, ch), Some(Verb2::ChartEditor));
    assert_eq!(collection_verb(&app, ch, "Series"), Verb2::ChartEditor);
    let n = collection::items(&app, ch, "Series").len();
    let item = final_forge::designer::editors2::chart::new_series("skBar", n);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        collection::add_item(app, s, ch, "Series", item)
    })
    .unwrap()
    .unwrap();
    let ch = app.find_component(root, "Chart1").unwrap();
    assert_eq!(values(&app, ch, n).len(), 5);
    let lines = vec![
        format_point("Q1", "3", ""),
        format_point("Q2", "7", "clRed"),
    ];
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        set_values(app, s, ch, n, lines.clone())
    })
    .unwrap()
    .unwrap();
    let ch = app.find_component(root, "Chart1").unwrap();
    assert_eq!(values(&app, ch, n), lines);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property(app, ch, "LeftAxisTitle", "Sales")
    })
    .unwrap()
    .unwrap();
    let text = app.get::<DesignSurface>(surface).unwrap().snapshot(&app);
    assert!(
        text.contains("'Q2=7;clRed'") && text.contains("Sales"),
        "{text}"
    );
    e2_undo(&mut app, surface);
    e2_undo(&mut app, surface);
    let ch = app.find_component(root, "Chart1").unwrap();
    assert_eq!(values(&app, ch, n).len(), 5, "each change is one undo step");
}

#[test]
fn image_list_editor_keeps_names_in_one_undo_step() {
    final_forge::register_languages();
    use final_forge::designer::editors2::imagelist::{apply, entries};
    let (mut app, _host, root, surface) = setup();
    let il = e2_add(&mut app, surface, "ImageList", 300, 300);
    let mut red = ccl::graphics::Image::new(16, 16);
    red.pixels.fill(0xFFFF_0000);
    let big = ccl::graphics::Image::new(32, 32);
    let list = vec![
        (red.clone(), "stop".to_string()),
        (big, "blank".to_string()),
    ];
    assert!(
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| apply(app, s, il, &list))
            .unwrap()
            .unwrap()
    );
    let il = app.find_component(root, "ImageList1").unwrap();
    let e = entries(&app, il);
    assert_eq!(
        e.iter().map(|x| x.1.as_str()).collect::<Vec<_>>(),
        ["stop", "blank"]
    );
    assert_eq!(
        (e[1].0.width, e[0].0.pixel(2, 2)),
        (16, 0xFFFF_0000),
        "fitted to the list's size"
    );
    // The same list again changes nothing.
    assert!(
        !app.with_taken_as::<DesignSurface, _>(surface, |app, s| apply(app, s, il, &e))
            .unwrap()
            .unwrap()
    );
    let text = app.get::<DesignSurface>(surface).unwrap().snapshot(&app);
    assert!(
        text.contains("'stop'") && text.contains("'blank'"),
        "{text}"
    );
    e2_undo(&mut app, surface);
    let il = app.find_component(root, "ImageList1").unwrap();
    assert!(entries(&app, il).is_empty());
}

#[test]
fn tree_items_keep_checks_states_bold_enabled_and_has_children() {
    final_forge::register_languages();
    use final_forge::designer::items_editor::{TreeModel, apply_items};
    let (mut app, _host, root, surface) = setup();
    let tv = e2_add(&mut app, surface, "TreeView", 16, 16);
    let lines: Vec<String> = [
        "Root\u{1}Expanded StateIndex=2 Checked Bold",
        "\tLeaf\u{1}Enabled=0",
        "Lazy\u{1}HasChildren",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let m = TreeModel::from_lines(&lines);
    assert!(apply_items(&mut app, surface.id(), tv, m.to_lines()).unwrap());
    let tv = app.find_component(root, "TreeView1").unwrap();
    let now = app
        .get_dyn(tv)
        .unwrap()
        .get_prop("Items")
        .and_then(|v| v.as_list())
        .unwrap();
    assert_eq!(now, lines);
    // An edit through the model keeps the others' attributes.
    let mut m = TreeModel::from_lines(&now);
    m.items[1].text = "Leaf 2".into();
    m.items[1].checked = 2;
    assert!(apply_items(&mut app, surface.id(), tv, m.to_lines()).unwrap());
    let tv = app.find_component(root, "TreeView1").unwrap();
    let now = app
        .get_dyn(tv)
        .unwrap()
        .get_prop("Items")
        .and_then(|v| v.as_list())
        .unwrap();
    assert_eq!(now[0], lines[0]);
    assert_eq!(now[1], "\tLeaf 2\u{1}Checked=2 Enabled=0");
}
