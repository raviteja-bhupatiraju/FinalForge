//! Data-aware controls: the lookup combo box, the grid, the navigator and the radio group.
#![cfg(feature = "db-csv")]

use super::db_support::{PEOPLE, add_people, form, texts};
use ccl::db::{self, DBGrid};
use ccl::prelude::*;

#[test]
fn a_lookup_combo_box_writes_the_key_field() {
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
  object CitySource: DataSource
    DataSet = Cities
  end
  object People: MemDataSet
    FieldDefs = <
      item
        Name = 'name'
      end
      item
        Name = 'home'
      end>
    Active = True
  end
  object PeopleSource: DataSource
    DataSet = People
  end
  object Home: DBLookupComboBox
    DataSource = PeopleSource
    DataField = 'home'
    ListSource = CitySource
    KeyField = 'code'
    ListField = 'city'
  end
  object Homes: DBLookupListBox
    DataSource = PeopleSource
    DataField = 'home'
    ListSource = CitySource
    KeyField = 'code'
    ListField = 'city;code'
  end
  object Choice: DBRadioGroup
    DataSource = PeopleSource
    DataField = 'name'
    Items.Strings = (
      'Ada Lovelace'
      'Grace Hopper')
    Values.Strings = (
      'Ada'
      'Grace')
  end
end
";
    let mut app = App::headless();
    let f = form(&mut app, rfm);
    let cities = app.find_component(f, "Cities").unwrap();
    let people = app.find_component(f, "People").unwrap();
    db::append_record(&mut app, cities, &[Some("OSL".into()), Some("Oslo".into())]).unwrap();
    db::append_record(&mut app, cities, &[Some("LIM".into()), Some("Lima".into())]).unwrap();
    db::append_record(&mut app, people, &[Some("Ada".into()), Some("OSL".into())]).unwrap();
    app.idle();
    app.idle();
    let combo = app.find::<db::DBLookupComboBox>(f, "Home").unwrap();
    let list = app.find::<db::DBLookupListBox>(f, "Homes").unwrap();
    let radio = app.find::<db::DBRadioGroup>(f, "Choice").unwrap();
    assert_eq!(app[combo].text(), "Oslo");
    assert_eq!(app[list].selected_item(), "Oslo  OSL");
    assert_eq!(
        app[radio].item_index(),
        0,
        "the field's value is the first entry's Values entry"
    );
    // Choosing writes the key.
    app.with_taken_as::<db::DBLookupComboBox, _>(combo, |app, c| c.choose(app, 1));
    app.idle();
    assert_eq!(
        db::data_set(&app, people).unwrap().get("home").as_string(),
        "LIM"
    );
    app.idle();
    assert_eq!(
        app[list].selected_item(),
        "Lima  LIM",
        "the other control follows"
    );
    app.with_taken_as::<db::DBRadioGroup, _>(radio, |app, r| r.choose(app, 1));
    app.idle();
    assert_eq!(
        db::data_set(&app, people).unwrap().get("name").as_string(),
        "Grace"
    );
    // The drop-down: a list under the combo box; a click in it chooses.
    app.with_taken_as::<db::DBLookupComboBox, _>(combo, |app, c| c.drop_down(app));
    assert!(app[combo].dropped_down());
    let text = ccl::rfm::write(&app, f);
    assert!(
        text.contains("ListSource = CitySource")
            && text.contains("KeyField = 'code'")
            && text.contains("Values.Strings"),
        "{text}"
    );
}

#[test]
fn the_grid_selects_rows_and_draws_cells() {
    let rfm = "object Form1: Form
  object People: MemDataSet
    FieldDefs = <
      item
        Name = 'name'
      end
      item
        Name = 'member'
        DataType = ftBoolean
      end>
    Active = True
  end
  object S: DataSource
    DataSet = People
  end
  object G: DBGrid
    DataSource = S
    Options = [dgTitles, dgIndicator, dgColLines, dgRowLines, dgRowSelect, dgMultiSelect]
    AlternateColor = clInfoBk
  end
end
";
    let mut app = App::new(Box::new(
        ccl::widgetsets::text::TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let f = form(&mut app, rfm);
    let people = app.find_component(f, "People").unwrap();
    for (n, m) in [("Ada", true), ("Grace", false), ("Linus", true)] {
        db::append_record(&mut app, people, &[Some(n.into()), Some(m.into())]).unwrap();
    }
    app.idle();
    let grid = app.find::<DBGrid>(f, "G").unwrap();
    assert!(
        app[grid]
            .grid()
            .options()
            .contains(ccl::grids::GridOption::RowSelect)
    );
    assert!(
        !app[grid]
            .grid()
            .options()
            .contains(ccl::grids::GridOption::Editing),
        "no dgEditing"
    );
    let click = |app: &mut App, row: usize, shift: ShiftState| {
        app.with_taken_as::<DBGrid, _>(grid, |app, g| {
            let r = g.grid().cell_rect(1, row);
            let mut a = ccl::messages::MouseArgs {
                button: MouseButton::Left,
                shift,
                x: r.left + 3,
                y: r.top + 3,
            };
            g.mouse_down(app, &mut a);
            g.mouse_up(app, &mut a);
        });
    };
    click(&mut app, 1, ShiftState::of(&[ShiftKey::Ctrl]));
    click(&mut app, 3, ShiftState::of(&[ShiftKey::Ctrl]));
    assert_eq!(app[grid].selected_rows().len(), 2);
    let core = db::data_set(&app, people).unwrap();
    let names: Vec<String> = app[grid]
        .selected_rows()
        .iter()
        .map(|b| {
            core.record(core.bookmark_position(*b).unwrap())
                .unwrap()
                .values[0]
                .display()
        })
        .collect();
    assert_eq!(names, ["Ada", "Linus"]);
    click(&mut app, 2, ShiftState::of(&[ShiftKey::Shift]));
    assert_eq!(app[grid].selected_rows().len(), 2, "Linus to Grace");
    click(&mut app, 1, ShiftState::empty());
    assert!(app[grid].selected_rows().is_empty());
    // A title click: `OnTitleClick`, and a sort with `SortOnTitleClick`.
    let clicked: std::rc::Rc<std::cell::RefCell<String>> = Default::default();
    let c = clicked.clone();
    app[grid]
        .on_title_click
        .set(move |_, _, a| *c.borrow_mut() = a.field_name.clone());
    app[grid].sort_on_title_click = true;
    click(&mut app, 0, ShiftState::empty());
    assert_eq!(*clicked.borrow(), "name");
    assert_eq!(
        db::data_set(&app, people).unwrap().index_field_names(),
        "name"
    );
    click(&mut app, 0, ShiftState::empty());
    app.idle();
    assert_eq!(texts(&app, people, "name"), ["Linus", "Grace", "Ada"]);
    // `OnDrawColumnCell` draws on the text widgetset.
    let drawn: std::rc::Rc<std::cell::RefCell<Vec<String>>> = Default::default();
    let d = drawn.clone();
    app[grid].on_draw_column_cell.set(move |_, _, canvas, a| {
        d.borrow_mut().push(format!("{}:{}", a.field_name, a.text));
        ccl::db::grid::default_draw_column_cell(canvas, a);
    });
    app[grid].ctl_mut().invalidate();
    app.idle();
    let _ = app
        .widgetset_as::<ccl::widgetsets::text::TextWidgetset>()
        .unwrap()
        .render_of(f)
        .unwrap()
        .to_string();
    assert!(
        drawn.borrow().iter().any(|s| s == "name:Linus"),
        "{:?}",
        drawn.borrow()
    );
    // `Options` streams.
    let text = ccl::rfm::write(&app, f);
    assert!(
        text.contains("dgMultiSelect") && text.contains("AlternateColor = clInfoBk"),
        "{text}"
    );
}

#[test]
fn the_navigator_asks_before_acting() {
    let rfm = PEOPLE.replace("end\nend\n", "end\n  object Nav: DBNavigator\n    DataSource = S\n    ConfirmDelete = False\n    Flat = True\n    Direction = nbdVertical\n    Hints.Strings = (\n      'Go to the first')\n  end\nend\n");
    let mut app = App::headless();
    let f = form(&mut app, &rfm);
    let people = app.find_component(f, "People").unwrap();
    add_people(&mut app, people);
    let nav = app.find::<db::DBNavigator>(f, "Nav").unwrap();
    app[nav]
        .before_action
        .set(|_, _, a| a.abort = a.button == db::NavigateButton::Delete);
    app.with_taken_as::<db::DBNavigator, _>(nav, |app, n| {
        n.click_button(app, db::NavigateButton::Delete)
    });
    assert_eq!(
        db::data_set(&app, people).unwrap().record_count(),
        4,
        "BeforeAction stopped the delete"
    );
    app.with_taken_as::<db::DBNavigator, _>(nav, |app, n| {
        n.click_button(app, db::NavigateButton::First)
    });
    assert_eq!(db::data_set(&app, people).unwrap().rec_no(), 0);
    let text = ccl::rfm::write(&app, f);
    assert!(
        text.contains("Flat = True")
            && text.contains("Direction = nbdVertical")
            && text.contains("'Go to the first'"),
        "{text}"
    );
}

/// A data-aware radio group draws radio buttons: round boxes, not squares.
#[test]
fn db_radio_group_draws_round_radio_buttons() {
    use ccl::controls::PaintInfo;
    use ccl::graphics::RecordingCanvas;
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let r = app.create_control::<db::DBRadioGroup>(Some(f.id()), f.id());
    app.control_mut(r)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 200, 100);
    app[r].set_items(vec!["One".into(), "Two".into()]);
    app[r].set_item_index(1);
    let info = PaintInfo {
        color: Color::BTN_FACE,
        font: Font::default(),
        enabled: true,
        focused: false,
        client: Rect::new(0, 0, 200, 100),
    };
    let mut c = RecordingCanvas::new();
    c.metrics = None;
    app[r].paint(&mut c, &info);
    // No 13-pixel square frames; the round outlines are drawn as lines.
    let width = |op: &str| {
        let n: Vec<i32> = op
            .split(|ch: char| !ch.is_ascii_digit())
            .filter_map(|s| s.parse().ok())
            .collect();
        n[2] - n[0]
    };
    assert!(
        !c.ops
            .iter()
            .any(|o| o.starts_with("frame") && width(o) == 13),
        "{:?}",
        c.ops
    );
    assert!(
        c.ops.iter().filter(|o| o.starts_with("line")).count() >= 2 * 12,
        "{:?}",
        c.ops
    );
}
