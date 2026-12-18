//! N7 accessibility: the tree screen readers get (roles, names, values,
//! states, items, bounds, focus), its AccessKit form, and actions coming
//! back (click, focus, set value, increment, item clicks, expand/collapse),
//! built headless.

use ccl::access::AccessibleRole as R;
use ccl::access::tree::{
    AccessAction, AccessActions, accesskit, build_control_tree, build_tree, item_of, node_id,
    perform_action, request_from_accesskit, to_accesskit,
};
use ccl::comctrls::{TrackBar, TreeView};
use ccl::grids::StringGrid;
use ccl::prelude::*;
use ccl::types::Point;

const FORM: &str = "object Form1: Form
  Caption = 'Sign up'
  Left = 100
  Top = 50
  Width = 400
  Height = 300
  object Label1: Label
    Left = 8
    Top = 8
    Caption = '&Name'
    FocusControl = Edit1
  end
  object Edit1: Edit
    Left = 80
    Top = 8
    Width = 120
    Text = 'Ada'
    Hint = 'Your full name'
    TabOrder = 0
  end
  object Edit2: Edit
    Left = 80
    Top = 40
    ReadOnly = True
    AccessibleName = 'Account id'
    TabOrder = 1
  end
  object CheckBox1: CheckBox
    Left = 8
    Top = 70
    Caption = 'Subscribe'
    Checked = True
    TabOrder = 2
  end
  object TrackBar1: TrackBar
    Left = 8
    Top = 100
    Width = 150
    Max = 10
    Position = 3
    TabOrder = 3
  end
  object OkButton: Button
    Left = 8
    Top = 140
    Caption = '&OK'
    Enabled = False
    TabOrder = 4
  end
  object Hidden: Button
    Caption = 'Hidden'
    Visible = False
  end
end
";

fn load() -> (App, ComponentId) {
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    let report = ccl::rfm::load_into(&mut app, form, FORM).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    app.show_form(form);
    (app, form.id())
}

#[test]
fn form_tree_roles_names_values_states() {
    let (app, form) = load();
    let tree = build_tree(&app, form).unwrap();
    assert_eq!(tree.root, node_id(form, None));
    let root = tree.get(tree.root).unwrap();
    assert_eq!(
        (root.info.role, root.info.name.as_str()),
        (R::Window, "Sign up")
    );
    // Hidden controls are left out; the rest are the form's children in order.
    assert!(tree.find("Hidden").is_none());
    let names: Vec<String> = tree
        .children_of(tree.root)
        .iter()
        .map(|n| n.info.name.clone())
        .collect();
    assert_eq!(names, ["Name", "Name", "Account id", "Subscribe", "", "OK"]);

    let edit = tree
        .find("Name")
        .filter(|n| n.info.role == R::Text)
        .or_else(|| tree.nodes.iter().find(|n| n.info.role == R::Text));
    let edit = edit.unwrap();
    assert_eq!(edit.info.value.as_deref(), Some("Ada"));
    assert_eq!(edit.info.description, "Your full name");
    assert!(
        edit.actions
            .contains(AccessActions::SET_VALUE | AccessActions::FOCUS)
    );

    let id2 = tree.find("Account id").unwrap();
    assert!(id2.info.states.read_only);
    assert!(
        !id2.actions.contains(AccessActions::SET_VALUE),
        "read-only fields take no value"
    );

    let check = tree.find("Subscribe").unwrap();
    assert_eq!(
        (check.info.role, check.info.states.checked),
        (R::CheckButton, Some(true))
    );
    assert!(check.actions.contains(AccessActions::CLICK));

    let ok = tree.find("OK").unwrap();
    assert!(ok.info.states.unavailable);
    assert_eq!(ok.info.keyboard_shortcut, "Alt+O");
    assert_eq!(ok.actions, AccessActions::NONE, "disabled: no actions");

    let slider = tree
        .nodes
        .iter()
        .find(|n| n.info.role == R::Slider)
        .unwrap();
    let v = slider.numeric.unwrap();
    assert_eq!((v.value, v.min, v.max), (3.0, 0.0, 10.0));
    assert!(
        slider
            .actions
            .contains(AccessActions::INCREMENT | AccessActions::DECREMENT)
    );

    // Bounds are on the screen: inside the form's client area.
    assert!(root.info.bounds.width() > 0);
    let label = tree
        .nodes
        .iter()
        .find(|n| n.info.role == R::StaticText)
        .unwrap();
    assert_eq!(label.info.bounds.left - root.info.bounds.left, 8);
    assert_eq!(label.info.bounds.top - root.info.bounds.top, 8);

    let dump = tree.dump();
    assert!(dump.starts_with("Window \"Sign up\"\n"), "{dump}");
    assert!(
        dump.contains("  CheckButton \"Subscribe\" [checked]"),
        "{dump}"
    );
}

#[test]
fn focus_follows_the_application() {
    let (mut app, form) = load();
    let edit1 = app.find::<Edit>(form, "Edit1").unwrap();
    assert!(app.set_focus(edit1.id()));
    let tree = build_tree(&app, form).unwrap();
    assert_eq!(tree.focus, node_id(edit1.id(), None));
    assert!(tree.get(tree.focus).unwrap().info.states.focused);
}

#[test]
fn actions_click_focus_set_value_and_range() {
    let (mut app, form) = load();
    let edit1 = app.find::<Edit>(form, "Edit1").unwrap();
    let edit2 = app.find::<Edit>(form, "Edit2").unwrap();
    let check = app.find::<CheckBox>(form, "CheckBox1").unwrap();
    let track = app.find::<TrackBar>(form, "TrackBar1").unwrap();
    let ok = app.find::<Button>(form, "OkButton").unwrap();

    assert!(perform_action(
        &mut app,
        edit1.id(),
        None,
        &AccessAction::SetValue("Grace".into())
    ));
    assert_eq!(app[edit1].text(), "Grace");
    assert!(
        !perform_action(
            &mut app,
            edit2.id(),
            None,
            &AccessAction::SetValue("x".into())
        ),
        "read-only"
    );
    assert!(perform_action(
        &mut app,
        edit1.id(),
        None,
        &AccessAction::Focus
    ));
    assert_eq!(app.focused(), Some(edit1.id()));

    assert!(perform_action(
        &mut app,
        check.id(),
        None,
        &AccessAction::Click
    ));
    assert!(!app[check].checked(), "a click toggles it");

    assert!(perform_action(
        &mut app,
        track.id(),
        None,
        &AccessAction::Increment
    ));
    assert_eq!(app[track].position(), 4);
    assert!(perform_action(
        &mut app,
        track.id(),
        None,
        &AccessAction::SetNumericValue(42.0)
    ));
    assert_eq!(app[track].position(), 10, "clamped to Max");
    assert!(perform_action(
        &mut app,
        track.id(),
        None,
        &AccessAction::SetValue("2".into())
    ));
    assert_eq!(app[track].position(), 2);

    let clicks = std::rc::Rc::new(std::cell::Cell::new(0));
    let c = clicks.clone();
    app[ok]
        .ctl_mut()
        .on_click
        .set(move |_, _, _| c.set(c.get() + 1));
    assert!(
        !perform_action(&mut app, ok.id(), None, &AccessAction::Click),
        "disabled"
    );
    app[ok].set_enabled(true);
    assert!(perform_action(
        &mut app,
        ok.id(),
        None,
        &AccessAction::Click
    ));
    assert_eq!(clicks.get(), 1);
}

#[test]
fn grid_rows_and_cells() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let g = app.create_control::<StringGrid>(Some(f.id()), f.id());
    {
        let g = app.get_mut::<StringGrid>(g).unwrap();
        g.ctl_mut().set_bounds(0, 0, 400, 200);
        g.set_col_count(3);
        g.set_row_count(4);
        for (c, h) in ["#", "Name", "Age"].iter().enumerate() {
            g.set_cell(c, 0, *h);
        }
        g.set_cell(1, 1, "Ada");
        g.set_cell(2, 1, "36");
        g.set_cell(1, 2, "Alan");
    }
    app.show_form(f);
    let tree = build_control_tree(&app, g.id()).unwrap();
    let grid = tree.get(tree.root).unwrap();
    assert_eq!(grid.info.role, R::Table);
    let rows = tree.children_of(tree.root);
    assert_eq!(rows.len(), 4);
    assert!(rows.iter().all(|r| r.info.role == R::Row));
    let header = tree.children_of(rows[0].node);
    assert_eq!(
        header
            .iter()
            .map(|c| (c.info.role, c.info.name.as_str()))
            .collect::<Vec<_>>(),
        [
            (R::ColumnHeader, "#"),
            (R::ColumnHeader, "Name"),
            (R::ColumnHeader, "Age")
        ]
    );
    let ada = tree.find("Ada").unwrap();
    assert_eq!(ada.info.role, R::Cell);
    assert!(ada.info.states.selected, "the current cell (1, 1)");
    assert!(ada.actions.contains(AccessActions::CLICK));
    // Click a cell: it becomes current.
    // Row 2's name is its one non-empty cell; the cell is the Cell node.
    let alan = tree
        .nodes
        .iter()
        .find(|n| n.info.name == "Alan" && n.info.role == R::Cell)
        .unwrap();
    assert_eq!(tree.find("Alan").unwrap().info.role, R::Row);
    assert!(perform_action(
        &mut app,
        g.id(),
        alan.item,
        &AccessAction::Click
    ));
    assert_eq!((app[g].col(), app[g].row()), (1, 2));
    let tree = build_control_tree(&app, g.id()).unwrap();
    assert!(
        tree.nodes
            .iter()
            .any(|n| n.info.name == "Alan" && n.info.role == R::Cell && n.info.states.selected)
    );
    assert!(!tree.find("Ada").unwrap().info.states.selected);
}

#[test]
fn tree_view_nodes_expand_and_select() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let tv = app.create_control::<TreeView>(Some(f.id()), f.id());
    let (fruit, apple) = app
        .with_taken_as::<TreeView, _>(tv.id(), |app, t| {
            let fruit = t.add_node(app, None, "Fruit");
            let apple = t.add_node(app, Some(fruit), "Apple");
            t.add_node(app, None, "Vegetables");
            (fruit, apple)
        })
        .unwrap();
    app.show_form(f);
    let tree = build_control_tree(&app, tv.id()).unwrap();
    assert_eq!(tree.get(tree.root).unwrap().info.role, R::Outline);
    let n = tree.find("Fruit").unwrap();
    assert_eq!(
        (n.info.role, n.info.states.expanded),
        (R::OutlineItem, Some(false))
    );
    assert!(n.actions.contains(AccessActions::EXPAND));
    assert!(
        tree.find("Apple").is_none(),
        "collapsed: children not shown"
    );
    assert_eq!(
        tree.find("Vegetables").unwrap().info.states.expanded,
        None,
        "a leaf"
    );

    assert!(perform_action(
        &mut app,
        tv.id(),
        Some(fruit as u32),
        &AccessAction::Expand
    ));
    let tree = build_control_tree(&app, tv.id()).unwrap();
    let n = tree.find("Fruit").unwrap();
    assert_eq!(n.info.states.expanded, Some(true));
    let kids = tree.children_of(n.node);
    assert_eq!(
        kids.iter()
            .map(|k| k.info.name.as_str())
            .collect::<Vec<_>>(),
        ["Apple"]
    );

    assert!(perform_action(
        &mut app,
        tv.id(),
        Some(apple as u32),
        &AccessAction::Click
    ));
    assert_eq!(app[tv].selected(), Some(apple));
    assert!(perform_action(
        &mut app,
        tv.id(),
        Some(fruit as u32),
        &AccessAction::Collapse
    ));
    assert!(!app[tv].items().get(fruit).unwrap().expanded);
}

#[test]
fn a_long_tree_tells_the_rows_in_view_and_the_selected_node() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let tv = app.create_control::<TreeView>(Some(f.id()), f.id());
    app[tv].ctl_mut().set_bounds(0, 0, 200, 100);
    let items = app[tv].items_mut();
    let first = items.add(None, "first");
    let deep = items.add(Some(first), "deep");
    let deepest = items.add(Some(deep), "deepest");
    let big = items.add(None, "big");
    let kids: Vec<_> = (0..2000)
        .map(|i| items.add(Some(big), format!("kid {i}")))
        .collect();
    for n in [first, deep, big] {
        items.get_mut(n).unwrap().expanded = true;
    }
    app.show_form(f);
    let names = |app: &App| -> Vec<String> {
        let tree = build_control_tree(app, tv.id()).unwrap();
        tree.nodes.iter().map(|n| n.info.name.clone()).collect()
    };
    // Scrolled far down, with nothing selected: the rows in view, under their
    // parent.
    let top = 4 + 1500;
    app[tv].set_selected(None);
    app[tv].set_top_index(top);
    let shown = names(&app);
    assert!(shown.len() < 20, "{} items", shown.len());
    assert_eq!(shown[1..4], ["big", "kid 1500", "kid 1501"]);
    // The selected node above, in another branch and among the siblings, and
    // below.
    for (node, path) in [
        (deepest, vec!["first", "deep", "deepest"]),
        (kids[3], vec!["big", "kid 3"]),
        (kids[1999], vec!["big", "kid 1999"]),
    ] {
        app[tv].set_selected(Some(node));
        app[tv].set_top_index(top);
        let tree = build_control_tree(&app, tv.id()).unwrap();
        assert!(tree.nodes.len() < 20, "{} items", tree.nodes.len());
        let mut at = tree.root;
        for name in &path {
            let kids = tree.children_of(at);
            let n = kids.iter().find(|n| n.info.name == *name);
            at = n
                .unwrap_or_else(|| panic!("no {name}:\n{}", tree.dump()))
                .node;
        }
        assert!(tree.get(at).unwrap().info.states.selected);
        assert!(tree.find("kid 1500").is_some());
        // Siblings keep their order.
        let big = tree.children_of(tree.find("big").unwrap().node);
        let order: Vec<usize> = big
            .iter()
            .map(|n| n.info.name["kid ".len()..].parse().unwrap())
            .collect();
        assert!(order.is_sorted(), "{order:?}");
    }
    // Not scrolled: the rows from the top.
    app[tv].set_selected(None);
    app[tv].set_top_index(0);
    assert_eq!(
        names(&app)[1..6],
        ["first", "deep", "deepest", "big", "kid 0"]
    );
}

#[cfg(feature = "tabbar")]
#[test]
fn tab_bar_tabs_are_items() {
    use ccl::tabbar::TabBar;
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let tb = app.create_control::<TabBar>(Some(f.id()), f.id());
    {
        let t = app.get_mut::<TabBar>(tb).unwrap();
        t.ctl_mut().set_bounds(0, 0, 400, 28);
        for s in ["One", "Two", "Three"] {
            t.add_tab(s);
        }
        t.set_tab_index(1);
    }
    app.show_form(f);
    let tree = build_control_tree(&app, tb.id()).unwrap();
    assert_eq!(tree.get(tree.root).unwrap().info.role, R::PageTabList);
    let tabs = tree.children_of(tree.root);
    assert_eq!(
        tabs.iter()
            .map(|t| (t.info.role, t.info.name.as_str(), t.info.states.selected))
            .collect::<Vec<_>>(),
        [
            (R::PageTab, "One", false),
            (R::PageTab, "Two", true),
            (R::PageTab, "Three", false)
        ]
    );
    // Tabs have their own rectangles, left to right.
    assert!(tabs[0].info.bounds.right <= tabs[1].info.bounds.left + 1);
    assert!(perform_action(
        &mut app,
        tb.id(),
        tabs[2].item,
        &AccessAction::Click
    ));
    assert_eq!(app[tb].tab_index(), 2);
}

#[test]
fn a_db_grid_tells_its_records() {
    use ccl::db::{self, DBGrid};
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let rfm = "object F: Form
  object People: MemDataSet
    FieldDefs = <
      item
        Name = 'Name'
      end>
    Active = True
  end
  object S: DataSource
    DataSet = People
  end
  object G: DBGrid
    DataSource = S
    Width = 300
    Height = 200
  end
end
";
    ccl::rfm::load_into(&mut app, f, rfm).unwrap();
    app.show_form(f);
    app.idle();
    let people = app.find_component(f.id(), "People").unwrap();
    for n in ["Ada", "Grace", "Linus"] {
        db::append_record(&mut app, people, &[Some(n.into())]).unwrap();
    }
    app.idle();
    let grid = app.find::<DBGrid>(f.id(), "G").unwrap();
    let tree = build_control_tree(&app, grid.id()).unwrap();
    assert_eq!(tree.get(tree.root).unwrap().info.role, R::Table);
    let rows = tree.children_of(tree.root);
    assert_eq!(rows[0].info.name, "Name");
    assert_eq!(rows[2].info.name, "Grace");
    assert_eq!(tree.children_of(rows[0].node)[1].info.role, R::ColumnHeader);
    let cell = tree.children_of(rows[2].node)[1];
    assert_eq!(
        (cell.info.role, cell.info.name.as_str()),
        (R::Cell, "Grace")
    );
    // A click makes the record current, not only the cell.
    assert!(perform_action(
        &mut app,
        grid.id(),
        cell.item,
        &AccessAction::Click
    ));
    assert_eq!(db::data_set(&app, people).unwrap().rec_no(), 1);
    let tree = build_control_tree(&app, grid.id()).unwrap();
    let cell = tree.get(cell.node).unwrap();
    assert!(cell.info.states.selected);
}

#[test]
fn a_rich_edit_tells_its_text() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let e = app.create_control::<ccl::richedit::RichEdit>(Some(f.id()), f.id());
    app[e].set_text("first\nsecond");
    app.show_form(f);
    let tell = |app: &App| {
        let tree = build_control_tree(app, e.id()).unwrap();
        tree.get(tree.root).unwrap().clone()
    };
    let n = tell(&app);
    assert_eq!(n.info.role, R::Text);
    assert_eq!(n.info.value.as_deref(), Some("first\nsecond"));
    assert!(n.info.states.multi_line);
    // A huge text is cut, between characters.
    app[e].set_text(&"\u{4e2d}".repeat(50_000));
    let value = tell(&app).info.value.unwrap();
    assert!(value.len() > 60_000 && value.len() <= 64 * 1024);
}

#[cfg(feature = "terminal")]
#[test]
fn a_terminal_tells_its_last_lines() {
    use ccl::extra::terminal::Terminal;
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let t = app.create_control::<Terminal>(Some(f.id()), f.id());
    app.show_form(f);
    app[t].feed(b"$ echo hi\r\nhi\r\n$ ");
    let tell = |app: &App| {
        let tree = build_control_tree(app, t.id()).unwrap();
        tree.get(tree.root).unwrap().clone()
    };
    let n = tell(&app);
    assert_eq!((n.info.role, n.info.name.as_str()), (R::Text, "Terminal"));
    assert_eq!(n.info.value.as_deref(), Some("$ echo hi\nhi\n$\n"));
    assert!(n.info.states.multi_line && n.info.states.read_only);
    assert!(!n.actions.contains(AccessActions::SET_VALUE));
    // Of a long history the end.
    let lines: String = (0..9000).map(|i| format!("output line {i}\r\n")).collect();
    app[t].feed(b"\x1b]0;make\x07");
    app[t].feed(lines.as_bytes());
    let n = tell(&app);
    assert_eq!(n.info.name, "make");
    let value = n.info.value.unwrap();
    assert!(value.ends_with("output line 8999\n"));
    assert!(
        value.len() > 30_000 && value.len() < 100_000,
        "{}",
        value.len()
    );
    // Of a full-screen program its screen.
    app[t].feed(b"\x1b[?1049h\x1b[Heditor");
    assert_eq!(tell(&app).info.value.as_deref(), Some("editor\n"));
}

#[cfg(feature = "toggleswitch")]
#[test]
fn toggle_switch_is_a_check_button() {
    use ccl::toggleswitch::ToggleSwitch;
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let ts = app.create_control::<ToggleSwitch>(Some(f.id()), f.id());
    app[ts].ctl_mut().set_caption("Wi-Fi");
    app.show_form(f);
    let tree = build_control_tree(&app, ts.id()).unwrap();
    let n = tree.get(tree.root).unwrap();
    assert_eq!(
        (n.info.role, n.info.name.as_str(), n.info.states.checked),
        (R::CheckButton, "Wi-Fi", Some(false))
    );
    assert!(perform_action(
        &mut app,
        ts.id(),
        None,
        &AccessAction::Click
    ));
    assert!(app[ts].is_on());
    let tree = build_control_tree(&app, ts.id()).unwrap();
    assert_eq!(tree.get(tree.root).unwrap().info.states.checked, Some(true));
}

#[test]
fn accesskit_update_and_requests() {
    let (app, form) = load();
    let tree = build_tree(&app, form).unwrap();
    let root = tree.get(tree.root).unwrap().info.bounds;
    let update = to_accesskit(&tree, Point::new(root.left, root.top), 2.0);
    assert_eq!(update.nodes.len(), tree.nodes.len());
    assert_eq!(update.tree.as_ref().unwrap().root.0, tree.root);
    assert_eq!(
        update.tree.as_ref().unwrap().toolkit_name.as_deref(),
        Some("CCL")
    );
    let check = tree.find("Subscribe").unwrap();
    let (_, node) = update
        .nodes
        .iter()
        .find(|(id, _)| id.0 == check.node)
        .unwrap();
    assert_eq!(node.role(), accesskit::Role::CheckBox);
    assert_eq!(node.label(), Some("Subscribe"));
    assert_eq!(node.toggled(), Some(accesskit::Toggled::True));
    assert!(node.supports_action(accesskit::Action::Click));
    let b = node.bounds().unwrap();
    // 2x scale, relative to the client origin: Left 8 -> 16.
    assert_eq!((b.x0, b.y0), (16.0, 140.0));
    let ok = tree.find("OK").unwrap();
    let (_, node) = update.nodes.iter().find(|(id, _)| id.0 == ok.node).unwrap();
    assert!(node.is_disabled());

    let req = accesskit::ActionRequest {
        action: accesskit::Action::SetValue,
        target_tree: accesskit::TreeId::ROOT,
        target_node: accesskit::NodeId(node_id(form, Some(7))),
        data: Some(accesskit::ActionData::NumericValue(5.0)),
    };
    let (n, a) = request_from_accesskit(&req).unwrap();
    assert_eq!(
        (item_of(n), a),
        (Some(7), AccessAction::SetNumericValue(5.0))
    );
    let req = accesskit::ActionRequest {
        action: accesskit::Action::ShowContextMenu,
        data: None,
        ..req
    };
    assert!(request_from_accesskit(&req).is_none());
}
