//! The dashboard's grids: `HeatMap` (layout, hit testing, color scales,
//! formats, keyboard, hover, binding, streaming, screen readers) and
//! `Gantt` (layout, hit testing, dragging, resizing, refusing, zoom,
//! keyboard, dependencies, streaming, screen readers).

use std::cell::RefCell;
use std::rc::Rc;

use ccl::dashboard::gantt::{Gantt, GanttPart, GanttTask, GanttTaskChangeArgs, GanttZoom};
use ccl::dashboard::heatmap::{HeatMap, HeatMapCellArgs, HeatMapColorScale, HeatMapLegend};
use ccl::datetime::Date;
use ccl::prelude::*;

fn d(y: i32, m: u32, day: u32) -> Date {
    Date::new(y, m, day).unwrap()
}

fn left(x: i32, y: i32) -> MouseArgs {
    MouseArgs {
        button: MouseButton::Left,
        shift: ShiftState::empty(),
        x,
        y,
    }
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

fn designing(app: &mut App, id: ComponentId) {
    app.get_dyn_mut(id)
        .unwrap()
        .base_mut()
        .state
        .include(ccl::component::ComponentStateFlag::Designing);
}

fn ctrl() -> ShiftState {
    let mut s = ShiftState::empty();
    s.include(ShiftKey::Ctrl);
    s
}

// ---- HeatMap -------------------------------------------------------------------

fn heat(app: &mut App) -> (Handle<Form>, Handle<HeatMap>) {
    let f = app.create_form::<Form>();
    app.control_mut(f.id())
        .unwrap()
        .ctl_mut()
        .set_size(600, 400);
    let h = app.create_control::<HeatMap>(Some(f.id()), f.id());
    app.control_mut(h.id())
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 420, 220);
    app[h].set_row_labels(["Mon", "Tue", "Wed"]);
    app[h].set_column_labels(["8a", "9a", "10a", "11a"]);
    app[h].set_values(vec![
        vec![1.0, 2.0, 3.0, 4.0],
        vec![5.0, 6.0, f64::NAN, 8.0],
        vec![9.0, 10.0, 11.0, 12.0],
    ]);
    app.show_form(f);
    app.pump(1);
    (f, h)
}

#[test]
fn heat_map_lays_out_and_hit_tests_cells() {
    let mut app = App::headless();
    let (_f, h) = heat(&mut app);
    let l = app[h].layout(&app);
    assert_eq!((l.rows, l.cols), (3, 4));
    assert!(
        l.grid.left > 0 && l.grid.top > 0,
        "labels left of and above the cells: {:?}",
        l.grid
    );
    assert!(l.legend_bar.left > l.grid.right, "the legend on the right");
    // Every cell's center hits that cell; the gap separates neighbors.
    for r in 0..3 {
        for c in 0..4 {
            let cr = app[h].cell_rect(&app, r, c);
            assert!(cr.width() > 10 && cr.height() > 10);
            let mid = Point::new((cr.left + cr.right) / 2, (cr.top + cr.bottom) / 2);
            assert_eq!(app[h].cell_at(&app, mid.x, mid.y), Some((r, c)));
        }
    }
    let a = app[h].cell_rect(&app, 0, 0);
    let b = app[h].cell_rect(&app, 0, 1);
    assert_eq!(b.left - a.right, 2, "a 2 pixel gap");
    assert_eq!(app[h].cell_at(&app, 1, 1), None, "outside the grid");
    // A legend below moves it under the cells.
    app[h].set_legend(HeatMapLegend::Bottom);
    let l2 = app[h].layout(&app);
    assert!(l2.legend_bar.top > l2.grid.bottom && l2.grid.right > l.grid.right);
    app[h].set_legend(HeatMapLegend::None);
    assert!(app[h].layout(&app).legend_bar.is_empty());
}

#[test]
fn heat_map_scales_colours_and_formats_values() {
    let mut app = App::headless();
    let (_f, h) = heat(&mut app);
    assert_eq!(app[h].range(), (1.0, 12.0));
    assert_eq!(app[h].scale_position(1.0), 0.0);
    assert_eq!(app[h].scale_position(12.0), 1.0);
    // Sequential: more is darker on a light style.
    let lum = |c: Color| {
        let (r, g, b) = c.to_rgb_default();
        r as u32 + g as u32 + b as u32
    };
    assert!(lum(app[h].color_of(12.0)) < lum(app[h].color_of(1.0)));
    assert_eq!(app[h].value(1, 2), None, "a missing cell");
    assert_eq!(app[h].cell_text(1, 2), "Tue · 10a: no value");
    app[h].set_value_format("0.0");
    assert_eq!(app[h].cell_text(2, 3), "Wed · 11a: 12.0");
    // A fixed range clamps.
    app[h].set_range(0.0, 10.0);
    assert_eq!(app[h].scale_position(12.0), 1.0);
    assert_eq!(app[h].scale_position(5.0), 0.5);
    // Diverging: symmetric around the midpoint, which is neutral gray.
    app[h].set_auto_range(true);
    app[h].set_color_scale(HeatMapColorScale::Diverging);
    app[h].set_midpoint(10.0);
    assert_eq!(app[h].range(), (1.0, 19.0));
    let (r, g, b) = app[h].color_of(10.0).to_rgb_default();
    assert!(
        r.abs_diff(g) < 8 && g.abs_diff(b) < 8,
        "gray at the midpoint: {r} {g} {b}"
    );
    let (r, _, b) = app[h].color_of(1.0).to_rgb_default();
    assert!(b > r, "below: blue");
    let (r, _, b) = app[h].color_of(19.0).to_rgb_default();
    assert!(r > b, "above: red");
}

#[test]
fn heat_map_keyboard_click_and_hover() {
    let mut app = App::headless();
    let (_f, h) = heat(&mut app);
    let log: Rc<RefCell<Vec<(i32, i32)>>> = Rc::default();
    let clicks: Rc<RefCell<Vec<(i32, i32)>>> = Rc::default();
    let (l2, c2) = (log.clone(), clicks.clone());
    app[h]
        .on_select_cell
        .set(move |_, _, a: &mut HeatMapCellArgs| l2.borrow_mut().push((a.row, a.col)));
    app[h]
        .on_cell_click
        .set(move |_, _, a: &mut HeatMapCellArgs| c2.borrow_mut().push((a.row, a.col)));
    let none = ShiftState::empty();
    key(&mut app, h.id(), VirtualKey::RIGHT, none);
    assert_eq!(
        app[h].selected(),
        Some((0, 0)),
        "the first key selects the first cell"
    );
    key(&mut app, h.id(), VirtualKey::RIGHT, none);
    key(&mut app, h.id(), VirtualKey::DOWN, none);
    assert_eq!(app[h].selected(), Some((1, 1)));
    key(&mut app, h.id(), VirtualKey::END, none);
    assert_eq!(app[h].selected(), Some((1, 3)));
    key(&mut app, h.id(), VirtualKey::RIGHT, none);
    assert_eq!(app[h].selected(), Some((1, 3)), "stops at the edge");
    key(&mut app, h.id(), VirtualKey::HOME, ctrl());
    assert_eq!(app[h].selected(), Some((0, 0)));
    key(&mut app, h.id(), VirtualKey::END, ctrl());
    assert_eq!(app[h].selected(), Some((2, 3)));
    assert_eq!(
        *log.borrow(),
        [(0, 0), (0, 1), (1, 1), (1, 3), (0, 0), (2, 3)]
    );
    key(&mut app, h.id(), VirtualKey::SPACE, none);
    assert_eq!(*clicks.borrow(), [(2, 3)]);
    // A click selects and clicks.
    let cr = app[h].cell_rect(&app, 2, 1);
    app.dispatch(h.id(), Message::MouseDown(left(cr.left + 3, cr.top + 3)));
    assert_eq!(app[h].selected(), Some((2, 1)));
    assert_eq!(clicks.borrow().last(), Some(&(2, 1)));
    // Hover: the cell, its text as the application's hint.
    let cr = app[h].cell_rect(&app, 0, 2);
    app.dispatch(
        h.id(),
        Message::MouseMove(MouseMoveArgs {
            shift: none,
            x: cr.left + 4,
            y: cr.top + 4,
        }),
    );
    assert_eq!(app[h].hot(), Some((0, 2)));
    assert_eq!(app.hint(), "Mon · 10a: 3");
    app.dispatch(h.id(), Message::MouseLeave);
    assert_eq!(app[h].hot(), None);
}

#[test]
fn heat_map_streams_and_shows_a_sample_when_designing() {
    let text = "object Form1: Form\n  object HeatMap1: HeatMap\n    Left = 8\n    Top = 8\n    Width = 300\n    Height = 160\n    RowLabels.Strings = (\n      'A'\n      'B')\n    ColumnLabels.Strings = (\n      'x'\n      'y'\n      'z')\n    Values.Strings = (\n      '1 2 3'\n      '4 - 6.5')\n    ColorScale = hcsDiverging\n    ValueFormat = '0.0'\n    CellRadius = 0\n    Legend = hlBottom\n  end\nend\n";
    let mut a = App::headless();
    let f = ccl::rfm::load(&mut a, text).unwrap().root.unwrap();
    let h = a.find::<HeatMap>(f, "HeatMap1").unwrap();
    assert_eq!(a[h].dimensions(), (2, 3));
    assert_eq!(a[h].value(1, 2), Some(6.5));
    assert_eq!(a[h].value(1, 1), None);
    assert_eq!(a[h].color_scale(), HeatMapColorScale::Diverging);
    assert_eq!(a[h].legend(), HeatMapLegend::Bottom);
    let first = ccl::rfm::write(&a, f);
    assert!(first.contains("'4 - 6.5'"), "{first}");
    let mut b = App::headless();
    let f2 = ccl::rfm::load(&mut b, &first).unwrap().root.unwrap();
    assert_eq!(ccl::rfm::write(&b, f2), first, "streams back the same");
    // An empty map in the designer draws the sample.
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let h = app.create_control::<HeatMap>(Some(f.id()), f.id());
    assert_eq!(app[h].layout(&app).rows, 0);
    designing(&mut app, h.id());
    let l = app[h].layout(&app);
    assert_eq!((l.rows, l.cols), (7, 10));
}

#[test]
fn heat_map_fills_from_a_list_binding() {
    use ccl::binding::{BindingSource, ObservableList};
    ccl::observable! {
        #[derive(Debug, Default, Clone)]
        pub struct Region {
            name, set_name: String => Name: Str;
            q1, set_q1: f64 => Q1: Float;
            q2, set_q2: f64 => Q2: Float;
        }
    }
    let region = |n: &str, a: f64, b: f64| {
        let mut r = Region::default();
        r.set_name(n.into());
        r.set_q1(a);
        r.set_q2(b);
        r
    };
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let r = ccl::rfm::load_into(&mut app, f, "object Form1: Form\n  object Src: BindingSource\n  end\n  object Map: HeatMap\n  end\nend\n").unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    app.show_form(f);
    let h = app.find::<HeatMap>(f.id(), "Map").unwrap();
    let bs = app.find::<BindingSource>(f.id(), "Src").unwrap();
    let list = ObservableList::from_vec(vec![region("North", 1.5, 2.0), region("South", 3.0, 4.5)]);
    app[bs].set_list(&list);
    let link = app.bind_list(h, bs, "Name");
    app[link].set_columns(vec!["Name".into(), "Q1".into(), "Q2".into()]);
    app.pump(1);
    assert_eq!(app[h].row_labels(), ["North", "South"]);
    assert_eq!(app[h].column_labels(), ["Q1", "Q2"]);
    assert_eq!(app[h].values(), [vec![1.5, 2.0], vec![3.0, 4.5]]);
    // The current item selects its row.
    app[bs].set_position(1);
    app.pump(1);
    assert_eq!(app[h].selected().map(|s| s.0), Some(1));
}

#[test]
fn heat_map_tells_screen_readers_its_cells() {
    let mut app = App::headless();
    let (_f, h) = heat(&mut app);
    app[h].set_selected(Some((2, 1)));
    let info = ccl::access::accessible_info(&app, h.id()).unwrap();
    assert_eq!(info.role, ccl::access::AccessibleRole::Table);
    assert_eq!(info.value.as_deref(), Some("Wed · 9a: 10"));
    assert!(
        info.description.contains("3 rows, 4 columns"),
        "{}",
        info.description
    );
    let tree = ccl::access::tree::build_control_tree(&app, h.id()).unwrap();
    let cell = tree
        .nodes
        .iter()
        .find(|n| n.info.name == "Tue · 11a: 8")
        .expect("a cell node");
    assert_eq!(cell.info.role, ccl::access::AccessibleRole::Cell);
    let rows = tree
        .nodes
        .iter()
        .filter(|n| n.info.role == ccl::access::AccessibleRole::Row)
        .count();
    assert_eq!(rows, 3);
    // Clicking a cell through the screen reader selects it.
    let item = cell.item;
    assert!(ccl::access::tree::perform_action(
        &mut app,
        h.id(),
        item,
        &ccl::access::tree::AccessAction::Click
    ));
    assert_eq!(app[h].selected(), Some((1, 3)));
}

// ---- Gantt ---------------------------------------------------------------------

fn plan() -> Vec<GanttTask> {
    let mut a = GanttTask::new("Design", d(2026, 10, 5), d(2026, 10, 9));
    a.name = "design".into();
    a.progress = 100;
    let mut b = GanttTask::new("Build", d(2026, 10, 12), d(2026, 10, 23));
    b.name = "build".into();
    b.progress = 40;
    b.depends_on = "design".into();
    let mut c = GanttTask::new("Release", d(2026, 10, 26), d(2026, 10, 26));
    c.name = "release".into();
    c.milestone = true;
    c.depends_on = "build, 0".into();
    vec![a, b, c]
}

fn gantt(app: &mut App) -> (Handle<Form>, Handle<Gantt>) {
    let f = app.create_form::<Form>();
    app.control_mut(f.id())
        .unwrap()
        .ctl_mut()
        .set_size(800, 400);
    let g = app.create_control::<Gantt>(Some(f.id()), f.id());
    app.control_mut(g.id())
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 700, 240);
    app[g].set_today(Some(d(2026, 10, 14)));
    for t in plan() {
        app[g].add_task(t);
    }
    app[g].set_zoom(GanttZoom::Day);
    app.show_form(f);
    app.pump(1);
    app[g].set_scroll_pos(0, 0);
    (f, g)
}

#[test]
fn gantt_lays_out_dates_bars_and_hit_tests() {
    let mut app = App::headless();
    let (_f, g) = gantt(&mut app);
    let l = app[g].layout(&app);
    assert_eq!(l.names.width(), 150);
    assert!(l.body.left > l.names.right && l.body.top >= l.header.bottom);
    // Day zoom: the timeline starts two days before the first task.
    assert_eq!(app[g].origin(), d(2026, 10, 3));
    let tasks: Vec<GanttTask> = app[g].tasks().iter().cloned().collect();
    let bar = app[g].bar_rect(&l, 0, &tasks[0]);
    assert_eq!(bar.width(), 5 * 32, "five days of 32 pixels");
    assert_eq!(bar.left, l.body.left + 2 * 32);
    assert_eq!(app[g].date_at(&l, bar.left + 1), d(2026, 10, 5));
    let my = (bar.top + bar.bottom) / 2;
    assert_eq!(
        app[g].hit_test(&app, bar.left + 1, my),
        Some((0, GanttPart::StartEdge))
    );
    assert_eq!(
        app[g].hit_test(&app, bar.right - 1, my),
        Some((0, GanttPart::FinishEdge))
    );
    assert_eq!(
        app[g].hit_test(&app, bar.left + 40, my),
        Some((0, GanttPart::Body))
    );
    assert_eq!(
        app[g].hit_test(&app, bar.right + 60, my),
        Some((0, GanttPart::Row))
    );
    assert_eq!(app[g].hit_test(&app, 20, my), Some((0, GanttPart::Name)));
    assert_eq!(app[g].task_at(&app, 20, 2), None, "the header");
    // The milestone: a diamond at its date.
    let m = app[g].bar_rect(&l, 2, &tasks[2]);
    let mx = app[g].date_x(&l, d(2026, 10, 26)).round() as i32;
    assert_eq!((m.left + m.right) / 2, mx);
    assert_eq!(
        app[g].hit_test(&app, mx, (m.top + m.bottom) / 2),
        Some((2, GanttPart::Body))
    );
    // Dependencies by name and index.
    assert_eq!(app[g].predecessors(1), [0]);
    assert_eq!(app[g].predecessors(2), [1, 0]);
    assert_eq!(
        app[g].task_text(1),
        "Build: Oct 12 2026 – Oct 23 2026, 12 days, 40% done"
    );
}

/// Bar labels go right of their bar, left of it (and of the arrows into
/// it) near the chart's right edge, and over the today line.
#[test]
fn gantt_labels_flip_at_the_right_edge_and_cover_the_today_line() {
    let mut app = App::headless();
    let (_f, g) = gantt(&mut app);
    let label_x = |app: &App, text: &str| {
        let mut rec = ccl::graphics::RecordingCanvas::default();
        let info = app.paint_info(g.id()).unwrap();
        app.control(g.id())
            .unwrap()
            .paint_with_app(app, &mut rec, &info);
        let l = app[g].layout(app);
        // The label in the timeline, not the title in the task column.
        let x_of = |o: &str| {
            o.split("x: ")
                .nth(1)
                .and_then(|v| v.split(',').next())
                .and_then(|v| v.parse::<i32>().ok())
        };
        let at = rec
            .ops
            .iter()
            .position(|o| {
                o.starts_with("text")
                    && o.contains(&format!("{text:?}"))
                    && x_of(o).is_some_and(|x| x >= l.body.left)
            })
            .expect(text);
        (x_of(&rec.ops[at]).unwrap(), at, rec.ops)
    };
    let tasks: Vec<GanttTask> = app[g].tasks().iter().cloned().collect();
    // Room on the right: the milestone's title follows it.
    let l = app[g].layout(&app);
    let m = app[g].bar_rect(&l, 2, &tasks[2]);
    app[g].set_scroll_pos(m.left - l.body.left - 200, 0);
    let l = app[g].layout(&app);
    let m = app[g].bar_rect(&l, 2, &tasks[2]);
    assert!(label_x(&app, "Release").0 > m.right);
    // At the right edge: left of the diamond and of the arrows coming in.
    let sx = app[g].scroll_pos().0;
    app[g].set_scroll_pos(m.right + sx - 690, 0);
    let l = app[g].layout(&app);
    let m = app[g].bar_rect(&l, 2, &tasks[2]);
    assert!(m.right <= 700 && m.right > 650, "{m:?}");
    let (x, _, _) = label_x(&app, "Release");
    assert!(x < m.left - 6 && x > l.body.left, "{x} {m:?}");
    // The arrows' bends in view: left of them too.
    app[g].tasks_mut().get_mut(2).unwrap().depends_on = "build".into();
    let (x, _, _) = label_x(&app, "Release");
    let build = app[g].bar_rect(&l, 1, &tasks[1]);
    assert!(x < build.right - 6, "{x} {build:?}");
    // The today line under the percentage next to it.
    app[g].set_today(Some(d(2026, 10, 10)));
    app[g].set_scroll_pos(0, 0);
    let (_, at, ops) = label_x(&app, "100%");
    let today = ops
        .iter()
        .position(|o| o.starts_with("fill") && o.ends_with(&Color::ACCENT.to_rfm()))
        .unwrap();
    assert!(today < at, "the label is drawn after the today line");
}

#[test]
fn gantt_drags_move_and_resize_with_snapping_and_refusal() {
    let mut app = App::headless();
    let (_f, g) = gantt(&mut app);
    let changes: Rc<RefCell<Vec<(i32, Date, Date)>>> = Rc::default();
    let refuse = Rc::new(RefCell::new(false));
    let (c2, r2) = (changes.clone(), refuse.clone());
    app[g]
        .on_task_change
        .set(move |_, _, a: &mut GanttTaskChangeArgs| {
            c2.borrow_mut().push((a.index, a.start, a.finish));
            a.allow = !*r2.borrow();
        });
    let l = app[g].layout(&app);
    let bar = |app: &App| {
        let t = app[g].tasks().get(0).unwrap().clone();
        app[g].bar_rect(&app[g].layout(app), 0, &t)
    };
    let b = bar(&app);
    let my = (b.top + b.bottom) / 2;
    let none = ShiftState::empty();
    // Move: two days and a bit snap to two days.
    app.dispatch(g.id(), Message::MouseDown(left(b.left + 40, my)));
    assert_eq!(app[g].selected(), Some(0));
    app.dispatch(
        g.id(),
        Message::MouseMove(MouseMoveArgs {
            shift: none,
            x: b.left + 40 + 2 * 32 + 10,
            y: my,
        }),
    );
    app.dispatch(
        g.id(),
        Message::MouseUp(left(b.left + 40 + 2 * 32 + 10, my)),
    );
    let t = app[g].tasks().get(0).unwrap().clone();
    assert_eq!((t.start, t.finish), (d(2026, 10, 7), d(2026, 10, 11)));
    // Resize the finish: three days on.
    let b = bar(&app);
    app.dispatch(g.id(), Message::MouseDown(left(b.right - 1, my)));
    app.dispatch(
        g.id(),
        Message::MouseMove(MouseMoveArgs {
            shift: none,
            x: b.right - 1 + 3 * 32,
            y: my,
        }),
    );
    app.dispatch(g.id(), Message::MouseUp(left(b.right - 1 + 3 * 32, my)));
    let t = app[g].tasks().get(0).unwrap().clone();
    assert_eq!((t.start, t.finish), (d(2026, 10, 7), d(2026, 10, 14)));
    // The start edge cannot pass the finish.
    let b = bar(&app);
    app.dispatch(g.id(), Message::MouseDown(left(b.left + 1, my)));
    app.dispatch(
        g.id(),
        Message::MouseMove(MouseMoveArgs {
            shift: none,
            x: b.left + 40 * 32,
            y: my,
        }),
    );
    app.dispatch(g.id(), Message::MouseUp(left(b.left + 40 * 32, my)));
    let t = app[g].tasks().get(0).unwrap().clone();
    assert_eq!((t.start, t.finish), (d(2026, 10, 14), d(2026, 10, 14)));
    assert_eq!(changes.borrow().len(), 3);
    // Refused: nothing changes.
    *refuse.borrow_mut() = true;
    let b = bar(&app);
    app.dispatch(g.id(), Message::MouseDown(left(b.left + b.width() / 2, my)));
    app.dispatch(
        g.id(),
        Message::MouseMove(MouseMoveArgs {
            shift: none,
            x: b.left + b.width() / 2 + 64,
            y: my,
        }),
    );
    app.dispatch(
        g.id(),
        Message::MouseUp(left(b.left + b.width() / 2 + 64, my)),
    );
    let t = app[g].tasks().get(0).unwrap().clone();
    assert_eq!(t.start, d(2026, 10, 14));
    assert_eq!(changes.borrow().len(), 4);
    // Read only: no drag at all.
    *refuse.borrow_mut() = false;
    app[g].set_read_only(true);
    app.dispatch(g.id(), Message::MouseDown(left(b.left + b.width() / 2, my)));
    app.dispatch(
        g.id(),
        Message::MouseMove(MouseMoveArgs {
            shift: none,
            x: b.left + 200,
            y: my,
        }),
    );
    app.dispatch(g.id(), Message::MouseUp(left(b.left + 200, my)));
    assert_eq!(changes.borrow().len(), 4);
    let _ = l;
}

#[test]
fn gantt_keyboard_zoom_and_scroll() {
    let mut app = App::headless();
    let (_f, g) = gantt(&mut app);
    let none = ShiftState::empty();
    key(&mut app, g.id(), VirtualKey::DOWN, none);
    assert_eq!(app[g].selected(), Some(0));
    key(&mut app, g.id(), VirtualKey::DOWN, none);
    key(&mut app, g.id(), VirtualKey::DOWN, none);
    key(&mut app, g.id(), VirtualKey::DOWN, none);
    assert_eq!(app[g].selected(), Some(2), "stops at the last");
    key(&mut app, g.id(), VirtualKey::HOME, none);
    assert_eq!(app[g].selected(), Some(0));
    // Ctrl+Right moves the task a day, Ctrl+Shift+Right its finish.
    key(&mut app, g.id(), VirtualKey::RIGHT, ctrl());
    let t = app[g].tasks().get(0).unwrap().clone();
    assert_eq!((t.start, t.finish), (d(2026, 10, 6), d(2026, 10, 10)));
    let mut cs = ctrl();
    cs.include(ShiftKey::Shift);
    key(&mut app, g.id(), VirtualKey::RIGHT, cs);
    assert_eq!(app[g].tasks().get(0).unwrap().finish, d(2026, 10, 11));
    // Zoom: - is coarser, + finer; the event fires.
    let zooms = Rc::new(RefCell::new(0));
    let z2 = zooms.clone();
    app[g]
        .on_zoom_change
        .set(move |_, _, _: &mut ()| *z2.borrow_mut() += 1);
    key(&mut app, g.id(), VirtualKey::OEM_MINUS, none);
    assert_eq!(app[g].zoom(), GanttZoom::Week);
    key(&mut app, g.id(), VirtualKey::OEM_MINUS, none);
    assert_eq!(app[g].zoom(), GanttZoom::Month);
    key(&mut app, g.id(), VirtualKey::OEM_MINUS, none);
    assert_eq!(app[g].zoom(), GanttZoom::Month);
    key(&mut app, g.id(), VirtualKey::OEM_PLUS, none);
    assert_eq!(app[g].zoom(), GanttZoom::Week);
    assert_eq!(*zooms.borrow(), 3);
    // Ctrl+wheel zooms too.
    app.dispatch(
        g.id(),
        Message::MouseWheel(MouseWheelArgs {
            shift: ctrl(),
            delta: 120,
            pos: Point::new(300, 100),
            handled: false,
        }),
    );
    assert_eq!(app[g].zoom(), GanttZoom::Day);
    // Scrolling: arrows without a selection scroll; the wheel with Shift
    // scrolls sideways; never past the ends.
    app[g].set_selected(None);
    app[g].set_scroll_pos(0, 0);
    key(&mut app, g.id(), VirtualKey::RIGHT, none);
    assert!(app[g].scroll_pos().0 > 0);
    app.dispatch(
        g.id(),
        Message::MouseWheel(MouseWheelArgs {
            shift: none,
            delta: 120,
            pos: Point::new(300, 100),
            handled: false,
        }),
    );
    assert_eq!(app[g].scroll_pos().1, 0, "no rows to scroll");
    app[g].set_scroll_pos(-50, 0);
    assert_eq!(app[g].scroll_pos().0, 0);
    app[g].set_scroll_pos(1_000_000, 0);
    let max = app[g].content_width() - app[g].layout(&app).body.width();
    assert_eq!(app[g].scroll_pos().0, max);
}

#[test]
fn gantt_streams_its_tasks() {
    let text = "object Form1: Form\n  object Gantt1: Gantt\n    Width = 500\n    Height = 200\n    Zoom = gzMonth\n    Today = '2026-10-14'\n    Tasks = <\n      item\n        Name = 'a'\n        Caption = 'Alpha'\n        Start = '2026-10-01'\n        Finish = '2026-10-20'\n        Progress = 50\n        Color = clRed\n        Group = 'One'\n      end\n      item\n        Name = 'b'\n        Start = '2026-10-21'\n        Finish = '2026-10-21'\n        Milestone = True\n        DependsOn = 'a'\n      end>\n  end\nend\n";
    let mut a = App::headless();
    let f = ccl::rfm::load(&mut a, text).unwrap().root.unwrap();
    let g = a.find::<Gantt>(f, "Gantt1").unwrap();
    assert_eq!(a[g].zoom(), GanttZoom::Month);
    assert_eq!(a[g].today(), d(2026, 10, 14));
    let t: Vec<GanttTask> = a[g].tasks().iter().cloned().collect();
    assert_eq!(t.len(), 2);
    assert_eq!(
        (
            t[0].title(),
            t[0].start,
            t[0].finish,
            t[0].progress,
            t[0].color
        ),
        ("Alpha", d(2026, 10, 1), d(2026, 10, 20), 50, Color::RED)
    );
    assert!(t[1].milestone && t[1].title() == "b");
    assert_eq!(a[g].predecessors(1), [0]);
    let first = ccl::rfm::write(&a, f);
    let mut b = App::headless();
    let f2 = ccl::rfm::load(&mut b, &first).unwrap().root.unwrap();
    assert_eq!(ccl::rfm::write(&b, f2), first, "streams back the same");
}

#[test]
fn gantt_tells_screen_readers_its_tasks() {
    let mut app = App::headless();
    let (_f, g) = gantt(&mut app);
    app[g].set_selected(Some(1));
    let info = ccl::access::accessible_info(&app, g.id()).unwrap();
    assert_eq!(info.role, ccl::access::AccessibleRole::List);
    assert!(
        info.description.starts_with("3 tasks"),
        "{}",
        info.description
    );
    assert_eq!(
        info.value.as_deref(),
        Some("Build: Oct 12 2026 – Oct 23 2026, 12 days, 40% done")
    );
    let tree = ccl::access::tree::build_control_tree(&app, g.id()).unwrap();
    let rel = tree
        .nodes
        .iter()
        .find(|n| n.info.name == "Release")
        .expect("a task node");
    assert_eq!(rel.info.role, ccl::access::AccessibleRole::ListItem);
    assert!(ccl::access::tree::perform_action(
        &mut app,
        g.id(),
        rel.item,
        &ccl::access::tree::AccessAction::Click
    ));
    assert_eq!(app[g].selected(), Some(2));
}

#[test]
fn gantt_shows_a_sample_in_the_designer() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let g = app.create_control::<Gantt>(Some(f.id()), f.id());
    app[g].set_today(Some(d(2026, 10, 14)));
    assert_eq!(app[g].task_at(&app, 20, 80), None);
    designing(&mut app, g.id());
    assert!(app[g].task_at(&app, 20, 80).is_some(), "sample tasks");
    assert!(app[g].tasks().is_empty(), "not stored");
}

// ---- Rendering at 192 DPI ----------------------------------------------------------

#[cfg(windows)]
mod render {
    use super::*;
    use ccl::widgetsets::win32::canvas::{GdiCanvas, GdiMetrics};
    use ccl::widgetsets::win32::ffi::*;

    pub fn render(lw: i32, lh: i32, dpi: i32, paint: impl FnOnce(&mut dyn Canvas)) -> Image {
        let metrics = GdiMetrics::with_dpi(dpi);
        let (w, h) = (metrics.dev(lw), metrics.dev(lh));
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            let dc = CreateCompatibleDC(screen);
            ReleaseDC(std::ptr::null_mut(), screen);
            let info = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(
                dc,
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            let old = SelectObject(dc, bmp);
            {
                let mut c = GdiCanvas::new(dc, &metrics);
                paint(&mut c);
            }
            GdiFlush();
            let px = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize);
            let mut img = Image::new(w, h);
            for (i, p) in px.iter().enumerate() {
                img.pixels[i] = 0xFF00_0000 | (p & 0x00FF_FFFF);
            }
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
            img
        }
    }

    pub fn paint_control(app: &App, id: ComponentId, c: &mut dyn Canvas, at: Point, focused: bool) {
        let Some(ctl) = app.control(id) else { return };
        let mut info = app.paint_info(id).unwrap();
        info.focused = focused;
        let b = Rect::bounds(at.x, at.y, ctl.ctl().width(), ctl.ctl().height());
        let o = c.set_origin(Point::default());
        let clip = c.set_clip(Some(b));
        c.set_origin(at);
        c.fill_rect(Rect::new(0, 0, b.width(), b.height()), info.color);
        ctl.paint_with_app(app, c, &info);
        c.set_origin(Point::default());
        c.set_clip(clip);
        c.set_origin(o);
    }
}

#[cfg(windows)]
pub(crate) fn hc_black_style() -> ccl::styles::Style {
    use ccl::types::SystemColor as S;
    let mut st = ccl::styles::Style::new("HC Test Black", true);
    for s in S::ALL {
        let v: u32 = match s {
            S::Highlight | S::MenuHighlight | S::Accent => 0x1AEBFF,
            S::HighlightText => 0x000000,
            S::GrayText => 0x3FF23F,
            S::HotLight => 0xFFFF00,
            S::BtnText
            | S::WindowText
            | S::MenuText
            | S::InfoText
            | S::CaptionText
            | S::InactiveCaptionText => 0xFFFFFF,
            S::BtnShadow
            | S::BtnHighlight
            | S::WindowFrame
            | S::ActiveBorder
            | S::InactiveBorder
            | S::DkShadow3D
            | S::Light3D => 0xFFFFFF,
            _ => 0x000000,
        };
        st.set_color(
            *s,
            Some(Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)),
        );
    }
    st
}

/// The heat map and the gantt in light, dark and high contrast at 192
/// DPI, for looking at: `CCL_DASH_PNG=<dir> cargo test -p ccl --test suite
/// dashboard_grids_render -- --ignored`.
#[cfg(windows)]
#[test]
#[ignore = "tool: writes dashboard PNGs to $CCL_DASH_PNG"]
fn dashboard_grids_render() {
    use ccl::visuals;
    let Ok(dir) = std::env::var("CCL_DASH_PNG") else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    visuals::set_motion_override(Some(false));
    for theme in ["light", "dark", "hc"] {
        let mut app = App::new(Box::new(ccl::widgetset::NoGui::pixel()));
        ccl::styles::bundled::register_all();
        match theme {
            "dark" => {
                visuals::set_high_contrast_override(Some(false));
                assert!(app.set_style("Windows11 Dark"));
            }
            "hc" => {
                app.register_style(hc_black_style());
                assert!(app.set_style("HC Test Black"));
                visuals::set_high_contrast_override(Some(true));
            }
            _ => {
                visuals::set_high_contrast_override(Some(false));
                app.set_style("Native");
            }
        }
        let f = app.create_form::<Form>();
        app.control_mut(f.id())
            .unwrap()
            .ctl_mut()
            .set_size(1000, 900);
        // A heat map of visits, one selected and one hovered cell.
        let h = app.create_control::<HeatMap>(Some(f.id()), f.id());
        app.control_mut(h.id())
            .unwrap()
            .ctl_mut()
            .set_bounds(0, 0, 520, 250);
        designing(&mut app, h.id());
        // A diverging one with a legend below.
        let h2 = app.create_control::<HeatMap>(Some(f.id()), f.id());
        app.control_mut(h2.id())
            .unwrap()
            .ctl_mut()
            .set_bounds(0, 0, 360, 250);
        app[h2].set_row_labels(["Search", "Checkout", "Profile", "Feed"]);
        app[h2].set_column_labels(["EU", "US", "APAC", "LATAM"]);
        app[h2].set_values(vec![
            vec![-4.2, 1.5, 3.8, -0.6],
            vec![6.1, -2.4, 0.3, f64::NAN],
            vec![-7.5, -1.2, 2.2, 5.4],
            vec![0.8, 3.3, -5.1, 1.1],
        ]);
        app[h2].set_color_scale(HeatMapColorScale::Diverging);
        app[h2].set_value_format("0.0");
        app[h2].set_legend(HeatMapLegend::Bottom);
        app[h2].set_selected(Some((1, 1)));
        let g = app.create_control::<Gantt>(Some(f.id()), f.id());
        app.control_mut(g.id())
            .unwrap()
            .ctl_mut()
            .set_bounds(0, 0, 900, 250);
        app[g].set_today(Some(d(2026, 10, 14)));
        designing(&mut app, g.id());
        let g2 = app.create_control::<Gantt>(Some(f.id()), f.id());
        app.control_mut(g2.id())
            .unwrap()
            .ctl_mut()
            .set_bounds(0, 0, 900, 200);
        app[g2].set_today(Some(d(2026, 10, 14)));
        for t in plan() {
            app[g2].add_task(t);
        }
        app[g2].set_zoom(GanttZoom::Day);
        app[g2].set_selected(Some(1));
        app.show_form(f);
        app.pump(1);
        // Hover a heat map cell for its callout.
        let cr = app[h].cell_rect(&app, 3, 4);
        app.dispatch(
            h.id(),
            Message::MouseMove(MouseMoveArgs {
                shift: ShiftState::empty(),
                x: cr.left + 4,
                y: cr.top + 4,
            }),
        );
        let (lw, lh) = (920, 250 + 250 + 250 + 200 + 5 * 16);
        let img = render::render(lw, lh, 192, |c| {
            c.fill_rect(Rect::new(0, 0, lw, lh), Color::FORM);
            render::paint_control(&app, h.id(), c, Point::new(10, 10), false);
            render::paint_control(&app, h2.id(), c, Point::new(550, 10), true);
            render::paint_control(&app, g.id(), c, Point::new(10, 276), false);
            render::paint_control(&app, g2.id(), c, Point::new(10, 542), true);
            let _ = lh;
        });
        std::fs::write(format!("{dir}/grids-{theme}.png"), img.save_png()).unwrap();
    }
    visuals::set_high_contrast_override(None);
    visuals::set_motion_override(None);
}
