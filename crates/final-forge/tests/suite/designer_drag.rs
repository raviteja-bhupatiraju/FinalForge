//! Dragging in the form designer: the cost of a mouse move on a form with
//! many controls, what a move updates, and how the guides are drawn
//! (hairlines, labels in the regular UI font).

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use ccl::controls::{MarkStyle, OverlayMark};
use ccl::prelude::*;
use final_forge::designer::guides::{self, Guide, GuideKind};
use final_forge::designer::{DesignSurface, bounds_in_root};

/// A host form with an embedded design root (`w` x `h`) and an attached
/// surface, on `app`, the grid off.
fn design(mut app: App, w: i32, h: i32) -> (App, ComponentId, ComponentId, Handle<DesignSurface>) {
    let host = app.create_form::<Form>();
    // Far off the screen: a test does not flash a window at the user.
    app.control_mut(host)
        .unwrap()
        .ctl_mut()
        .set_bounds(-30000, -30000, w + 40, h + 40);
    app.control_mut(host)
        .unwrap()
        .ctl_mut()
        .set_caption("DragProbe");
    let root = app.create::<Form>(None);
    {
        let f = app.get_mut::<Form>(root).unwrap();
        f.form.ctl.base.set_name("Form1");
        f.form.ctl.set_bounds(0, 0, w, h);
    }
    app.embed_form(root.id(), host.id());
    let surface = app.create::<DesignSurface>(Some(host.id()));
    app.set_parent(surface.id(), Some(host.id()));
    DesignSurface::attach(&mut app, surface, root.id());
    app.show_form(host);
    app.get_mut::<DesignSurface>(surface)
        .unwrap()
        .designer
        .snap_to_grid = false;
    (app, host.id(), root.id(), surface)
}

/// Puts `n` controls (two buttons, then a label) in rows of ten on the
/// root, as a big form has them (straight from the class registry: no
/// undo step per control).
fn fill(app: &mut App, root: ComponentId, n: usize) -> Vec<ComponentId> {
    let mut ids = Vec::new();
    for i in 0..n {
        let (col, row) = ((i % 10) as i32, (i / 10) as i32);
        let class = if i % 3 == 2 { "Label" } else { "Button" };
        let mut comp = app.classes.construct(class).unwrap();
        comp.base_mut().set_name(format!("C{i}"));
        let id = app.insert_boxed(comp, Some(root));
        app.set_parent(id, Some(root));
        if let Some(c) = app.control_mut(id) {
            c.ctl_mut()
                .set_bounds(16 + col * 110 + (row % 3) * 2, 16 + row * 40, 90, 25);
            c.ctl_mut().set_caption(format!("C{i}"));
        }
        final_forge::designer::mark_designing(app, id, true);
        ids.push(id);
    }
    app.sync();
    ids
}

fn host_point(app: &App, host: ComponentId, surface: Handle<DesignSurface>, p: Point) -> Point {
    let r = bounds_in_root(app, host, surface.id());
    Point::new(r.left + p.x, r.top + p.y)
}

fn surface_of(app: &App, surface: Handle<DesignSurface>) -> &DesignSurface {
    app.get::<DesignSurface>(surface).unwrap()
}

/// The diagonal path of a drag from `start`: a pixel or two a move.
fn path(start: Point, i: i32) -> Point {
    Point::new(start.x + i * 2, start.y + i * 3 / 2)
}

/// Drags button `id` along a path across the rows, `moves` mouse moves,
/// each handled as the message loop does (`after`: the widgetset's pump),
/// calling `each` mid-drag after every move; puts the button back.
/// Returns the time per move.
#[allow(clippy::too_many_arguments)] // a test helper: the scene's parts and the drag's knobs, positional
fn drag(
    app: &mut App,
    host: ComponentId,
    root: ComponentId,
    surface: Handle<DesignSurface>,
    id: ComponentId,
    moves: i32,
    mut after: impl FnMut(&mut App),
    mut each: impl FnMut(&mut App, i32),
) -> Duration {
    let orig = app.control(id).unwrap().ctl().bounds();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select_one(app, id));
    let r = bounds_in_root(app, root, id);
    let start = Point::new(r.left + 10, r.top + 10);
    let none = ShiftState::empty();
    app.mouse_down(
        host,
        MouseButton::Left,
        none,
        host_point(app, host, surface, start),
    );
    after(app);
    assert_eq!(surface_of(app, surface).designer.selection(), &[id]);
    let mut spent = Duration::ZERO;
    for i in 1..=moves {
        let t = Instant::now();
        app.mouse_move(host, none, host_point(app, host, surface, path(start, i)));
        after(app);
        spent += t.elapsed();
        each(app, i);
    }
    app.mouse_up(
        host,
        MouseButton::Left,
        none,
        host_point(app, host, surface, path(start, moves)),
    );
    after(app);
    if let Some(c) = app.control_mut(id) {
        c.ctl_mut().set_bounds_rect(orig);
    }
    after(app);
    spent / moves as u32
}

#[test]
fn a_drag_over_200_controls_is_fast_and_defers_the_expensive_work_to_mouse_up() {
    final_forge::register_languages();
    let (mut app, host, root, surface) = design(App::headless(), 1200, 900);
    let ids = fill(&mut app, root, 200);
    let modified = Rc::new(Cell::new(0));
    let selected = Rc::new(Cell::new(0));
    {
        let s = app.get_mut::<DesignSurface>(surface).unwrap();
        let m = modified.clone();
        s.on_modified.add(move |_, _, _| m.set(m.get() + 1));
        let c = selected.clone();
        s.on_selection_change.add(move |_, _, _| c.set(c.get() + 1));
    }
    let mut most_marks = 0;
    let mut at_first_move = (0, 0);
    let (m2, s2) = (modified.clone(), selected.clone());
    let per = drag(
        &mut app,
        host,
        root,
        surface,
        ids[55],
        200,
        |app| app.process_messages(),
        |app, i| {
            if i == 1 {
                at_first_move = (m2.get(), s2.get());
            }
            let d = &surface_of(app, surface).designer;
            assert!(
                !d.modified,
                "a move does not mark the form modified (mouse up does)"
            );
            let marks = app.control(surface.id()).unwrap().overlay_marks(app);
            most_marks = most_marks.max(marks.len());
            // One mark per label (the old pixel font made a mark per stroke).
            let labels = marks
                .iter()
                .filter(|m| matches!(m.style, MarkStyle::Label { .. }))
                .count();
            let measures = d
                .guides()
                .iter()
                .filter(|g| matches!(g, Guide::Measure { .. }))
                .count();
            assert!(
                labels <= measures + 1,
                "{labels} labels for {measures} measures"
            );
        },
    );
    // Nothing was refreshed per move (inspector, code, undo): one
    // modification, at mouse up.
    assert_eq!(
        (
            modified.get() - at_first_move.0,
            selected.get() - at_first_move.1
        ),
        (1, 0)
    );
    assert!(most_marks < 400, "{most_marks} marks");
    eprintln!("headless drag over 200 controls: {per:?} per move, at most {most_marks} marks");
    // A generous guard (debug build, a busy machine): it takes well under
    // a millisecond.
    assert!(per < Duration::from_millis(25), "{per:?} per move");
}

#[test]
fn moves_change_few_marks() {
    final_forge::register_languages();
    let (mut app, host, root, surface) = design(App::headless(), 1200, 900);
    let ids = fill(&mut app, root, 60);
    let mut prev: Vec<OverlayMark> = Vec::new();
    let mut shown_most = 0;
    let mut kept = 0;
    drag(
        &mut app,
        host,
        root,
        surface,
        ids[34],
        60,
        |app| app.process_messages(),
        |app, _| {
            let marks = app.control(surface.id()).unwrap().overlay_marks(app);
            // The widgetset replaces a window only where its mark differs.
            kept += (0..marks.len())
                .filter(|i| marks.get(*i) == prev.get(*i))
                .count();
            shown_most = shown_most.max(marks.len());
            prev = marks;
        },
    );
    assert!(kept > 0, "some marks stay as they were between moves");
    // The guides and their labels, not hundreds of strokes.
    assert!(shown_most < 300, "{shown_most} marks");
}

#[test]
fn guide_lines_are_hairlines_and_labels_use_the_regular_small_ui_font() {
    final_forge::register_languages();
    let (mut app, host, root, surface) = design(App::headless(), 600, 400);
    let ids = fill(&mut app, root, 20);
    let none = ShiftState::empty();
    // Button C1 (126, 16) brought 2 px left of C0's left edge (16), into
    // the third row: it snaps to it.
    let b = ids[1];
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select_one(app, b));
    app.mouse_down(
        host,
        MouseButton::Left,
        none,
        host_point(&app, host, surface, Point::new(136, 26)),
    );
    app.mouse_move(
        host,
        none,
        host_point(&app, host, surface, Point::new(24, 126)),
    );
    let r = bounds_in_root(&app, root, b);
    assert_eq!(r.left, 16, "snapped to the column's left edge");
    let g = surface_of(&app, surface).designer.guides().to_vec();
    assert!(
        g.iter().any(|x| matches!(
            x,
            Guide::Line {
                vertical: true,
                pos: 16,
                kind: GuideKind::Edge,
                end: false,
                ..
            }
        )),
        "{g:?}"
    );
    let marks = app.control(surface.id()).unwrap().overlay_marks(&app);
    let edge = surface_of(&app, surface).designer.guide_options.colors.edge;
    let line = marks
        .iter()
        .find(|m| m.color == edge && m.rect.left == 16 && m.is_vertical())
        .expect("the edge line");
    assert_eq!(line.style, MarkStyle::Hairline { at_end: false });
    let labels: Vec<&OverlayMark> = marks
        .iter()
        .filter(|m| matches!(m.style, MarkStyle::Label { .. }))
        .collect();
    assert!(
        labels.len() >= 2,
        "the readout and the distances: {marks:?}"
    );
    for l in &labels {
        let MarkStyle::Label { text, size, .. } = &l.style else {
            unreachable!()
        };
        assert_eq!(*size, guides::LABEL_POINTS);
        assert!(
            !OverlayMark::label_font(*size)
                .style
                .contains(FontStyle::Bold)
        );
        // A small box: the text and a little padding.
        assert_eq!(l.rect.size(), guides::label_size(&app, text), "{text}");
    }
    let readout = format!("{}, {}", r.left, r.top);
    assert!(
        labels
            .iter()
            .any(|l| matches!(&l.style, MarkStyle::Label { text, .. } if *text == readout)),
        "{labels:?}"
    );
    app.mouse_up(
        host,
        MouseButton::Left,
        none,
        host_point(&app, host, surface, Point::new(24, 126)),
    );
}

#[test]
fn right_edge_lines_sit_on_the_edges_last_pixel() {
    final_forge::register_languages();
    let (mut app, host, root, surface) = design(App::headless(), 600, 400);
    let ids = fill(&mut app, root, 20);
    let none = ShiftState::empty();
    // C1 made 60 wide (126..186) and moved left so its right edge is 2 px
    // short of C0's (106).
    let b = ids[1];
    app.control_mut(b).unwrap().ctl_mut().set_width(60);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select_one(app, b));
    let r = bounds_in_root(&app, root, b);
    let from = Point::new(r.left + 10, r.top + 10);
    let to = Point::new(from.x - (r.right - 104), from.y + 60);
    app.mouse_down(
        host,
        MouseButton::Left,
        none,
        host_point(&app, host, surface, from),
    );
    app.mouse_move(host, none, host_point(&app, host, surface, to));
    let r = bounds_in_root(&app, root, b);
    assert_eq!(r.right, 106, "snapped to C0's right edge");
    let g = surface_of(&app, surface).designer.guides().to_vec();
    assert!(
        g.iter().any(|x| matches!(
            x,
            Guide::Line {
                vertical: true,
                pos: 105,
                end: true,
                ..
            }
        )),
        "{g:?}"
    );
    let marks = app.control(surface.id()).unwrap().overlay_marks(&app);
    assert!(
        marks.iter().any(|m| m.rect.left == 105
            && m.is_vertical()
            && m.style == MarkStyle::Hairline { at_end: true }),
        "{marks:?}"
    );
    app.mouse_up(
        host,
        MouseButton::Left,
        none,
        host_point(&app, host, surface, to),
    );
}

#[test]
fn anchor_lines_are_one_dashed_mark_each() {
    final_forge::register_languages();
    let (mut app, _host, root, surface) = design(App::headless(), 1200, 900);
    let ids = fill(&mut app, root, 100);
    app.get_mut::<DesignSurface>(surface)
        .unwrap()
        .designer
        .show_anchors = true;
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select_one(app, ids[77]));
    let marks = app.control(surface.id()).unwrap().overlay_marks(&app);
    let dashed = marks
        .iter()
        .filter(|m| m.style == MarkStyle::Dashed)
        .count();
    assert!((1..=4).contains(&dashed), "{marks:?}");
    assert!(
        marks.len() < 30,
        "{} marks for one selected control",
        marks.len()
    );
}

#[test]
fn only_the_last_of_mouse_moves_in_a_row_is_handled() {
    final_forge::register_languages();
    use ccl::widgetset::InputEvent;
    let f = ComponentId::from_bits(1);
    let g = ComponentId::from_bits(2);
    let none = ShiftState::empty();
    let mv = |form, x| InputEvent::MouseMove {
        form,
        shift: none,
        pos: Point::new(x, 0),
    };
    let up = InputEvent::MouseUp {
        form: f,
        button: MouseButton::Left,
        shift: none,
        pos: Point::new(9, 0),
    };
    let mut ev = vec![
        mv(f, 1),
        mv(f, 2),
        mv(f, 3),
        up.clone(),
        mv(f, 4),
        mv(g, 5),
        mv(g, 6),
    ];
    ccl::app::coalesce_mouse_moves(&mut ev);
    assert_eq!(ev, vec![mv(f, 3), up, mv(f, 4), mv(g, 6)]);
}

/// The real Win32 windows: what a drag costs per mouse move with 200
/// controls on the form, marks and painting included.  A measurement, not
/// a check: `cargo test -p final-forge --test suite win32_drag_cost -- --ignored --nocapture`.
/// With `DRAG_PROBE_PAUSE=<seconds>` it holds a drag that long (for a
/// screenshot of the window, titled DragProbe).
#[cfg(windows)]
#[test]
#[ignore = "bench"]
fn win32_drag_cost_per_move() {
    final_forge::register_languages();
    let app = App::new(Box::new(ccl::widgetsets::win32::Win32Widgetset::new()));
    let (mut app, host, root, surface) = design(app, 1200, 900);
    let ids = fill(&mut app, root, 200);
    app.process_messages();
    // Warm up (window classes, fonts).
    drag(
        &mut app,
        host,
        root,
        surface,
        ids[54],
        20,
        |app| app.process_messages(),
        |_, _| {},
    );
    let per = drag(
        &mut app,
        host,
        root,
        surface,
        ids[55],
        200,
        |app| app.process_messages(),
        |_, _| {},
    );
    eprintln!("win32: {per:?} per move over 200 controls");
    {
        let d = &mut app.get_mut::<DesignSurface>(surface).unwrap().designer;
        d.use_guides = false;
        d.guide_options.show_distances = false;
    }
    let per = drag(
        &mut app,
        host,
        root,
        surface,
        ids[55],
        200,
        |app| app.process_messages(),
        |_, _| {},
    );
    eprintln!("win32: {per:?} per move without guides and distances (moving the control alone)");
    {
        let d = &mut app.get_mut::<DesignSurface>(surface).unwrap().designer;
        d.use_guides = true;
        d.guide_options.show_distances = true;
    }
    let pause = std::env::var("DRAG_PROBE_PAUSE")
        .ok()
        .and_then(|v| v.parse::<u64>().ok());
    let mut most = (0, 0);
    drag(
        &mut app,
        host,
        root,
        surface,
        ids[55],
        120,
        |app| app.process_messages(),
        |app, i| {
            let g = surface_of(app, surface).designer.guides().len();
            let m = app.control(surface.id()).unwrap().overlay_marks(app).len();
            most = (most.0.max(g), most.1.max(m));
            if i == 33
                && let Some(secs) = pause
            {
                let until = Instant::now() + Duration::from_secs(secs);
                while Instant::now() < until {
                    app.process_messages();
                    std::thread::sleep(Duration::from_millis(30));
                }
            }
        },
    );
    eprintln!(
        "win32: at most {} guides, {} marks in a drag",
        most.0, most.1
    );
    app.close_form(host);
    app.process_messages();
}

/// DESIGN-01: Delete and Ctrl+Z in the middle of a drag are ignored (they
/// rebuilt the form, and mouse-up then panicked on a missing control).
#[test]
fn a_key_command_during_a_drag_is_ignored() {
    let (mut app, host, root, surface) = design(App::headless(), 400, 300);
    let ids = fill(&mut app, root, 3);
    let b = ids[0];
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.designer.use_guides = false;
        s.select_one(app, b);
    });
    app.set_focus(surface.id());
    let r = bounds_in_root(&app, root, b);
    let before = app.control(b).unwrap().ctl().left();
    let start = Point::new(r.left + 10, r.top + 10);
    let none = ShiftState::empty();
    let steps = surface_of(&app, surface).designer.undo.len();
    app.mouse_down(
        host,
        MouseButton::Left,
        none,
        host_point(&app, host, surface, start),
    );
    let to = Point::new(start.x + 20, start.y);
    app.mouse_move(host, none, host_point(&app, host, surface, to));
    app.key_down(VirtualKey::DELETE, none);
    app.key_down(VirtualKey(0x5A), ShiftState::of(&[ShiftKey::Ctrl]));
    app.mouse_up(
        host,
        MouseButton::Left,
        none,
        host_point(&app, host, surface, to),
    );
    assert!(app.control(b).is_some(), "the control is still there");
    assert_eq!(app.control(b).unwrap().ctl().left(), before + 20);
    assert_eq!(surface_of(&app, surface).designer.undo.len(), steps + 1);
}

/// DESIGN-04: a big selection does not ask for thousands of mark windows.
#[test]
fn a_large_selection_keeps_the_marks_few() {
    let (mut app, _host, root, surface) = design(App::headless(), 1400, 1400);
    fill(&mut app, root, 400);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select_all(app));
    let marks = app.control(surface.id()).unwrap().overlay_marks(&app);
    assert!(marks.len() < 1000, "{} marks", marks.len());
}
