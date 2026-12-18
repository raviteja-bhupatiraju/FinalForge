//! Package C tests: `TreeView` (check boxes, label editing, multi-select,
//! sorting, lazy children, owner draw, streaming, hit tests).

use std::cell::RefCell;
use std::rc::Rc;

use ccl::comctrls::{
    NodeAttachMode, TreeCheckArgs, TreeEditedArgs, TreeEditingArgs, TreeExpandArgs, TreeHitTest,
    TreeNodeArgs, TreeSortType,
};
use ccl::prelude::*;
use ccl::stdctrls::CheckBoxState;
use ccl::widgetsets::text::TextWidgetset;

#[test]
fn deleting_a_wide_node_takes_linear_time() {
    const WIDE: usize = 100_000;
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let t = app.create_control::<TreeView>(Some(f.id()), f.id());
    let deleted = Rc::new(RefCell::new(0));
    let seen = deleted.clone();
    app[t]
        .on_deletion
        .set(move |_, _, _: &mut TreeNodeArgs| *seen.borrow_mut() += 1);
    let items = app[t].items_mut();
    let keep = items.add(None, "keep");
    let wide = items.add(None, "wide");
    let kids: Vec<_> = (0..WIDE).map(|_| items.add(Some(wide), "")).collect();
    app[t].set_multi_select(true);
    app[t].select_nodes(&kids[..WIDE / 10]);
    let start = std::time::Instant::now();
    app.with_taken_as::<TreeView, _>(t, |app, tv| tv.delete_node(app, wide));
    let took = start.elapsed();
    assert!(took < std::time::Duration::from_secs(2), "{took:?}");
    assert_eq!(*deleted.borrow(), WIDE + 1);
    assert_eq!(app[t].items().count(), 1);
    assert_eq!(app[t].items().roots(), [keep]);
    assert!(app[t].selections().is_empty() && app[t].selected().is_none());
}

fn click(app: &mut App, t: Handle<TreeView>, x: i32, y: i32, shift: ShiftState) {
    app.with_taken_as::<TreeView, _>(t, |app, tv| {
        tv.mouse_down(
            app,
            &mut MouseArgs {
                button: MouseButton::Left,
                shift,
                x,
                y,
            },
        );
        tv.mouse_up(
            app,
            &mut MouseArgs {
                button: MouseButton::Left,
                shift,
                x,
                y,
            },
        );
    });
}

fn key(app: &mut App, t: Handle<TreeView>, k: VirtualKey) {
    app.with_taken_as::<TreeView, _>(t, |app, tv| {
        tv.key_down(
            app,
            &mut KeyArgs {
                key: Some(k),
                shift: ShiftState::empty(),
            },
        )
    });
}

/// The client `y` of the middle of visible row `row`.
fn row_y(app: &App, t: Handle<TreeView>, row: i32) -> i32 {
    let rh = app[t].row_height(app.metrics());
    row * rh + rh / 2
}

#[test]
fn check_boxes_cascade_three_states() {
    let mut app = App::headless();
    let t = app.create::<TreeView>(None);
    let (root, a, b) = {
        let tv = &mut app[t];
        tv.set_checkboxes(true);
        let root = tv.items_mut().add(None, "root");
        let a = tv.items_mut().add(Some(root), "a");
        let b = tv.items_mut().add(Some(root), "b");
        tv.items_mut().get_mut(root).unwrap().expanded = true;
        (root, a, b)
    };
    let seen = Rc::new(RefCell::new(Vec::new()));
    let s = seen.clone();
    app[t]
        .on_check_state_changed
        .set(move |_, _, a: &mut TreeCheckArgs| s.borrow_mut().push((a.node, a.state)));
    app.with_taken_as::<TreeView, _>(t, |app, tv| {
        tv.set_check_state(app, a, CheckBoxState::Checked)
    });
    assert_eq!(app[t].check_state(root), CheckBoxState::Grayed);
    app.with_taken_as::<TreeView, _>(t, |app, tv| {
        tv.set_check_state(app, b, CheckBoxState::Checked)
    });
    assert_eq!(app[t].check_state(root), CheckBoxState::Checked);
    // A click on the root's check box unchecks the whole subtree.
    let y = row_y(&app, t, 0);
    assert_eq!(
        app[t].get_hit_test_info_at(&app, 24, y),
        TreeHitTest::OnStateIcon
    );
    click(&mut app, t, 24, y, ShiftState::empty());
    assert_eq!(
        [root, a, b].map(|n| app[t].check_state(n)),
        [CheckBoxState::Unchecked; 3]
    );
    assert_eq!(
        seen.borrow().last(),
        Some(&(root, CheckBoxState::Unchecked))
    );
    // Space on the selected node checks it.
    app.with_taken_as::<TreeView, _>(t, |app, tv| tv.select(app, Some(b)));
    key(&mut app, t, VirtualKey::SPACE);
    assert_eq!(app[t].check_state(root), CheckBoxState::Grayed);
    // The states stream with the items.
    let lines = app[t].items().to_lines();
    assert!(lines[0].ends_with("Expanded Checked=2"), "{lines:?}");
    let mut copy = ccl::comctrls::TreeNodes::default();
    copy.set_lines(&lines);
    assert_eq!(copy.to_lines(), lines);
}

#[test]
fn label_edit_is_vetoed_and_edited() {
    let mut app = App::headless();
    let t = app.create::<TreeView>(None);
    let (locked, free) = {
        let tv = &mut app[t];
        (
            tv.items_mut().add(None, "locked"),
            tv.items_mut().add(None, "free"),
        )
    };
    // ReadOnly refuses editing (false by default, as in the VCL).
    assert!(!app[t].read_only());
    app[t].set_read_only(true);
    assert!(
        !app.with_taken_as::<TreeView, _>(t, |app, tv| tv.edit_node(app, free))
            .unwrap()
    );
    app[t].set_read_only(false);
    app[t]
        .on_editing
        .set(move |_, _, a: &mut TreeEditingArgs| a.allow = a.node != locked);
    app[t]
        .on_edited
        .set(|_, _, a: &mut TreeEditedArgs| a.text = a.text.to_uppercase());
    assert!(
        !app.with_taken_as::<TreeView, _>(t, |app, tv| tv.edit_node(app, locked))
            .unwrap()
    );
    assert!(!app[t].is_editing());
    // F2 edits the selected node; typing replaces the selected text.
    app.with_taken_as::<TreeView, _>(t, |app, tv| tv.select(app, Some(free)));
    key(&mut app, t, VirtualKey(0x71));
    assert_eq!(app[t].edit_text(), Some((free, "free".to_string())));
    for ch in "new name".chars() {
        app.with_taken_as::<TreeView, _>(t, |app, tv| {
            tv.key_press(app, &mut KeyPressArgs { ch: Some(ch) })
        });
    }
    key(&mut app, t, VirtualKey::RETURN);
    assert!(!app[t].is_editing());
    assert_eq!(app[t].items().get(free).unwrap().text, "NEW NAME");
    // Escape cancels.
    app.with_taken_as::<TreeView, _>(t, |app, tv| tv.edit_node(app, free));
    app.with_taken_as::<TreeView, _>(t, |app, tv| {
        tv.key_press(app, &mut KeyPressArgs { ch: Some('x') })
    });
    key(&mut app, t, VirtualKey::ESCAPE);
    assert_eq!(app[t].items().get(free).unwrap().text, "NEW NAME");
}

#[test]
fn multi_select_with_shift_and_ctrl() {
    // Pixel rows: all five fit (on a character grid the frame takes a cell row above and below).
    let mut app = App::new(Box::new(ccl::widgetset::NoGui::pixel()));
    let t = app.create::<TreeView>(None);
    let n: Vec<NodeId> = (0..5)
        .map(|i| app[t].items_mut().add(None, format!("node{i}")))
        .collect();
    app[t].set_multi_select(true);
    app[t].set_multi_select_style(ccl::comctrls::MultiSelectStyles::of(&[
        ccl::comctrls::MultiSelectStyle::ControlSelect,
        ccl::comctrls::MultiSelectStyle::ShiftSelect,
    ]));
    let changes = Rc::new(RefCell::new(0));
    let c = changes.clone();
    app[t]
        .on_change
        .set(move |_, _, _: &mut TreeNodeArgs| *c.borrow_mut() += 1);
    let x = 40;
    let y1 = row_y(&app, t, 1);
    let y3 = row_y(&app, t, 3);
    let y2 = row_y(&app, t, 2);
    click(&mut app, t, x, y1, ShiftState::empty());
    click(&mut app, t, x, y3, ShiftState::of(&[ShiftKey::Shift]));
    assert_eq!(app[t].selections(), vec![n[1], n[2], n[3]]);
    assert_eq!(app[t].selected(), Some(n[3]));
    click(&mut app, t, x, y2, ShiftState::of(&[ShiftKey::Ctrl]));
    assert_eq!(app[t].selections(), vec![n[1], n[3]]);
    assert!(!app[t].is_node_selected(n[2]));
    let y4 = row_y(&app, t, 4);
    click(&mut app, t, x, y4, ShiftState::of(&[ShiftKey::Ctrl]));
    assert_eq!(app[t].selection_count(), 3);
    // A plain click selects one again.
    let y0 = row_y(&app, t, 0);
    click(&mut app, t, x, y0, ShiftState::empty());
    assert_eq!(app[t].selections(), vec![n[0]]);
    assert!(*changes.borrow() >= 4);
}

#[test]
fn custom_sort_alpha_sort_and_sort_type() {
    let mut app = App::headless();
    let t = app.create::<TreeView>(None);
    for s in ["pear", "Apple", "fig"] {
        app[t].items_mut().add(None, s);
    }
    let texts = |app: &App| {
        app[t]
            .items()
            .roots()
            .iter()
            .map(|r| app[t].items().get(*r).unwrap().text.clone())
            .collect::<Vec<_>>()
    };
    app[t].custom_sort(|a, b| b.text.len().cmp(&a.text.len()), false);
    assert_eq!(texts(&app), ["Apple", "pear", "fig"]);
    app.with_taken_as::<TreeView, _>(t, |app, tv| tv.alpha_sort(app, true));
    assert_eq!(texts(&app), ["Apple", "fig", "pear"]);
    // OnCompare decides when assigned.
    app[t]
        .on_compare
        .set(|_, _, a: &mut ccl::comctrls::TreeCompareArgs| a.compare = -a.compare);
    app.with_taken_as::<TreeView, _>(t, |app, tv| tv.alpha_sort(app, true));
    assert_eq!(texts(&app), ["pear", "fig", "Apple"]);
    // SortType keeps added nodes in place, with OnAddition.
    app[t].on_compare.clear();
    app[t].set_sort_type(TreeSortType::Text);
    let added = Rc::new(RefCell::new(None));
    let a2 = added.clone();
    app[t]
        .on_addition
        .set(move |_, _, a: &mut TreeNodeArgs| *a2.borrow_mut() = a.node);
    let banana = app
        .with_taken_as::<TreeView, _>(t, |app, tv| tv.add_node(app, None, "banana"))
        .unwrap();
    assert_eq!(texts(&app), ["Apple", "banana", "fig", "pear"]);
    assert_eq!(*added.borrow(), Some(banana));
    // Moving a node.
    let fig = app[t].items().find("fig").unwrap();
    assert!(
        app[t]
            .items_mut()
            .move_to(fig, Some(banana), NodeAttachMode::AddChild)
    );
    assert_eq!(app[t].items().get(fig).unwrap().parent(), Some(banana));
    assert!(
        !app[t]
            .items_mut()
            .move_to(banana, Some(fig), NodeAttachMode::AddChild)
    );
    let apple = app[t].items().find("Apple").unwrap();
    assert_eq!(app[t].items().get_next(banana), Some(fig));
    assert_eq!(app[t].items().get_prev(fig), Some(banana));
    assert_eq!(app[t].items().get_next_sibling(apple), Some(banana));
    assert_eq!(app[t].items().absolute_index(fig), Some(2));
    // Deleting fires OnDeletion for the subtree.
    let deleted = Rc::new(RefCell::new(Vec::new()));
    let d = deleted.clone();
    app[t]
        .on_deletion
        .set(move |_, _, a: &mut TreeNodeArgs| d.borrow_mut().push(a.node.unwrap()));
    app.with_taken_as::<TreeView, _>(t, |app, tv| tv.delete_node(app, banana));
    assert_eq!(*deleted.borrow(), vec![fig, banana]);
    assert_eq!(texts(&app), ["Apple", "pear"]);
}

#[test]
fn lazy_children_come_from_on_expanding() {
    let mut app = App::headless();
    let t = app.create::<TreeView>(None);
    let dir = app[t].items_mut().add(None, "dir");
    app[t].items_mut().get_mut(dir).unwrap().lazy = true;
    assert!(app[t].items().get(dir).unwrap().has_children());
    let expanded = Rc::new(RefCell::new(false));
    let e = expanded.clone();
    app[t]
        .on_expanding
        .set(|_, sender, a: &mut TreeExpandArgs| {
            let tv = sender.downcast_mut::<TreeView>().unwrap();
            for f in ["a.txt", "b.txt"] {
                tv.items_mut().add(Some(a.node), f);
            }
        });
    app[t]
        .on_expanded
        .set(move |_, _, _: &mut TreeNodeArgs| *e.borrow_mut() = true);
    // A click on the expand button.
    let y = row_y(&app, t, 0);
    assert_eq!(
        app[t].get_hit_test_info_at(&app, 8, y),
        TreeHitTest::OnButton
    );
    click(&mut app, t, 8, y, ShiftState::empty());
    assert_eq!(app[t].items().visible_rows().len(), 3);
    assert!(*expanded.borrow());
    // A promise not kept: no children, no expansion.
    let empty = app[t].items_mut().add(None, "empty");
    app[t].items_mut().get_mut(empty).unwrap().lazy = true;
    app[t].on_expanding.clear();
    app.with_taken_as::<TreeView, _>(t, |app, tv| tv.set_expanded(app, empty, true));
    assert!(!app[t].items().get(empty).unwrap().has_children());
}

#[test]
fn get_node_at_and_hit_tests() {
    // Pixel geometry: a 1 px border (on a character grid it is a cell wide).
    let mut app = App::new(Box::new(ccl::widgetset::NoGui::pixel()));
    let t = app.create::<TreeView>(None);
    let root = app[t].items_mut().add(None, "root");
    let child = app[t].items_mut().add(Some(root), "child");
    app[t].items_mut().get_mut(root).unwrap().expanded = true;
    let (y0, y1) = (row_y(&app, t, 0), row_y(&app, t, 1));
    assert_eq!(app[t].get_node_at(&app, 40, y0), Some(root));
    assert_eq!(app[t].get_node_at(&app, 50, y1), Some(child));
    assert_eq!(app[t].get_node_at(&app, 40, row_y(&app, t, 3)), None);
    assert_eq!(
        app[t].get_hit_test_info_at(&app, 45, y1),
        TreeHitTest::OnLabel
    );
    assert_eq!(
        app[t].get_hit_test_info_at(&app, 2, y1),
        TreeHitTest::OnIndent
    );
    assert_eq!(
        app[t].get_hit_test_info_at(&app, 115, y0),
        TreeHitTest::OnRight
    );
    assert_eq!(
        app[t].get_hit_test_info_at(&app, 40, row_y(&app, t, 3)),
        TreeHitTest::Nowhere
    );
}

#[test]
fn custom_draw_item_draws_on_the_text_widgetset() {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let f = app.create_form::<Form>();
    let t = app.create_control::<TreeView>(Some(f.id()), f.id());
    app[t].ctl.set_bounds(0, 0, 300, 150);
    let a = app[t].items_mut().add(None, "plain");
    let b = app[t].items_mut().add(None, "custom");
    app[t]
        .on_custom_draw_item
        .set(move |_, _, c: &mut dyn Canvas, args: &mut DrawItemArgs| {
            if args.index == b as i32 {
                c.text_out(
                    Point::new(args.rect.left, args.rect.top),
                    "OWNER DRAWN",
                    &Font::default(),
                    Color::BLACK,
                );
                args.handled = true;
            }
        });
    let _ = a;
    app.show_form(f);
    let text = app
        .widgetset_as::<TextWidgetset>()
        .unwrap()
        .render_of(f.id())
        .unwrap()
        .to_string();
    assert!(text.contains("plain"), "{text}");
    assert!(text.contains("OWNER DRAWN"), "{text}");
    assert!(!text.contains("custom"), "{text}");
}

#[test]
fn tree_view_properties_round_trip_through_rfm() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let rfm = "object F: Form\n  object TreeView1: TreeView\n    Items.Strings = (\n      'a'\n      'b')\n    MultiSelect = True\n    MultiSelectStyle = [msControlSelect, msShiftSelect]\n    ReadOnly = True\n    CheckBoxes = True\n    CascadeChecks = False\n    SortType = stText\n    RightClickSelect = False\n    AutoExpand = True\n    ToolTips = False\n  end\nend\n";
    let r = ccl::rfm::load_into(&mut app, f, rfm).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let t = app.find::<TreeView>(f.id(), "TreeView1").unwrap();
    assert!(app[t].multi_select());
    assert!(app[t].read_only());
    assert_eq!(app[t].sort_type(), TreeSortType::Text);
    let out = ccl::rfm::write(&app, f);
    for p in [
        "MultiSelect = True",
        "msShiftSelect",
        "ReadOnly = True",
        "CheckBoxes = True",
        "CascadeChecks = False",
        "SortType = stText",
        "RightClickSelect = False",
        "AutoExpand = True",
        "ToolTips = False",
    ] {
        assert!(out.contains(p), "{p} in {out}");
    }
    let mut app2 = App::headless();
    let f2 = app2.create_form::<Form>();
    ccl::rfm::load_into(&mut app2, f2, &out).unwrap();
    assert_eq!(ccl::rfm::write(&app2, f2), out);
}

/// A tree cleared and refilled paints and hit-tests its new rows without
/// any other call (no `set_selected`/`full_expand`/`set_top_index`).
#[test]
fn refilled_tree_paints_and_hit_tests_at_once() {
    use ccl::controls::PaintInfo;
    use ccl::graphics::RecordingCanvas;
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let t = app.create_control::<TreeView>(Some(f.id()), f.id());
    app[t].ctl.set_bounds(0, 0, 200, 200);
    app[t].items_mut().add(None, "old one");
    let old = app[t].items_mut().add(None, "old two");
    app[t].set_selected(Some(old));
    app[t].items_mut().clear();
    app[t].items_mut().add(None, "fresh");
    app[t].items_mut().add(None, "second");
    let info = PaintInfo {
        color: Color::WINDOW,
        font: Font::default(),
        enabled: true,
        focused: false,
        client: Rect::new(0, 0, 200, 200),
    };
    let mut c = RecordingCanvas::new();
    app[t].paint_with_app(&app, &mut c, &info);
    assert!(c.ops.iter().any(|o| o.contains("\"fresh\"")), "{:?}", c.ops);
    assert!(
        c.ops.iter().any(|o| o.contains("\"second\"")),
        "{:?}",
        c.ops
    );
    let rh = 16;
    let (hit, node) = app[t].hit_test(&app, 60, 2);
    assert!(
        node.is_some() && hit != TreeHitTest::Nowhere,
        "{hit:?} {node:?}"
    );
    assert_eq!(app[t].items().get(node.unwrap()).unwrap().text, "fresh");
    let (_, second) = app[t].hit_test(&app, 60, 2 + rh + 4);
    assert!(second.is_some());
}

/// With `RowSelect` the selection fills the whole row first: the selected
/// node's image is drawn on it, not covered by it.
#[test]
fn row_select_draws_the_selected_node_image() {
    use ccl::controls::PaintInfo;
    use ccl::graphics::RecordingCanvas;
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let il = app.create_named::<ImageList>(Some(f.id()), "Images1");
    app[il].add(ccl::graphics::Image::filled(16, 16, 0xFF11_2233));
    let t = app.create_control::<TreeView>(Some(f.id()), f.id());
    app[t].ctl.set_bounds(0, 0, 200, 200);
    app[t].set_images(Some(il.id()));
    app[t].set_row_select(true);
    let a = app[t].items_mut().add(None, "first");
    let b = app[t].items_mut().add(None, "second");
    for n in [a, b] {
        app[t].items_mut().get_mut(n).unwrap().image_index = 0;
    }
    app[t].set_selected(Some(b));
    let info = PaintInfo {
        color: Color::WINDOW,
        font: Font::default(),
        enabled: true,
        focused: true,
        client: Rect::new(0, 0, 200, 200),
    };
    let mut c = RecordingCanvas::new();
    // Drawn as on a pixel canvas (images and all).
    c.metrics = None;
    app[t].paint_with_app(&app, &mut c, &info);
    let highlight = c
        .ops
        .iter()
        .position(|o| o.starts_with("fill") && o.contains("clHighlight"))
        .unwrap_or_else(|| panic!("no selection: {:?}", c.ops));
    // (The recording canvas draws pictures as runs of filled pixels.)
    let image = c
        .ops
        .iter()
        .rposition(|o| o.starts_with("fill") && o.contains("$00332211"))
        .unwrap_or_else(|| panic!("no image: {:?}", c.ops));
    assert!(
        image > highlight,
        "the selected node's image is drawn after its row's selection: {:?}",
        c.ops
    );
    let label = c.ops.iter().position(|o| o.contains("\"second\"")).unwrap();
    assert!(
        label > highlight && c.ops[label].contains("clHighlightText"),
        "{:?}",
        c.ops
    );
}
