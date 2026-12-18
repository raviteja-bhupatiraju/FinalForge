//! The Charts package against a headless application: forms that stream
//! and load, the tools, hit-testing, painting to a canvas and a bitmap,
//! export, accessibility.

use ccl::controls::{Control, PaintInfo};
use ccl::graphics::RecordingCanvas;
use ccl::messages::*;
use ccl::prelude::*;
use ccl::reflect::Value;
use ccl_charts::*;

fn app() -> App {
    let mut app = App::headless();
    ccl_charts::register_classes(&mut app.classes);
    app
}

fn info(w: i32, h: i32) -> PaintInfo {
    PaintInfo {
        color: Color::WINDOW,
        font: Font::default(),
        enabled: true,
        focused: false,
        client: Rect::new(0, 0, w, h),
    }
}

fn ops(app: &App, ch: Handle<Chart>, w: i32, h: i32) -> Vec<String> {
    let mut c = RecordingCanvas::new();
    c.metrics = None;
    app[ch].paint(&mut c, &info(w, h));
    c.ops
}

fn mouse(
    app: &mut App,
    ch: Handle<Chart>,
    kind: u8,
    button: MouseButton,
    shift: ShiftState,
    x: i32,
    y: i32,
) {
    app.with_taken_as::<Chart, _>(ch, |app, c| match kind {
        0 => c.mouse_down(
            app,
            &mut MouseArgs {
                button,
                shift,
                x,
                y,
            },
        ),
        1 => c.mouse_move(app, &mut MouseMoveArgs { shift, x, y }),
        _ => c.mouse_up(
            app,
            &mut MouseArgs {
                button,
                shift,
                x,
                y,
            },
        ),
    });
}

#[test]
fn chart_and_toolset_classes_are_registered() {
    let app = app();
    for n in ["Chart", "ChartToolset"] {
        assert!(app.classes.contains(n), "{n}");
    }
}

#[test]
fn chart_zoom_tool_and_axis_range() {
    let mut app = app();
    let f = app.create_form::<Form>();
    let ts = app.create_named::<ChartToolset>(Some(f.id()), "ChartToolset1");
    app[ts].add(
        ChartToolKind::ZoomDrag,
        MouseButton::Left,
        ShiftState::empty(),
    );
    app[ts].add(
        ChartToolKind::PanDrag,
        MouseButton::Right,
        ShiftState::empty(),
    );
    let ch = app.create_control::<Chart>(Some(f.id()), f.id());
    ccl::reflect::Reflect::set_prop(&mut app[ch], "Name", Value::Str("Chart1".into())).unwrap();
    app.control_mut(ch)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 400, 300);
    app[ch].set_toolset(Some(ts.id()));
    let s = app[ch].add_series(SeriesKind::Line, "Data");
    for x in 0..=10 {
        app[ch]
            .series_mut()
            .get_mut(s)
            .unwrap()
            .add_xy(x as f64, (x * x) as f64);
    }
    let full = app[ch].extent();
    assert!(!app[ch].is_zoomed());
    let l = ShiftState::empty();
    // Drag a rectangle: zoomed in.
    mouse(&mut app, ch, 0, MouseButton::Left, l, 120, 80);
    mouse(&mut app, ch, 1, MouseButton::Left, l, 220, 180);
    mouse(&mut app, ch, 2, MouseButton::Left, l, 220, 180);
    let z = app[ch].extent();
    assert!(app[ch].is_zoomed());
    assert!(
        z.x.1 - z.x.0 < full.x.1 - full.x.0 && z.y.1 - z.y.0 < full.y.1 - full.y.0,
        "{z:?} within {full:?}"
    );
    // Pan keeps the size and moves.
    mouse(&mut app, ch, 0, MouseButton::Right, l, 200, 150);
    mouse(&mut app, ch, 1, MouseButton::Right, l, 250, 150);
    mouse(&mut app, ch, 2, MouseButton::Right, l, 250, 150);
    let p = app[ch].extent();
    assert!(
        ((p.x.1 - p.x.0) - (z.x.1 - z.x.0)).abs() < 1e-9 && p.x.0 < z.x.0,
        "{p:?} from {z:?}"
    );
    // Dragging leftwards: the full extent again.
    mouse(&mut app, ch, 0, MouseButton::Left, l, 220, 180);
    mouse(&mut app, ch, 1, MouseButton::Left, l, 120, 80);
    mouse(&mut app, ch, 2, MouseButton::Left, l, 120, 80);
    assert!(!app[ch].is_zoomed());
    // A fixed range streams and limits the extent.
    {
        let a = app[ch].left_axis_mut();
        a.range.min = 0.0;
        a.range.max = 50.0;
        a.range.use_min = true;
        a.range.use_max = true;
        a.title = "Squares".into();
    }
    app[ch].bottom_axis_mut().inverted = true;
    let text = ccl::rfm::write(&app, f);
    assert!(
        text.contains("LeftAxis.Range.Max = 50.0")
            && text.contains("Toolset = ChartToolset1")
            && text.contains("BottomAxis.Inverted = True"),
        "{text}"
    );
    let mut app2 = self::app();
    let r = ccl::rfm::load(&mut app2, &text).unwrap();
    let ch2 = app2.find::<Chart>(r.root.unwrap(), "Chart1").unwrap();
    assert_eq!(app2[ch2].extent().y, (0.0, 50.0));
    assert_eq!(app2[ch2].left_title(), "Squares");
    assert!(app2[ch2].toolset().is_some());
    assert_eq!(
        app2[ch2].extent(),
        ChartExtent {
            x: app[ch].extent().x,
            y: (0.0, 50.0)
        }
    );
    // The values as text.
    assert!(app[ch].data_text().contains("Data\t3\t\t9"));
}

/// A lone pie's legend lists its slices (TChart's automatic legend); the
/// left axis title reads upwards beside the tick labels, not over the top
/// one.
#[test]
fn chart_pie_legend_lists_slices_and_left_title_is_turned() {
    let mut app = app();
    let f = app.create_form::<Form>();
    let ch = app.create_control::<Chart>(Some(f.id()), f.id());
    app.control_mut(ch)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 400, 300);
    let s = app[ch].add_series(SeriesKind::Pie, "Share");
    for (v, l) in [(5.0, "North"), (3.0, "South"), (2.0, "West")] {
        app[ch].series_mut().get_mut(s).unwrap().add(v, l);
    }
    let o = ops(&app, ch, 400, 300);
    for slice in ["North", "South", "West"] {
        assert!(
            o.iter()
                .any(|o| o.starts_with("text") && o.contains(&format!("\"{slice}\""))),
            "{slice}: {:?}",
            o.iter()
                .filter(|o| !o.starts_with("path"))
                .collect::<Vec<_>>()
        );
    }
    assert!(!o.iter().any(|o| o.contains("\"Share\"")), "{o:?}");
    // Two series: the legend names them.
    let line = app[ch].add_series(SeriesKind::Line, "Trend");
    for x in 0..5 {
        app[ch]
            .series_mut()
            .get_mut(line)
            .unwrap()
            .add_xy(x as f64, x as f64 * 10.0);
    }
    app[ch].left_axis_mut().title = "Units".into();
    let o = ops(&app, ch, 400, 300);
    assert!(
        o.iter().any(|o| o.contains("\"Share\"")) && o.iter().any(|o| o.contains("\"Trend\"")),
        "{o:?}"
    );
    let title = o.iter().find(|o| o.contains("\"Units\"")).unwrap();
    assert!(title.ends_with("@900"), "{title}");
}

#[test]
fn a_form_saved_by_the_old_chart_loads_unchanged() {
    // From the gallery sample, written before the chart moved into the package.
    let rfm = "object Form1: Form
  object Chart1: Chart
    Align = alClient
    TabOrder = 0
    Title = 'Sales by quarter'
    LeftAxis.Title = 'Units sold'
    Toolset = ChartToolset1
    Series = <
      item
        Title = '2025'
        Kind = skBar
        Color = clDefault
        ShowMarks = True
        Active = True
        Stacked = False
        Vertical = False
        Values = ('Q1=12' 'Q2=18' 'Q3=15' 'Q4=22')
      end
      item
        Title = '2026'
        Kind = skLine
        Color = clRed
        ShowMarks = False
        Active = True
        Stacked = False
        Vertical = False
        Values = ('Q1=14' 'Q2=21' 'Q3=19' 'Q4=27;clBlue')
      end
    >
  end
  object ChartToolset1: ChartToolset
    Tools = <
      item
        Kind = ctZoomDrag
        Button = mbLeft
        Shift = []
        Enabled = True
      end
    >
  end
end
";
    let mut app = app();
    let r = ccl::rfm::load(&mut app, rfm).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let ch = app.find::<Chart>(r.root.unwrap(), "Chart1").unwrap();
    assert_eq!(app[ch].series().len(), 2);
    let s = app[ch].series().get(1).unwrap();
    assert_eq!(s.kind, SeriesKind::Line);
    assert_eq!(s.color, Color::RED);
    assert_eq!(s.points()[3].color, Some(Color::BLUE));
    assert_eq!(s.values(), vec!["Q1=14", "Q2=21", "Q3=19", "Q4=27;clBlue"]);
    assert!(app[ch].toolset().is_some());
    // It writes back with the same property names.
    let text = ccl::rfm::write(&app, r.root.unwrap());
    for needle in [
        "Title = 'Sales by quarter'",
        "LeftAxis.Title = 'Units sold'",
        "Kind = skBar",
        "Values = (",
        "'Q2=18'",
    ] {
        assert!(text.contains(needle), "{needle}: {text}");
    }
}

#[test]
fn new_properties_stream_and_load() {
    let mut app = app();
    let f = app.create_form::<Form>();
    let ch = app.create_control::<Chart>(Some(f.id()), f.id());
    ccl::reflect::Reflect::set_prop(&mut app[ch], "Name", Value::Str("Sci".into())).unwrap();
    app[ch].set_palette(ChartPalette::ColorBlind);
    app[ch].set_legend_position(LegendPosition::InsideTopLeft);
    app[ch].right_axis_mut().visible = true;
    app[ch].right_axis_mut().units = "K".into();
    app[ch].bottom_axis_mut().logarithmic = true;
    app[ch].bottom_axis_mut().number_format = ccl_charts::scale::NumberFormat::Engineering;
    let s = app[ch].add_series(SeriesKind::Point, "Measured");
    {
        let s = app[ch].series_mut().get_mut(s).unwrap();
        s.set_xy(&[1.0, 10.0, 100.0], &[2.0, 4.0, 3.0]);
        s.data.set_yerr(&[(0.5, 0.5), (1.0, 2.0), (0.1, 0.1)]);
        s.y_axis = YAxisId::Right;
        s.marker = MarkerShape::Diamond;
    }
    let p = app[ch].panes_mut().add();
    p.title = "Residuals".into();
    p.weight = 0.4;
    let a = app[ch].annotations_mut().add();
    a.kind = AnnotationKind::VSpan;
    a.x1 = 5.0;
    a.x2 = 20.0;
    let text = ccl::rfm::write(&app, f);
    for needle in [
        "Palette = cpColorBlind",
        "LegendPosition = lpInsideTopLeft",
        "BottomAxis.Logarithmic = True",
        "BottomAxis.NumberFormat = nfEngineering",
        "YAxis = yaRight",
        "Marker = msDiamond",
        "YError = (",
        "'0.5'",
        "'1,2'",
        "Residuals",
        "Kind = akVSpan",
    ] {
        assert!(text.contains(needle), "{needle}: {text}");
    }
    let mut app2 = self::app();
    let r = ccl::rfm::load(&mut app2, &text).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let c2 = app2.find::<Chart>(r.root.unwrap(), "Sci").unwrap();
    let s2 = app2[c2].series().get(0).unwrap();
    assert_eq!(s2.data.yerr(), &[(0.5, 0.5), (1.0, 2.0), (0.1, 0.1)]);
    assert_eq!(s2.y_axis, YAxisId::Right);
    assert_eq!(app2[c2].panes().get(0).unwrap().weight, 0.4);
    assert_eq!(app2[c2].annotations().get(0).unwrap().x2, 20.0);
    assert!(app2[c2].bottom_axis().logarithmic);
}

#[test]
fn a_secondary_axis_and_two_panes_lay_out_side_by_side() {
    let mut app = app();
    let f = app.create_form::<Form>();
    let ch = app.create_control::<Chart>(Some(f.id()), f.id());
    app.control_mut(ch)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 600, 480);
    let a = app[ch].add_series(SeriesKind::Line, "Temperature");
    let b = app[ch].add_series(SeriesKind::Line, "Pressure");
    let c = app[ch].add_series(SeriesKind::Line, "Residual");
    for i in 0..50 {
        let x = i as f64;
        app[ch]
            .series_mut()
            .get_mut(a)
            .unwrap()
            .add_xy(x, 20.0 + x * 0.1);
        app[ch]
            .series_mut()
            .get_mut(b)
            .unwrap()
            .add_xy(x, 1000.0 + x * 2.0);
        app[ch]
            .series_mut()
            .get_mut(c)
            .unwrap()
            .add_xy(x, (x * 0.3).sin());
    }
    app[ch].series_mut().get_mut(b).unwrap().y_axis = YAxisId::Right;
    app[ch].series_mut().get_mut(c).unwrap().pane = 1;
    app[ch].panes_mut().add().title = "Residual".into();
    let lay = app[ch].layout_now(&app);
    assert_eq!(lay.panes.len(), 2);
    let (p0, p1) = (&lay.panes[0], &lay.panes[1]);
    assert!(
        p0.axis(AxisId::Right).is_some_and(|a| a.visible),
        "the right axis shows because a series uses it"
    );
    assert_eq!(p0.plot.left, p1.plot.left, "plots align");
    assert_eq!(p0.plot.right, p1.plot.right);
    assert!(p1.plot.top > p0.plot.bottom);
    // The panes share x: one range.
    let (t0, t1) = (
        p0.axis(AxisId::Bottom).unwrap().t,
        p1.axis(AxisId::Bottom).unwrap().t,
    );
    assert_eq!((t0.lo, t0.hi), (t1.lo, t1.hi));
    // The right axis covers its own series, not the left's.
    let right = p0.axis(AxisId::Right).unwrap().t;
    assert!(right.lo >= 900.0 && right.hi >= 1090.0, "{right:?}");
    let left = p0.axis(AxisId::Left).unwrap().t;
    assert!(left.hi < 100.0, "{left:?}");
    // Zooming the main pane's x zooms the sharing pane.
    app.with_taken_as::<Chart, _>(ch, |app, c| {
        c.set_axis_range(app, 0, AxisId::Bottom, 10.0, 20.0)
    });
    let lay = app[ch].layout_now(&app);
    let t1 = lay.panes[1].axis(AxisId::Bottom).unwrap().t;
    assert_eq!((t1.lo, t1.hi), (10.0, 20.0));
    // Painting mentions both titles.
    let o = ops(&app, ch, 600, 480);
    assert!(
        o.iter().any(|o| o.contains("\"Residual\""))
            && o.iter().any(|o| o.contains("\"Pressure\""))
    );
}

#[test]
fn hit_testing_finds_points_bars_and_bins() {
    let mut app = app();
    let f = app.create_form::<Form>();
    let ch = app.create_control::<Chart>(Some(f.id()), f.id());
    app.control_mut(ch)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 500, 400);
    let s = app[ch].add_series(SeriesKind::Point, "P");
    app[ch]
        .series_mut()
        .get_mut(s)
        .unwrap()
        .set_xy(&[1.0, 2.0, 3.0, 4.0], &[1.0, 4.0, 9.0, 16.0]);
    let h = app[ch].add_series(SeriesKind::Histogram, "H");
    app[ch].series_mut().get_mut(h).unwrap().pane = 0;
    app[ch].series_mut().get_mut(h).unwrap().active = false;
    let lay = app[ch].layout_now(&app);
    let pane = &lay.panes[0];
    let (px, py) = (pane.fx(AxisId::Bottom, 3.0), pane.fy(AxisId::Left, 9.0));
    let hit = app[ch]
        .pick(&lay, Point::new(px as i32 + 2, py as i32 - 1), 8.0)
        .unwrap();
    assert_eq!((hit.series, hit.index), (0, 2));
    assert!(
        app[ch]
            .pick(&lay, Point::new(px as i32 + 40, py as i32 + 40), 8.0)
            .is_none()
    );
    // The hint names the point.
    let t = app[ch].hint_text(&lay, hit);
    assert!(t.starts_with("P: 3, 9"), "{t}");
    // A histogram: the bin under the mouse.
    app[ch].series_mut().get_mut(h).unwrap().active = true;
    app[ch].series_mut().get_mut(s).unwrap().active = false;
    app[ch]
        .series_mut()
        .get_mut(h)
        .unwrap()
        .set_xy(&[0.0; 0], &[]);
    let hs = app[ch].series_mut().get_mut(h).unwrap();
    hs.set_xy(
        &(0..100).map(|i| i as f64).collect::<Vec<_>>(),
        &(0..100).map(|i| (i % 10) as f64).collect::<Vec<_>>(),
    );
    hs.bins = 10;
    let lay = app[ch].layout_now(&app);
    let pane = &lay.panes[0];
    let (e, hts) = app[ch].hist_of(app[ch].series().get(h).unwrap());
    assert_eq!(e.len(), 11);
    assert_eq!(hts.iter().sum::<f64>(), 100.0);
    let (mx, my) = (
        pane.fx(AxisId::Bottom, (e[3] + e[4]) / 2.0),
        pane.fy(AxisId::Left, hts[3] / 2.0),
    );
    let hit = app[ch]
        .pick(&lay, Point::new(mx as i32, my as i32), 4.0)
        .unwrap();
    assert_eq!((hit.series, hit.index), (1, 3));
}

#[test]
fn annotations_anchor_to_data_fractions_and_pixels() {
    let mut app = app();
    let f = app.create_form::<Form>();
    let ch = app.create_control::<Chart>(Some(f.id()), f.id());
    app.control_mut(ch)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 500, 400);
    let s = app[ch].add_series(SeriesKind::Line, "L");
    app[ch]
        .series_mut()
        .get_mut(s)
        .unwrap()
        .set_xy(&[0.0, 10.0], &[0.0, 100.0]);
    let lay = app[ch].layout_now(&app);
    let pane = &lay.panes[0];
    let plot = pane.plot;
    let mut a = ChartAnnotation {
        kind: AnnotationKind::Text,
        x1: 5.0,
        y1: 50.0,
        ..Default::default()
    };
    let (x, y, ..) = app[ch]
        .annotation_pixels(pane, &a, AxisId::Bottom, AxisId::Left)
        .unwrap();
    assert!(
        (x - pane.fx(AxisId::Bottom, 5.0)).abs() < 1e-9
            && (y - pane.fy(AxisId::Left, 50.0)).abs() < 1e-9
    );
    a.anchor = AnnotationAnchor::Fraction;
    a.x1 = 0.5;
    a.y1 = 0.25;
    let (x, y, ..) = app[ch]
        .annotation_pixels(pane, &a, AxisId::Bottom, AxisId::Left)
        .unwrap();
    assert_eq!(
        (x, y),
        (
            plot.left as f64 + plot.width() as f64 * 0.5,
            plot.top as f64 + plot.height() as f64 * 0.25
        )
    );
    a.anchor = AnnotationAnchor::Pixel;
    a.x1 = 10.0;
    a.y1 = 20.0;
    let (x, y, ..) = app[ch]
        .annotation_pixels(pane, &a, AxisId::Bottom, AxisId::Left)
        .unwrap();
    assert_eq!((x, y), (plot.left as f64 + 10.0, plot.top as f64 + 20.0));
    // A data-anchored annotation moves with a zoom.
    let before = pane.fx(AxisId::Bottom, 5.0);
    app.with_taken_as::<Chart, _>(ch, |app, c| {
        c.set_axis_range(app, 0, AxisId::Bottom, 0.0, 5.0)
    });
    let lay2 = app[ch].layout_now(&app);
    assert!(lay2.panes[0].fx(AxisId::Bottom, 5.0) > before);
    // The text shows up in the painted output.
    let t = app[ch].annotations_mut().add();
    t.kind = AnnotationKind::Text;
    t.text = "Peak".into();
    t.x1 = 2.0;
    t.y1 = 60.0;
    let o = ops(&app, ch, 500, 400);
    assert!(o.iter().any(|o| o.contains("\"Peak\"")), "{o:?}");
}

#[test]
fn the_keyboard_moves_a_cursor_point_by_point_and_zooms() {
    let mut app = app();
    let f = app.create_form::<Form>();
    let ch = app.create_control::<Chart>(Some(f.id()), f.id());
    app.control_mut(ch)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 500, 400);
    let a = app[ch].add_series(SeriesKind::Line, "A");
    let b = app[ch].add_series(SeriesKind::Line, "B");
    for i in 0..20 {
        app[ch]
            .series_mut()
            .get_mut(a)
            .unwrap()
            .add_xy(i as f64, i as f64);
        app[ch]
            .series_mut()
            .get_mut(b)
            .unwrap()
            .add_xy(i as f64, 20.0 - i as f64);
    }
    let moved = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let m2 = moved.clone();
    app[ch]
        .on_cursor_moved
        .set(move |_, _, a: &mut ChartPointArgs| m2.borrow_mut().push((a.series, a.index)));
    let key = |app: &mut App, k: VirtualKey, shift: ShiftState| {
        app.with_taken_as::<Chart, _>(ch, |app, c| {
            c.key_down(
                app,
                &mut KeyArgs {
                    key: Some(k),
                    shift,
                },
            )
        });
    };
    let none = ShiftState::empty();
    key(&mut app, VirtualKey::RIGHT, none);
    key(&mut app, VirtualKey::RIGHT, none);
    key(&mut app, VirtualKey::LEFT, none);
    assert_eq!(moved.borrow().as_slice(), &[(0, 1), (0, 2), (0, 1)]);
    key(&mut app, VirtualKey::DOWN, none);
    assert_eq!(
        moved.borrow().last(),
        Some(&(1, 1)),
        "the other series at the same x"
    );
    assert!(
        app[ch]
            .cursor_readout()
            .unwrap()
            .starts_with("B, point 2 of 20: 1, 19"),
        "{:?}",
        app[ch].cursor_readout()
    );
    key(
        &mut app,
        VirtualKey::RIGHT,
        ShiftState::of(&[ShiftKey::Shift]),
    );
    assert_eq!(moved.borrow().last(), Some(&(1, 11)));
    // + zooms in, Home resets, Backspace steps back.
    let full = app[ch].extent();
    key(&mut app, VirtualKey::OEM_PLUS, none);
    let z = app[ch].extent();
    assert!(z.x.1 - z.x.0 < full.x.1 - full.x.0);
    key(&mut app, VirtualKey::OEM_MINUS, none);
    key(&mut app, VirtualKey::HOME, none);
    assert!(!app[ch].is_zoomed());
    key(&mut app, VirtualKey::OEM_PLUS, none);
    key(&mut app, VirtualKey::BACK, none);
    assert!(!app[ch].is_zoomed(), "back undoes the zoom");
    // The accessibility description names the series and the cursor.
    assert!(
        app[ch].summary().contains("A (line, 20 points"),
        "{}",
        app[ch].summary()
    );
}

#[test]
fn data_cursors_measure_and_the_rubber_band_selects() {
    let mut app = app();
    let f = app.create_form::<Form>();
    let ts = app.create_named::<ChartToolset>(Some(f.id()), "Tools");
    *app[ts].tools_mut() = ChartToolset::scientific().tools().clone();
    let ch = app.create_control::<Chart>(Some(f.id()), f.id());
    app.control_mut(ch)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 500, 400);
    app[ch].set_toolset(Some(ts.id()));
    let s = app[ch].add_series(SeriesKind::Point, "P");
    let xs: Vec<f64> = (0..10).map(|i| i as f64).collect();
    app[ch]
        .series_mut()
        .get_mut(s)
        .unwrap()
        .set_xy(&xs, &xs.iter().map(|v| v * 2.0).collect::<Vec<_>>());
    let lay = app[ch].layout_now(&app);
    let pane = lay.panes[0].clone();
    let at = |x: f64, y: f64| {
        Point::new(
            pane.fx(AxisId::Bottom, x) as i32,
            pane.fy(AxisId::Left, y) as i32,
        )
    };
    let ctrl = ShiftState::of(&[ShiftKey::Ctrl]);
    let (a, b) = (at(2.0, 4.0), at(7.0, 14.0));
    mouse(&mut app, ch, 0, MouseButton::Left, ctrl, a.x, a.y);
    mouse(&mut app, ch, 0, MouseButton::Left, ctrl, b.x, b.y);
    assert_eq!(app[ch].cursors(), [Some((0, 2)), Some((0, 7))]);
    let o = ops(&app, ch, 500, 400);
    assert!(
        o.iter()
            .any(|o| o.contains("\u{394}x = 5") && o.contains("slope 2")),
        "{o:?}"
    );
    // Shift + drag selects.
    let got = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let g2 = got.clone();
    app[ch]
        .on_selection_changed
        .set(move |_, _, a: &mut ChartSelectionArgs| g2.set(a.count));
    let sh = ShiftState::of(&[ShiftKey::Shift]);
    let (p, q) = (at(0.5, 0.5), at(4.5, 100.0));
    mouse(&mut app, ch, 0, MouseButton::Left, sh, p.x, p.y);
    mouse(&mut app, ch, 1, MouseButton::Left, sh, q.x, q.y);
    mouse(&mut app, ch, 2, MouseButton::Left, sh, q.x, q.y);
    assert_eq!(got.get(), 4, "points 1 to 4");
    assert_eq!(app[ch].selection().len(), 4);
}

#[test]
fn the_legend_click_hides_a_series_and_the_wheel_zooms_around_the_mouse() {
    let mut app = app();
    let f = app.create_form::<Form>();
    let ts = app.create_named::<ChartToolset>(Some(f.id()), "Tools");
    *app[ts].tools_mut() = ChartToolset::scientific().tools().clone();
    let ch = app.create_control::<Chart>(Some(f.id()), f.id());
    app.control_mut(ch)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 500, 400);
    app[ch].set_toolset(Some(ts.id()));
    for n in ["One", "Two"] {
        let s = app[ch].add_series(SeriesKind::Line, n);
        app[ch]
            .series_mut()
            .get_mut(s)
            .unwrap()
            .set_xy(&[0.0, 1.0, 2.0], &[0.0, 1.0, 0.5]);
    }
    let lay = app[ch].layout_now(&app);
    let e = lay.legend.as_ref().unwrap().entries[1].rect;
    mouse(
        &mut app,
        ch,
        0,
        MouseButton::Left,
        ShiftState::empty(),
        e.left + 3,
        e.top + 3,
    );
    assert!(!app[ch].series().get(1).unwrap().active);
    assert!(app[ch].series().get(0).unwrap().active);
    // The wheel keeps the value under the pointer in place.
    let lay = app[ch].layout_now(&app);
    let pane = &lay.panes[0];
    let p = Point::new(
        pane.plot.left + pane.plot.width() / 4,
        pane.plot.top + pane.plot.height() / 2,
    );
    let v0 = pane.vx(AxisId::Bottom, p.x as f64);
    mouse(
        &mut app,
        ch,
        1,
        MouseButton::Left,
        ShiftState::empty(),
        p.x,
        p.y,
    );
    app.with_taken_as::<Chart, _>(ch, |app, c| {
        c.mouse_wheel(
            app,
            &mut MouseWheelArgs {
                shift: ShiftState::empty(),
                delta: 120,
                pos: p,
                handled: false,
            },
        )
    });
    let lay = app[ch].layout_now(&app);
    let v1 = lay.panes[0].vx(AxisId::Bottom, p.x as f64);
    assert!((v0 - v1).abs() < 1e-9, "{v0} {v1}");
    assert!(app[ch].is_zoomed());
    // On an axis strip only that axis zooms.
    app.with_taken_as::<Chart, _>(ch, |app, c| c.zoom_full(app));
    let strip = lay.panes[0].axis(AxisId::Left).unwrap().strip;
    let q = Point::new(
        strip.left + strip.width() / 2,
        strip.top + strip.height() / 2,
    );
    mouse(
        &mut app,
        ch,
        1,
        MouseButton::Left,
        ShiftState::empty(),
        q.x,
        q.y,
    );
    let full = app[ch].extent();
    app.with_taken_as::<Chart, _>(ch, |app, c| {
        c.mouse_wheel(
            app,
            &mut MouseWheelArgs {
                shift: ShiftState::empty(),
                delta: 120,
                pos: q,
                handled: false,
            },
        )
    });
    let z = app[ch].extent();
    assert_eq!(z.x, full.x, "x untouched");
    assert!(z.y.1 - z.y.0 < full.y.1 - full.y.0);
}

#[test]
fn pixels_are_where_the_scale_says() {
    use ccl::bitmap::Bitmap;
    let mut app = app();
    let ch = app.create::<Chart>(None);
    app[ch].ctl_mut().set_bounds(0, 0, 400, 300);
    app[ch].set_legend(false);
    app[ch].set_theme(ChartTheme::Light);
    let s = app[ch].add_series(SeriesKind::Point, "P");
    {
        let s = app[ch].series_mut().get_mut(s).unwrap();
        s.set_xy(&[2.0, 8.0], &[2.0, 8.0]);
        s.marker = MarkerShape::Square;
        s.marker_size = 11.0;
        s.color = Color::Rgb(200, 0, 0);
    }
    let mut bm = Bitmap::filled(400, 300, Color::WHITE);
    let lay;
    {
        let mut c = bm.canvas();
        lay = app[ch].render(
            &mut c,
            400,
            300,
            ccl_charts::layout::Metrics { s: 1.0, fs: 1.0 },
            &Font::default(),
            Color::WHITE,
            false,
        );
    }
    let pane = &lay.panes[0];
    for (x, y) in [(2.0, 2.0), (8.0, 8.0)] {
        let (px, py) = (
            pane.fx(AxisId::Bottom, x).round() as i32,
            pane.fy(AxisId::Left, y).round() as i32,
        );
        let got = bm.image.pixel(px, py);
        assert_eq!(
            got & 0xFFFFFF,
            0xC80000,
            "the marker at ({x}, {y}) is {px},{py}: {got:08x}"
        );
    }
    // Between the two points: background.
    let mid = bm.image.pixel(
        pane.fx(AxisId::Bottom, 5.0).round() as i32,
        pane.fy(AxisId::Left, 3.0).round() as i32,
    );
    assert_eq!(mid & 0xFFFFFF, 0xFFFFFF);
    // The same chart at 2x is twice as big and as crisp: the marker is still centered.
    let img = app[ch].render_image(0, 0, 192, &Font::default());
    assert_eq!((img.width, img.height), (800, 600));
    assert_eq!(
        img.pixel(
            pane.fx(AxisId::Bottom, 8.0).round() as i32 * 2,
            pane.fy(AxisId::Left, 8.0).round() as i32 * 2
        ) & 0xFFFFFF,
        0xC80000
    );
    // A PNG can be written.
    let png = app[ch].png_bytes(0, 0, 96);
    assert_eq!(&png[1..4], b"PNG");
}

#[test]
fn the_dark_theme_and_palettes_change_the_colours() {
    use ccl::bitmap::Bitmap;
    let mut app = app();
    let ch = app.create::<Chart>(None);
    app[ch].ctl_mut().set_bounds(0, 0, 200, 120);
    app[ch].set_legend(false);
    let s = app[ch].add_series(SeriesKind::Bar, "B");
    app[ch]
        .series_mut()
        .get_mut(s)
        .unwrap()
        .set_xy(&[0.0, 1.0], &[5.0, 8.0]);
    let render = |app: &App| {
        let mut bm = Bitmap::filled(200, 120, Color::WHITE);
        let mut c = bm.canvas();
        let lay = app[ch].render(
            &mut c,
            200,
            120,
            ccl_charts::layout::Metrics { s: 1.0, fs: 1.0 },
            &Font::default(),
            Color::WHITE,
            false,
        );
        let pane = lay.panes[0].clone();
        drop(c);
        (
            bm.image.pixel(2, 2) & 0xFFFFFF,
            bm.image.pixel(
                pane.fx(AxisId::Bottom, 1.0).round() as i32,
                pane.fy(AxisId::Left, 2.0).round() as i32,
            ) & 0xFFFFFF,
        )
    };
    let (bg, bar) = render(&app);
    assert_eq!((bg, bar), (0xFFFFFF, 0x1F77B4), "light, default palette");
    app[ch].set_theme(ChartTheme::Dark);
    app[ch].set_palette(ChartPalette::ColorBlind);
    let (bg, bar) = render(&app);
    assert_eq!(bg, 0x1E1E22, "dark background");
    assert_eq!(bar, 0x0072B2, "Okabe-Ito blue");
}

#[test]
fn parallel_decimation_keeps_what_the_serial_one_does() {
    let n = 1_500_000;
    let x: Vec<f64> = (0..n).map(|i| i as f64 / 1500.0).collect();
    let mut y: Vec<f64> = x.iter().map(|v| (v * 0.7).sin()).collect();
    y[777_777] = 9.0;
    y[1_222_222] = -9.0;
    y[400_000] = f64::NAN;
    let px = |v: f64| v * 0.9;
    let par = ccl_charts::chart::parallel_decimate(&x, &y, &px);
    let ser = ccl_charts::numeric::minmax_decimate(&x, &y, &px);
    let flat = |r: &Vec<Vec<(f64, f64)>>| {
        r.iter()
            .flatten()
            .map(|p| p.1)
            .fold((f64::MAX, f64::MIN), |a, v| (a.0.min(v), a.1.max(v)))
    };
    assert_eq!(flat(&par), flat(&ser));
    assert_eq!(flat(&par), (-9.0, 9.0));
    assert_eq!(
        par.len(),
        2,
        "one gap at the NaN, none at the seams: {}",
        par.len()
    );
    assert!(par.iter().all(|r| r.windows(2).all(|w| w[0].0 <= w[1].0)));
}

#[test]
fn a_chart_prints_to_pdf_and_saves_svg() {
    let mut app = app();
    let ch = app.create::<Chart>(None);
    app[ch].ctl_mut().set_bounds(0, 0, 300, 200);
    app[ch].set_title("Sales");
    let s = app[ch].add_series(SeriesKind::Bar, "Sales");
    for (l, v) in [("Q1", 4.0), ("Q2", 7.0), ("Q3", 5.0)] {
        app[ch].series_mut().get_mut(s).unwrap().add(v, l);
    }
    let dir = std::env::temp_dir().join(format!("ccl-charts-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let pdf = dir.join("chart.pdf");
    app[ch].save_pdf(&pdf).unwrap();
    let text = String::from_utf8_lossy(&std::fs::read(&pdf).unwrap()).into_owned();
    assert!(
        text.contains("(Q2) Tj"),
        "{}",
        &text[..text.len().min(1500)]
    );
    let svg = app[ch].svg(app.metrics(), 0, 0);
    assert!(
        svg.starts_with("<?xml")
            && svg.contains("<svg")
            && svg.contains(">Q2</text>")
            && svg.contains(">Sales</text>")
            && svg.contains("<rect"),
        "{svg}"
    );
    assert!(svg.contains("clip-path"), "clipped to the plot");
    let file = dir.join("c.svg");
    app[ch].save_svg(&app, &file).unwrap();
    assert!(std::fs::metadata(&file).unwrap().len() > 500);
    let png = dir.join("c.png");
    app[ch].save_png(&png, 300).unwrap();
    assert!(std::fs::metadata(&png).unwrap().len() > 100);
    // The image goes to the clipboard with its data as text.
    app.with_taken_as::<Chart, _>(ch, |app, c| c.copy_image_to_clipboard(app));
    assert!(app.clipboard_data("image/png").is_some());
    assert!(app.clipboard_text().contains("Q2"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_chart_is_printed_as_painted_scaled_into_the_page() {
    use ccl::printdoc;
    let mut app = app();
    let f = app.create_form::<Form>();
    let ch = app.create_control::<Chart>(Some(f.id()), f.id());
    app[ch].ctl_mut().set_bounds(0, 0, 400, 300);
    app[ch].set_title("Sales");
    app.show_form(f);
    app.pump(1);
    let layout = printdoc::PrintLayout::default();
    let pages = printdoc::control_pages(&app, ch.id(), &layout);
    assert_eq!(pages.len(), 1);
    assert!(
        pages[0]
            .items
            .iter()
            .any(|it| matches!(it, ccl::printers::PageItem::Text(_, t, _, _) if t == "Sales"))
    );
}

#[test]
fn live_data_scrolls_a_window_and_a_ring_keeps_the_newest() {
    let mut app = app();
    let ch = app.create::<Chart>(None);
    app[ch].ctl_mut().set_bounds(0, 0, 400, 300);
    app[ch].set_live_window(10.0);
    let s = app[ch].add_series(SeriesKind::Line, "Live");
    {
        let s = app[ch].series_mut().get_mut(s).unwrap();
        s.ring_size = 50;
        s.apply_ring();
    }
    for i in 0..1000 {
        app[ch].append_point(0, i as f64 * 0.1, (i as f64 * 0.1).sin());
    }
    assert_eq!(app[ch].series().get(0).unwrap().data.len(), 50);
    let e = app[ch].extent();
    assert!(
        (e.x.1 - 99.9).abs() < 1e-9 && (e.x.1 - e.x.0 - 10.0).abs() < 1e-9,
        "{e:?}"
    );
}

#[cfg(feature = "db")]
#[test]
fn a_series_reads_its_fields_from_a_dataset() {
    let dir = std::env::temp_dir().join(format!("ccl-charts-db-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("m.tsv");
    std::fs::write(
        &file,
        "t\tv\te\n0\t0\t0.5\n1\t1\t0.5\n2\t4\t0.5\n3\t9\t0.5\n4\t16\t0.5\n",
    )
    .unwrap();
    let rfm = format!(
        "object Form1: Form
  object Data: CSVDataSet
    FileName = '{}'
    Separator = sepTab
    Active = True
  end
  object Source: DataSource
    DataSet = Data
  end
  object Chart1: Chart
    DataSource = Source
    Series = <
      item
        Title = 'From data'
        Kind = skPoint
        XField = 't'
        YField = 'V'
        YErrorField = 'e'
      end
    >
  end
end
",
        file.display()
    );
    let mut app = app();
    let f = app.create_form::<Form>();
    ccl::rfm::load_into(&mut app, f, &rfm).unwrap();
    app.show_form(f);
    app.idle();
    app.idle();
    let ch = app.find::<Chart>(f.id(), "Chart1").unwrap();
    let s = app[ch].series().get(0).unwrap();
    assert_eq!(s.data.len(), 5);
    assert_eq!(s.data.y(), &[0.0, 1.0, 4.0, 9.0, 16.0]);
    assert_eq!(s.data.x(), &[0.0, 1.0, 2.0, 3.0, 4.0]);
    assert_eq!(s.data.yerr()[0], (0.5, 0.5));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "bench"]
fn bench_a_million_points_draw_and_pan() {
    use ccl::bitmap::Bitmap;
    use std::time::Instant;
    let n = 1_000_000;
    let mut app = app();
    let ch = app.create::<Chart>(None);
    app[ch].ctl_mut().set_bounds(0, 0, 1000, 600);
    let line = app[ch].add_series(SeriesKind::Line, "signal");
    let sc = app[ch].add_series(SeriesKind::Point, "scatter");
    let xs: Vec<f64> = (0..n).map(|i| i as f64 * 1e-3).collect();
    let ys: Vec<f64> = xs
        .iter()
        .map(|x| (x * 0.05).sin() + 0.3 * (x * 3.1).sin() + 0.05 * ((x * 977.0).sin()))
        .collect();
    app[ch].series_mut().get_mut(line).unwrap().set_xy(&xs, &ys);
    app[ch].series_mut().get_mut(sc).unwrap().set_xy(
        &xs,
        &ys.iter()
            .map(|v| v * 0.5 + (xs[3] * 0.0))
            .collect::<Vec<_>>(),
    );
    app[ch].series_mut().get_mut(sc).unwrap().active = false;
    let frame = |app: &App| {
        let mut bm = Bitmap::filled(1000, 600, Color::WHITE);
        let mut c = bm.canvas();
        let t = Instant::now();
        app[ch].render(
            &mut c,
            1000,
            600,
            ccl_charts::layout::Metrics { s: 1.0, fs: 1.0 },
            &Font::default(),
            Color::WHITE,
            false,
        );
        t.elapsed()
    };
    let record = |app: &App| {
        let mut c = RecordingCanvas::new();
        c.metrics = None;
        let t = Instant::now();
        app[ch].render(
            &mut c,
            1000,
            600,
            ccl_charts::layout::Metrics { s: 1.0, fs: 1.0 },
            &Font::default(),
            Color::WHITE,
            false,
        );
        (t.elapsed(), c.ops.len())
    };
    let (d0, n0) = record(&app);
    let (d1, n1) = record(&app);
    println!(
        "line, 1M points, drawing commands only (no rasterizer): first {d0:?} ({n0} commands), cached {d1:?} ({n1})"
    );
    let first = frame(&app);
    let again = frame(&app);
    println!("line, 1M points: first frame {first:?} (decimates), cached {again:?}");
    let mut worst = std::time::Duration::ZERO;
    let mut total = std::time::Duration::ZERO;
    for k in 0..20 {
        let a = 100.0 + k as f64 * 20.0;
        app.with_taken_as::<Chart, _>(ch, |app, c| {
            c.set_axis_range(app, 0, AxisId::Bottom, a, a + 300.0)
        });
        let d = frame(&app);
        worst = worst.max(d);
        total += d;
    }
    println!(
        "line, 1M points: 20 pan frames, mean {:?}, worst {worst:?}",
        total / 20
    );
    app[ch].series_mut().get_mut(line).unwrap().active = false;
    app[ch].series_mut().get_mut(sc).unwrap().active = true;
    app.with_taken_as::<Chart, _>(ch, |app, c| c.zoom_full(app));
    let first = frame(&app);
    println!("scatter, 1M points (thinned to the pixel grid): full view {first:?}");
    let mut total = std::time::Duration::ZERO;
    for k in 0..10 {
        let a = 100.0 + k as f64 * 50.0;
        app.with_taken_as::<Chart, _>(ch, |app, c| {
            c.set_axis_range(app, 0, AxisId::Bottom, a, a + 400.0)
        });
        total += frame(&app);
    }
    println!(
        "scatter, 1M points: 10 zoomed pan frames, mean {:?}",
        total / 10
    );
}

/// What the IDE does through the design library: properties travel as `.rfm` text.
#[test]
fn collections_travel_as_text_through_the_package_interface() {
    let mut app = app();
    let ch = app.create::<Chart>(None);
    let items = vec![vec![
        ("Title".to_string(), Value::Str("S1".into())),
        ("Kind".to_string(), Value::Ident("skPoint".into())),
        (
            "Values".to_string(),
            Value::List(vec!["1=2".into(), "2=3".into()]),
        ),
        (
            "YError".to_string(),
            Value::List(vec!["0.5".into(), "0.6".into()]),
        ),
    ]];
    let text = ccl::rfm::value_text(&Value::Items(items));
    let v = ccl::rfm::parse_value(&text).unwrap_or_else(|e| panic!("{e}: {text}"));
    let dbg = format!("{v:?}");
    app.get_dyn_mut(ch.id())
        .unwrap()
        .set_path("Series", v)
        .unwrap();
    assert_eq!(app[ch].series().len(), 1, "text {text:?} parsed as {dbg}");
    let back = app
        .get_dyn(ch.id())
        .unwrap()
        .get_path("Series")
        .map(|v| ccl::rfm::value_text(&v))
        .unwrap();
    assert!(
        back.contains("S1") && back.contains("skPoint") && back.contains("YError"),
        "{back}"
    );
    // And one property of one item.
    let v = ccl::rfm::parse_value("('1=5' '2=6')").unwrap();
    app.get_dyn_mut(ch.id())
        .unwrap()
        .set_path("Series[0].Values", v)
        .unwrap();
    assert_eq!(
        app[ch].series().get(0).unwrap().values(),
        vec!["1=5", "2=6"]
    );
}

#[test]
fn lttb_decimation_draws_fewer_points_and_the_crosshair_snaps() {
    let mut app = app();
    let ch = app.create::<Chart>(None);
    app[ch].ctl_mut().set_bounds(0, 0, 400, 300);
    app[ch].set_legend(false);
    let s = app[ch].add_series(SeriesKind::Line, "L");
    let x: Vec<f64> = (0..50_000).map(|i| i as f64).collect();
    let y: Vec<f64> = x.iter().map(|v| (v / 700.0).sin()).collect();
    app[ch].series_mut().get_mut(s).unwrap().set_xy(&x, &y);
    let count = |app: &App| {
        ops(app, ch, 400, 300)
            .iter()
            .filter(|o| o.starts_with("path"))
            .map(|o| o.matches(',').count())
            .max()
            .unwrap_or(0)
    };
    let full = {
        app[ch].series_mut().get_mut(s).unwrap().decimation = Decimation::None;
        count(&app)
    };
    app[ch].series_mut().get_mut(s).unwrap().decimation = Decimation::Lttb;
    let lttb = count(&app);
    app[ch].series_mut().get_mut(s).unwrap().decimation = Decimation::MinMax;
    let mm = count(&app);
    assert!(
        lttb * 5 < full && mm * 5 < full,
        "{full} points undecimated, {lttb} by LTTB, {mm} by min/max"
    );
}

#[test]
fn a_fit_line_carries_its_equation_and_r_squared() {
    let mut app = app();
    let ch = app.create::<Chart>(None);
    let s = app[ch].add_series(SeriesKind::Point, "data");
    let x: Vec<f64> = (1..=20).map(|i| i as f64).collect();
    app[ch]
        .series_mut()
        .get_mut(s)
        .unwrap()
        .set_xy(&x, &x.iter().map(|v| 2.0 * v - 3.0).collect::<Vec<_>>());
    let (i, (a, b, r2)) = app[ch].add_linear_fit(s).unwrap();
    assert!((a + 3.0).abs() < 1e-9 && (b - 2.0).abs() < 1e-9 && (r2 - 1.0).abs() < 1e-9);
    let t = app[ch].series().get(i).unwrap().title.clone();
    assert!(
        t.starts_with("y = 2 x - 3") && t.contains("R\u{b2} = 1.0000"),
        "{t}"
    );
    // A power law is a straight line on log-log axes.
    let p = app[ch].add_series(SeriesKind::Point, "decay");
    app[ch].series_mut().get_mut(p).unwrap().set_xy(
        &x,
        &x.iter().map(|v| 5.0 * v.powf(-1.5)).collect::<Vec<_>>(),
    );
    let (_, (amp, k, r2)) = app[ch].add_power_fit(p).unwrap();
    assert!((amp - 5.0).abs() < 1e-9 && (k + 1.5).abs() < 1e-9 && r2 > 0.999999);
}
