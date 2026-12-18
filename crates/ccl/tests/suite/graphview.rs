//! `GraphView` (feature `graph-view`): layout, view (zoom, pan, fit),
//! selection, hit testing, dragging with refusal and snapping, the wheel,
//! the keyboard, the minimap, files, streaming and screen readers.

use std::cell::RefCell;
use std::rc::Rc;

use ccl::graphview::{
    GraphEdge, GraphEdgeKind, GraphHit, GraphLayoutKind, GraphNode, GraphNodeArgs,
    GraphNodeMoveArgs, GraphRow, GraphSelectArgs, GraphView, GraphWheel,
};
use ccl::prelude::*;

/// What a handler records, shared with the test.
type Log<T> = Rc<RefCell<Vec<T>>>;

fn left(x: i32, y: i32) -> MouseArgs {
    MouseArgs {
        button: MouseButton::Left,
        shift: ShiftState::empty(),
        x,
        y,
    }
}

fn with(shift: ShiftKey) -> ShiftState {
    let mut s = ShiftState::empty();
    s.include(shift);
    s
}

fn key(app: &mut App, id: ComponentId, k: VirtualKey, shift: ShiftState) {
    app.dispatch(
        id,
        Message::KeyDown(KeyArgs {
            key: Some(k),
            shift,
        }),
    );
}

fn mv(x: i32, y: i32) -> MouseMoveArgs {
    MouseMoveArgs {
        shift: ShiftState::empty(),
        x,
        y,
    }
}

/// Three fixed-size nodes: a at the origin, b and c below it.
fn graph(app: &mut App) -> (Handle<Form>, Handle<GraphView>) {
    let f = app.create_form::<Form>();
    app.control_mut(f.id())
        .unwrap()
        .ctl_mut()
        .set_size(800, 600);
    let g = app.create_control::<GraphView>(Some(f.id()), f.id());
    app.control_mut(g.id())
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 600, 400);
    app[g].add_node(GraphNode::new("a", "Alpha").at(40, 20).sized(120, 60));
    app[g].add_node(
        GraphNode::new("b", "Beta")
            .at(0, 200)
            .sized(120, 60)
            .with_row(GraphRow::new("id").with_port("id")),
    );
    app[g].add_node(GraphNode::new("c", "Gamma").at(240, 200).sized(120, 60));
    app[g].add_edge(GraphEdge::new("a", "b", GraphEdgeKind::Inheritance));
    app[g].add_edge(GraphEdge::new("a", "c", GraphEdgeKind::Association).with_label("uses"));
    app.show_form(f);
    app.pump(1);
    (f, g)
}

/// Runs `f` on the graph taken out of the app, as an event handler would.
fn on<R>(app: &mut App, g: Handle<GraphView>, f: impl FnOnce(&App, &mut GraphView) -> R) -> R {
    app.with_taken_as::<GraphView, _>(g.id(), |app, g| f(app, g))
        .unwrap()
}

fn center(app: &App, g: Handle<GraphView>, i: usize) -> (i32, i32) {
    let r = app[g].node_screen_rect(app, i).unwrap();
    ((r.left + r.right) / 2, (r.top + r.bottom) / 2)
}

#[test]
fn graphview_hit_tests_nodes_rows_and_edges() {
    let mut app = App::headless();
    let (_f, g) = graph(&mut app);
    let (x, y) = center(&app, g, 0);
    assert_eq!(
        app[g].hit_test(&app, x, y),
        Some(GraphHit::Node {
            index: 0,
            row: None
        })
    );
    assert_eq!(app[g].node_at(&app, 590, 390), None);
    // The row of a node.
    let r = app[g].node_screen_rect(&app, 1).unwrap();
    let hit = app[g].hit_test(&app, r.left + 10, r.top + 24);
    assert!(
        matches!(
            hit,
            Some(GraphHit::Node {
                index: 1,
                row: Some(0)
            })
        ),
        "{hit:?}"
    );
    // An edge, on its line between the boxes.
    let route = app[g].edge_route(&app, 1).unwrap();
    let (mx, my) = ccl::graphview::route::point_at(&route, 0.5).0;
    let (sx, sy) = app[g].to_screen(mx, my);
    assert_eq!(
        app[g].hit_test(&app, sx.round() as i32, sy.round() as i32),
        Some(GraphHit::Edge(1))
    );
    // Hidden nodes are not hit and take their edges along.
    app[g].nodes_mut().get_mut(2).unwrap().visible = false;
    assert_eq!(app[g].node_at(&app, x + 240, y + 180), None);
    assert!(app[g].edge_route(&app, 1).is_none());
    assert!(app[g].edge_route(&app, 0).is_some());
}

#[test]
fn graphview_selects_by_click_ctrl_click_band_and_keys() {
    let mut app = App::headless();
    let (_f, g) = graph(&mut app);
    let log: Log<(i32, i32, i32)> = Rc::default();
    let l2 = log.clone();
    app[g]
        .on_select
        .set(move |_, _, a: &mut GraphSelectArgs| l2.borrow_mut().push((a.index, a.edge, a.count)));
    let (ax, ay) = center(&app, g, 0);
    let (bx, by) = center(&app, g, 1);
    let (cx, cy) = center(&app, g, 2);
    let none = ShiftState::empty();
    app.dispatch(g.id(), Message::MouseDown(left(ax, ay)));
    app.dispatch(g.id(), Message::MouseUp(left(ax, ay)));
    assert_eq!(app[g].selected(), [0]);
    // Ctrl adds, Ctrl again removes.
    let ctrl = |x, y| MouseArgs {
        button: MouseButton::Left,
        shift: with(ShiftKey::Ctrl),
        x,
        y,
    };
    app.dispatch(g.id(), Message::MouseDown(ctrl(bx, by)));
    app.dispatch(g.id(), Message::MouseUp(ctrl(bx, by)));
    assert_eq!(app[g].selected(), [0, 1]);
    app.dispatch(g.id(), Message::MouseDown(ctrl(ax, ay)));
    app.dispatch(g.id(), Message::MouseUp(ctrl(ax, ay)));
    assert_eq!(app[g].selected(), [1]);
    // Empty space clears.
    app.dispatch(g.id(), Message::MouseDown(left(590, 390)));
    app.dispatch(g.id(), Message::MouseUp(left(590, 390)));
    assert!(app[g].selected().is_empty());
    // A rubber band round b and c (Shift + drag from empty space).
    let band = |x, y| MouseArgs {
        button: MouseButton::Left,
        shift: with(ShiftKey::Shift),
        x,
        y,
    };
    app.dispatch(g.id(), Message::MouseDown(band(bx - 80, by - 50)));
    app.dispatch(
        g.id(),
        Message::MouseMove(MouseMoveArgs {
            shift: with(ShiftKey::Shift),
            x: cx + 80,
            y: cy + 50,
        }),
    );
    app.dispatch(g.id(), Message::MouseUp(band(cx + 80, cy + 50)));
    assert_eq!(app[g].selected(), [1, 2]);
    // The arrow keys walk to the nearest box in a direction.
    app[g].set_selected(&[0]);
    key(&mut app, g.id(), VirtualKey::DOWN, none);
    assert!(
        app[g].selected() == [1] || app[g].selected() == [2],
        "{:?}",
        app[g].selected()
    );
    key(&mut app, g.id(), VirtualKey::ESCAPE, none);
    assert!(app[g].selected().is_empty());
    // Ctrl+A.
    key(&mut app, g.id(), VirtualKey(0x41), with(ShiftKey::Ctrl));
    assert_eq!(app[g].selected().len(), 3);
    // Every change told once, with the first node and the count.
    let log = log.borrow();
    assert_eq!(log[0], (0, -1, 1));
    assert_eq!(log[1], (0, -1, 2));
    assert_eq!(log[2], (1, -1, 1));
    assert_eq!(log[3], (-1, -1, 0));
    assert_eq!(*log.last().unwrap(), (0, -1, 3));
}

#[test]
fn graphview_drags_nodes_with_snapping_and_refusal() {
    let mut app = App::headless();
    let (_f, g) = graph(&mut app);
    app[g].set_snap_to_grid(16);
    let moves: Log<(i32, i32, i32, i32, i32)> = Rc::default();
    let refuse = Rc::new(RefCell::new(false));
    let (m2, r2) = (moves.clone(), refuse.clone());
    app[g]
        .on_node_move
        .set(move |_, _, a: &mut GraphNodeMoveArgs| {
            m2.borrow_mut().push((a.index, a.old_x, a.old_y, a.x, a.y));
            a.allow = !*r2.borrow();
        });
    let (x, y) = center(&app, g, 0);
    // 37 pixels right and 21 down: node a (40, 20) lands on the grid.
    app.dispatch(g.id(), Message::MouseDown(left(x, y)));
    app.dispatch(g.id(), Message::MouseMove(mv(x + 20, y + 10)));
    app.dispatch(g.id(), Message::MouseMove(mv(x + 37, y + 21)));
    // While dragging, the box is drawn moved but the data is not yet.
    assert_eq!(
        (
            app[g].nodes().get(0).unwrap().x,
            app[g].nodes().get(0).unwrap().y
        ),
        (40, 20)
    );
    assert_eq!(app[g].node_rect(&app, 0).unwrap().left, 80);
    app.dispatch(g.id(), Message::MouseUp(left(x + 37, y + 21)));
    let n = app[g].nodes().get(0).unwrap().clone();
    assert_eq!((n.x, n.y), (80, 48), "77 and 41 snap to 80 and 48");
    assert_eq!(moves.borrow().as_slice(), [(0, 40, 20, 80, 48)]);
    // Refused: it stays.
    *refuse.borrow_mut() = true;
    let (x, y) = center(&app, g, 0);
    app.dispatch(g.id(), Message::MouseDown(left(x, y)));
    app.dispatch(g.id(), Message::MouseMove(mv(x + 100, y)));
    app.dispatch(g.id(), Message::MouseUp(left(x + 100, y)));
    assert_eq!(app[g].nodes().get(0).unwrap().x, 80);
    assert_eq!(moves.borrow().len(), 2);
    // A click is not a move.
    app.dispatch(g.id(), Message::MouseDown(left(x, y)));
    app.dispatch(g.id(), Message::MouseUp(left(x, y)));
    assert_eq!(moves.borrow().len(), 2);
    // Read only: no drags.
    *refuse.borrow_mut() = false;
    app[g].set_read_only(true);
    app.dispatch(g.id(), Message::MouseDown(left(x, y)));
    app.dispatch(g.id(), Message::MouseMove(mv(x + 100, y)));
    app.dispatch(g.id(), Message::MouseUp(left(x + 100, y)));
    assert_eq!(app[g].nodes().get(0).unwrap().x, 80);
    // Ctrl+arrow moves the selection a grid step.
    app[g].set_read_only(false);
    app[g].set_selected(&[2]);
    key(&mut app, g.id(), VirtualKey::RIGHT, with(ShiftKey::Ctrl));
    assert_eq!(app[g].nodes().get(2).unwrap().x, 240 + 16);
    // Dragging one of several selected nodes moves them all.
    app[g].set_selected(&[1, 2]);
    let (x, y) = center(&app, g, 1);
    app.dispatch(g.id(), Message::MouseDown(left(x, y)));
    app.dispatch(g.id(), Message::MouseMove(mv(x + 32, y)));
    app.dispatch(g.id(), Message::MouseUp(left(x + 32, y)));
    assert_eq!(
        (
            app[g].nodes().get(1).unwrap().x,
            app[g].nodes().get(2).unwrap().x
        ),
        (32, 240 + 16 + 32)
    );
    // An immovable node stays.
    app[g].nodes_mut().get_mut(1).unwrap().movable = false;
    let (x, y) = center(&app, g, 1);
    app[g].set_selected(&[1]);
    app.dispatch(g.id(), Message::MouseDown(left(x, y)));
    app.dispatch(g.id(), Message::MouseMove(mv(x + 64, y)));
    app.dispatch(g.id(), Message::MouseUp(left(x + 64, y)));
    assert_eq!(app[g].nodes().get(1).unwrap().x, 32);
}

#[test]
fn graphview_zooms_round_the_pointer_and_pans_by_dragging() {
    let mut app = App::headless();
    let (_f, g) = graph(&mut app);
    let none = ShiftState::empty();
    let wheel = |shift, delta| {
        Message::MouseWheel(MouseWheelArgs {
            shift,
            delta,
            pos: Point::new(200, 150),
            handled: false,
        })
    };
    // The graph point under the pointer stays under it.
    let before = app[g].to_graph(200.0, 150.0);
    app.dispatch(g.id(), wheel(none, 120));
    assert!(app[g].zoom() > 1.0);
    let after = app[g].to_graph(200.0, 150.0);
    assert!((before.0 - after.0).abs() < 1e-9 && (before.1 - after.1).abs() < 1e-9);
    app.dispatch(g.id(), wheel(none, -120));
    app.dispatch(g.id(), wheel(none, -120));
    assert!(app[g].zoom() < 1.0);
    // Limits.
    for _ in 0..80 {
        app.dispatch(g.id(), wheel(none, -120));
    }
    assert_eq!(app[g].zoom(), app[g].min_zoom());
    for _ in 0..200 {
        app.dispatch(g.id(), wheel(none, 120));
    }
    assert_eq!(app[g].zoom(), app[g].max_zoom());
    // Scroll mode: the wheel pans, Ctrl zooms.
    app[g].set_zoom(1.0);
    app[g].set_wheel(GraphWheel::Scroll);
    let pan = app[g].pan();
    app.dispatch(g.id(), wheel(none, -120));
    assert!(app[g].pan().1 < pan.1 && app[g].zoom() == 1.0);
    app.dispatch(g.id(), wheel(with(ShiftKey::Ctrl), 120));
    assert!(app[g].zoom() > 1.0);
    // Dragging empty space pans.
    app[g].set_zoom(1.0);
    let pan = app[g].pan();
    app.dispatch(g.id(), Message::MouseDown(left(580, 380)));
    app.dispatch(g.id(), Message::MouseMove(mv(560, 350)));
    app.dispatch(g.id(), Message::MouseUp(left(560, 350)));
    assert_eq!(app[g].pan(), (pan.0 - 20.0, pan.1 - 30.0));
    // The middle button pans from anywhere, even over a box.
    let (x, y) = center(&app, g, 0);
    let mid = |x, y| MouseArgs {
        button: MouseButton::Middle,
        shift: none,
        x,
        y,
    };
    let pan = app[g].pan();
    app.dispatch(g.id(), Message::MouseDown(mid(x, y)));
    app.dispatch(g.id(), Message::MouseMove(mv(x + 10, y + 10)));
    app.dispatch(g.id(), Message::MouseUp(mid(x + 10, y + 10)));
    assert_eq!(app[g].pan(), (pan.0 + 10.0, pan.1 + 10.0));
    assert!(app[g].selected().is_empty());
}

#[test]
fn graphview_fits_the_window_and_tells_view_changes() {
    let mut app = App::headless();
    let (_f, g) = graph(&mut app);
    let changes = Rc::new(RefCell::new(0));
    let c2 = changes.clone();
    app[g]
        .on_view_change
        .set(move |_, _, _: &mut ()| *c2.borrow_mut() += 1);
    // Far away and tiny.
    app[g].nodes_mut().get_mut(2).unwrap().x = 5000;
    app[g].nodes_mut().get_mut(2).unwrap().y = 3000;
    on(&mut app, g, |a, v| v.fit(a));
    let z = app[g].zoom();
    assert!(z < 0.2 && z >= app[g].min_zoom(), "{z}");
    // Everything inside the control.
    for i in 0..3 {
        let r = app[g].node_screen_rect(&app, i).unwrap();
        assert!(
            r.left >= 0 && r.top >= 0 && r.right <= 600 && r.bottom <= 400,
            "{i}: {r:?}"
        );
    }
    // A small graph is not blown up.
    app[g].nodes_mut().get_mut(2).unwrap().x = 240;
    app[g].nodes_mut().get_mut(2).unwrap().y = 200;
    on(&mut app, g, |a, v| v.fit(a));
    assert_eq!(app[g].zoom(), 1.0);
    // Keys: Home fits, + and - zoom; each tells the program.
    key(&mut app, g.id(), VirtualKey::OEM_PLUS, ShiftState::empty());
    assert!(app[g].zoom() > 1.0);
    key(&mut app, g.id(), VirtualKey::HOME, ShiftState::empty());
    assert_eq!(app[g].zoom(), 1.0);
    assert_eq!(*changes.borrow(), 2);
    // Revealing a node far off pans to it.
    app[g].nodes_mut().get_mut(0).unwrap().x = 2000;
    on(&mut app, g, |a, v| v.reveal(a, 0));
    let r = app[g].node_screen_rect(&app, 0).unwrap();
    assert!(r.left >= 0 && r.right <= 600);
}

#[test]
fn graphview_double_click_and_click_tell_the_node_and_row() {
    let mut app = App::headless();
    let (_f, g) = graph(&mut app);
    let log: Log<(&'static str, i32, i32)> = Rc::default();
    let (l1, l2) = (log.clone(), log.clone());
    app[g]
        .on_node_click
        .set(move |_, _, a: &mut GraphNodeArgs| l1.borrow_mut().push(("click", a.index, a.row)));
    app[g]
        .on_node_dbl_click
        .set(move |_, _, a: &mut GraphNodeArgs| l2.borrow_mut().push(("dbl", a.index, a.row)));
    let r = app[g].node_screen_rect(&app, 1).unwrap();
    let (x, y) = (r.left + 10, r.top + 24);
    app.dispatch(g.id(), Message::MouseDown(left(x, y)));
    app.dispatch(g.id(), Message::MouseUp(left(x, y)));
    app.dispatch(g.id(), Message::MouseDown(left(x, y)));
    app.dispatch(g.id(), Message::DblClick);
    app.dispatch(g.id(), Message::MouseUp(left(x, y)));
    assert_eq!(log.borrow()[0], ("click", 1, 0));
    assert!(log.borrow().contains(&("dbl", 1, 0)), "{:?}", log.borrow());
    // Enter on the selected node is a double click on it.
    log.borrow_mut().clear();
    key(&mut app, g.id(), VirtualKey::RETURN, ShiftState::empty());
    assert_eq!(log.borrow().as_slice(), [("dbl", 1, -1)]);
    // On empty space nothing.
    log.borrow_mut().clear();
    app.dispatch(g.id(), Message::MouseDown(left(590, 390)));
    app.dispatch(g.id(), Message::DblClick);
    app.dispatch(g.id(), Message::MouseUp(left(590, 390)));
    assert!(log.borrow().is_empty());
}

#[test]
fn graphview_lays_out_by_each_algorithm() {
    let mut app = App::headless();
    let (_f, g) = graph(&mut app);
    for kind in [
        GraphLayoutKind::Layered,
        GraphLayoutKind::Tree,
        GraphLayoutKind::Force,
        GraphLayoutKind::Grid,
    ] {
        app[g].set_layout_kind(kind);
        on(&mut app, g, |a, v| v.auto_layout(a, true));
        let rects: Vec<Rect> = (0..3).map(|i| app[g].node_rect(&app, i).unwrap()).collect();
        for i in 0..3 {
            for j in i + 1..3 {
                let (a, b) = (rects[i], rects[j]);
                assert!(
                    a.right <= b.left
                        || b.right <= a.left
                        || a.bottom <= b.top
                        || b.bottom <= a.top,
                    "{kind:?}: {a:?} {b:?}"
                );
            }
        }
        if matches!(kind, GraphLayoutKind::Layered | GraphLayoutKind::Tree) {
            assert!(
                rects[0].bottom < rects[1].top && rects[0].bottom < rects[2].top,
                "{kind:?}: parents above children"
            );
        }
        // Fitted: the whole graph is in view.
        let s = app[g].node_screen_rect(&app, 1).unwrap();
        assert!(
            s.left >= 0 && s.right <= 600 && s.bottom <= 400,
            "{kind:?}: {s:?}"
        );
    }
    // Left to right.
    app[g].set_layout_kind(GraphLayoutKind::Layered);
    app[g].set_layout_direction(ccl::graphview::GraphDirection::LeftRight);
    on(&mut app, g, |a, v| v.auto_layout(a, false));
    let (a, b) = (
        app[g].node_rect(&app, 0).unwrap(),
        app[g].node_rect(&app, 1).unwrap(),
    );
    assert!(a.right < b.left);
}

#[test]
fn graphview_minimap_recenters_the_view() {
    let mut app = App::headless();
    let (_f, g) = graph(&mut app);
    app[g].nodes_mut().get_mut(2).unwrap().x = 3000;
    app[g].set_show_minimap(true);
    app[g].set_zoom(1.0);
    app[g].set_pan(0.0, 0.0);
    // The minimap is in the bottom right corner; a click near its right edge
    // goes to the far node.
    let (x, y) = (600 - 8 - 10, 400 - 8 - 50);
    app.dispatch(g.id(), Message::MouseDown(left(x, y)));
    app.dispatch(g.id(), Message::MouseUp(left(x, y)));
    assert!(app[g].pan().0 < -2000.0, "{:?}", app[g].pan());
    assert!(app[g].selected().is_empty(), "the minimap does not select");
    // Painted: a frame for the minimap (160 x 110 at the corner) and one for the view.
    let mut rec = ccl::graphics::RecordingCanvas::default();
    let info = app.paint_info(g.id()).unwrap();
    app.control(g.id())
        .unwrap()
        .paint_with_app(&app, &mut rec, &info);
    assert!(
        rec.ops.iter().any(|o| o.starts_with("frame")
            && o.contains("left: 432, top: 282, right: 592, bottom: 392")),
        "{:?}",
        rec.ops
            .iter()
            .filter(|o| o.starts_with("frame"))
            .collect::<Vec<_>>()
    );
}

#[test]
fn graphview_paints_text_and_the_tooltip() {
    let mut app = App::headless();
    let (_f, g) = graph(&mut app);
    app[g].nodes_mut().get_mut(0).unwrap().hint = "The first node".into();
    let (x, y) = center(&app, g, 0);
    app.dispatch(g.id(), Message::MouseMove(mv(x, y)));
    let mut rec = ccl::graphics::RecordingCanvas::default();
    let info = app.paint_info(g.id()).unwrap();
    app.control(g.id())
        .unwrap()
        .paint_with_app(&app, &mut rec, &info);
    for t in ["Alpha", "Beta", "Gamma", "uses", "The first node"] {
        assert!(
            rec.ops
                .iter()
                .any(|o| o.starts_with("text") && o.contains(&format!("{t:?}"))),
            "{t}: {:?}",
            rec.ops
        );
    }
    // Off the node the tip goes.
    app.dispatch(g.id(), Message::MouseMove(mv(590, 390)));
    let mut rec = ccl::graphics::RecordingCanvas::default();
    app.control(g.id())
        .unwrap()
        .paint_with_app(&app, &mut rec, &info);
    assert!(!rec.ops.iter().any(|o| o.contains("The first node")));
}

#[test]
fn graphview_exports_svg_and_png() {
    let mut app = App::headless();
    let (_f, g) = graph(&mut app);
    let svg = app[g].to_svg(&app);
    assert!(
        svg.starts_with("<?xml") && svg.contains(">Alpha</text>") && svg.contains(">uses</text>"),
        "{svg}"
    );
    let png = app[g].to_png(&app, 1.0).unwrap();
    assert_eq!(&png[..4], b"\x89PNG");
    let dir = std::env::temp_dir().join(format!("ccl_graphview_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    app[g].save_to_file(&app, dir.join("g.svg")).unwrap();
    app[g].save_to_file(&app, dir.join("g.png")).unwrap();
    assert!(
        std::fs::read_to_string(dir.join("g.svg"))
            .unwrap()
            .contains("</svg>")
    );
    assert_eq!(&std::fs::read(dir.join("g.png")).unwrap()[..4], b"\x89PNG");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn graphview_streams_and_shows_a_sample_when_designing() {
    let text = "object Form1: Form\n  object Graph1: GraphView\n    Width = 500\n    Height = 300\n    Routing = grCurved\n    LayoutKind = glTree\n    SnapToGrid = 8\n    ShowMinimap = True\n    Nodes = <\n      item\n        Id = 'order'\n        Title = 'Order'\n        Rows = ('id|int|id|b' '---' 'total|money')\n        X = 10\n        Y = 120\n        HeaderColor = clRed\n        Badge = '!'\n      end\n      item\n        Id = 'customer'\n        Title = 'Customer'\n        Movable = False\n      end>\n    Edges = <\n      item\n        From = 'order'\n        To = 'customer'\n        FromPort = 'id'\n        Kind = gkForeignKey\n        TargetLabel = '1'\n      end>\n  end\nend\n";
    let mut a = App::headless();
    let loaded = ccl::rfm::load(&mut a, text).unwrap();
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    let f = loaded.root.unwrap();
    let g = a.find::<GraphView>(f, "Graph1").unwrap();
    assert_eq!(a[g].nodes().len(), 2);
    let n = a[g].nodes().get(0).unwrap().clone();
    assert_eq!(
        (
            n.id.as_str(),
            n.title.as_str(),
            n.x,
            n.y,
            n.header_color,
            n.badge.as_str()
        ),
        ("order", "Order", 10, 120, Color::RED, "!")
    );
    assert_eq!(n.rows.len(), 3);
    assert!(
        n.rows[0].bold
            && n.rows[0].port == "id"
            && n.rows[1].separator
            && n.rows[2].detail == "money"
    );
    assert!(!a[g].nodes().get(1).unwrap().movable);
    let e = a[g].edges().get(0).unwrap().clone();
    assert_eq!(
        (
            e.from.as_str(),
            e.from_port.as_str(),
            e.kind,
            e.target_label.as_str()
        ),
        ("order", "id", GraphEdgeKind::ForeignKey, "1")
    );
    assert_eq!(a[g].routing(), ccl::graphview::GraphRouting::Curved);
    assert_eq!(a[g].layout_kind(), GraphLayoutKind::Tree);
    assert_eq!(a[g].snap_to_grid(), 8);
    assert!(a[g].show_minimap());
    let first = ccl::rfm::write(&a, f);
    let mut b = App::headless();
    let f2 = ccl::rfm::load(&mut b, &first).unwrap().root.unwrap();
    assert_eq!(ccl::rfm::write(&b, f2), first, "streams back the same");

    // The designer shows a sample until the graph has nodes.
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let g = app.create_control::<GraphView>(Some(f.id()), f.id());
    app.control_mut(g.id())
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 400, 300);
    app.get_dyn_mut(g.id())
        .unwrap()
        .base_mut()
        .state
        .include(ccl::component::ComponentStateFlag::Designing);
    app.show_form(f);
    let mut rec = ccl::graphics::RecordingCanvas::default();
    let info = app.paint_info(g.id()).unwrap();
    app.control(g.id())
        .unwrap()
        .paint_with_app(&app, &mut rec, &info);
    assert!(
        rec.ops.iter().any(|o| o.contains("\"Customer\"")),
        "{:?}",
        rec.ops
    );
    assert_eq!(
        app[g].node_at(&app, 20, 20),
        None,
        "the sample cannot be hit"
    );
}

#[test]
fn graphview_tells_screen_readers_its_nodes() {
    let mut app = App::headless();
    let (_f, g) = graph(&mut app);
    app[g].set_selected(&[1]);
    let info = ccl::access::accessible_info(&app, g.id()).unwrap();
    assert_eq!(info.role, ccl::access::AccessibleRole::List);
    assert_eq!(info.description, "3 nodes, 2 edges");
    assert_eq!(info.value.as_deref(), Some("Beta"));
    let tree = ccl::access::tree::build_control_tree(&app, g.id()).unwrap();
    let gamma = tree
        .nodes
        .iter()
        .find(|n| n.info.name == "Gamma")
        .expect("a node");
    assert_eq!(gamma.info.role, ccl::access::AccessibleRole::ListItem);
    assert!(ccl::access::tree::perform_action(
        &mut app,
        g.id(),
        gamma.item,
        &ccl::access::tree::AccessAction::Click
    ));
    assert_eq!(app[g].selected(), [2]);
}
