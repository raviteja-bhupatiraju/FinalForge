//! The modern and dashboard controls on cells (skin_dash.rs), each behind its feature.

use super::cell::*;
use super::tests::*;
use super::*;

#[cfg(feature = "kpi-card")]
#[test]
fn a_kpi_card_is_a_card_with_a_colored_change() {
    use crate::reflect::Value;
    let mut r = rig(100, 30, false);
    make(
        &mut r,
        "KpiCard",
        Rect::bounds(480, 24, 240, 144),
        &[
            ("Title", Value::Str("Revenue".into())),
            ("Value", Value::Float(1284500.0)),
            ("Delta", Value::Float(0.084)),
            ("DeltaCaption", Value::Str("vs last month".into())),
        ],
    );
    r.app.pump(3);
    let s = r.h.screen();
    assert!(
        s.contains('╭') && s.contains('╯'),
        "a rounded outline:\n{s}"
    );
    assert!(
        s.contains("Revenue")
            && s.contains("1,284,500")
            && s.contains("+8.4%")
            && s.contains("vs last month"),
        "the title, the value and the change:\n{s}"
    );
    let (c, row) = r.h.find("▲").expect("an arrow for a rise");
    let arrow = r.h.cell(c, row).unwrap();
    assert!(
        arrow.fg.1 > arrow.fg.0 && arrow.fg.1 > arrow.fg.2,
        "a rise is green: {:?}",
        arrow.fg
    );
    let (c, row) = r.h.find("1,284,500").unwrap();
    assert!(
        r.h.cell(c, row).unwrap().attrs & super::cell::attr::BOLD != 0,
        "the value is bold"
    );
}

#[cfg(feature = "kpi-card")]
#[test]
fn a_cost_that_rises_is_red() {
    use crate::reflect::Value;
    let mut r = rig(100, 30, false);
    make(
        &mut r,
        "KpiCard",
        Rect::bounds(480, 24, 240, 144),
        &[
            ("Title", Value::Str("Errors".into())),
            ("Value", Value::Float(37.0)),
            ("Delta", Value::Float(0.2)),
            ("HigherIsBetter", Value::Bool(false)),
        ],
    );
    r.app.pump(3);
    let (c, row) = r.h.find("▲").unwrap();
    let arrow = r.h.cell(c, row).unwrap();
    assert!(
        arrow.fg.0 > arrow.fg.1 && arrow.fg.0 > arrow.fg.2,
        "a bad rise is red: {:?}",
        arrow.fg
    );
}

#[cfg(feature = "gauge")]
#[test]
fn a_linear_gauge_is_a_slim_bar_with_its_value() {
    use crate::reflect::Value;
    let mut r = rig(100, 30, false);
    make(
        &mut r,
        "LinearGauge",
        Rect::bounds(480, 24, 240, 72),
        &[
            ("Value", Value::Float(65.0)),
            ("Title", Value::Str("Disk".into())),
        ],
    );
    // The value is animated: pump until it shows, at most for 2 s.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while !r.h.screen().contains("65") && std::time::Instant::now() < deadline {
        r.app.pump(1);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let s = r.h.screen();
    assert!(
        s.contains("Disk") && s.contains("65"),
        "the title and the value:\n{s}"
    );
    assert!(
        s.contains('━') && s.contains('─'),
        "a filled and an empty stretch:\n{s}"
    );
}

#[cfg(feature = "heatmap")]
#[test]
fn a_heat_map_colors_its_cells_by_value() {
    let mut r = rig(100, 30, false);
    let id = make(&mut r, "HeatMap", Rect::bounds(480, 24, 320, 168), &[]);
    {
        let h = r
            .app
            .get_mut::<crate::dashboard::heatmap::HeatMap>(id)
            .unwrap();
        h.set_row_labels(["Mon", "Tue"]);
        h.set_column_labels(["A", "B", "C"]);
        h.set_values(vec![vec![0.0, 50.0, 100.0], vec![100.0, 50.0, 0.0]]);
    }
    r.app.pump(3);
    let s = r.h.screen();
    assert!(s.contains("Mon") && s.contains("Tue"), "row labels:\n{s}");
    let colors = backgrounds(&r, (60, 1, 100, 10));
    assert!(
        colors.len() >= 4,
        "cells of three values and the form: {} backgrounds",
        colors.len()
    );
    // The first row is 0, 50, 100: the lowest and the highest value have colors of their own.
    let (ca, ra) = r.h.find("A").unwrap();
    let (cc, _) = r.h.find("C").unwrap();
    let bg = |c: usize, row: usize| r.h.cell(c, row).unwrap().bg;
    assert_ne!(
        bg(ca, ra + 1),
        bg(cc, ra + 1),
        "0 and 100 differ:\n{}",
        r.h.color_map()
    );
}

#[cfg(feature = "gantt")]
#[test]
fn a_gantt_chart_draws_bars_in_the_series_color() {
    use crate::datetime::Date;
    let mut r = rig(110, 30, false);
    let id = make(&mut r, "Gantt", Rect::bounds(16, 24, 800, 240), &[]);
    {
        let g = r.app.get_mut::<crate::dashboard::gantt::Gantt>(id).unwrap();
        let t = g.today();
        let mut design = crate::dashboard::gantt::GanttTask::new("Design", t, t.add_days(9));
        design.progress = 100;
        g.add_task(design);
        let mut done =
            crate::dashboard::gantt::GanttTask::new("Build", t.add_days(5), t.add_days(20));
        done.progress = 50;
        g.add_task(done);
        let _ = Date::today();
    }
    r.app.pump(3);
    let s = r.h.screen();
    assert!(
        s.contains("Design") && s.contains("Build") && s.contains("50%"),
        "task names and their share:\n{s}"
    );
    let series = super::canvas::rgb_of(crate::dashboard::data_color(0));
    let (c, row) = r.h.find("Design").unwrap();
    // The names column is on the left; a bar of the series color is on the same row to the right.
    let bar = (c + 10..110).find(|col| r.h.cell(*col, row).is_some_and(|x| x.bg == series));
    assert!(bar.is_some(), "a bar in {series:?} on the task's row:\n{s}");
}

#[cfg(feature = "flame-graph")]
#[test]
fn a_flame_graph_stacks_frames_from_the_bottom() {
    use crate::dashboard::flamegraph::FlameFrame;
    let mut r = rig(100, 30, false);
    let id = make(&mut r, "FlameGraph", Rect::bounds(16, 24, 640, 192), &[]);
    r.app
        .get_mut::<crate::dashboard::flamegraph::FlameGraph>(id)
        .unwrap()
        .set_root(Some(FlameFrame::with_total(
            "main",
            100.0,
            vec![
                FlameFrame::new("parse", 40.0),
                FlameFrame::new("eval", 60.0),
            ],
        )));
    r.app.pump(3);
    let (_, main_row) = r.h.find("main").expect("the root frame");
    let (_, parse_row) = r.h.find("parse").expect("a callee");
    assert!(
        parse_row < main_row,
        "the callees are above the root of a flame"
    );
}

#[cfg(feature = "rating")]
#[test]
fn a_rating_is_stars() {
    use crate::reflect::Value;
    let mut r = rig(100, 30, false);
    make(
        &mut r,
        "Rating",
        Rect::bounds(480, 24, 128, 24),
        &[("Value", Value::Float(3.0))],
    );
    r.app.pump(3);
    let s = r.h.screen();
    assert_eq!(s.matches('★').count(), 3, "three lit stars:\n{s}");
    assert_eq!(s.matches('☆').count(), 2, "two empty ones:\n{s}");
}

#[cfg(feature = "stepper")]
#[test]
fn a_stepper_marks_done_current_and_upcoming_steps() {
    let mut r = rig(100, 30, false);
    let id = make(&mut r, "Stepper", Rect::bounds(320, 24, 400, 72), &[]);
    {
        let st = r.app.get_mut::<crate::stepper::Stepper>(id).unwrap();
        for c in ["Cart", "Address", "Payment"] {
            st.add_step(c, "");
        }
        st.set_current_step(1);
    }
    r.app.pump(3);
    let s = r.h.screen();
    assert!(
        s.contains('✓') && s.contains("Cart") && s.contains("Address") && s.contains("Payment"),
        "a check for the step done:\n{s}"
    );
    let (c, row) = r.h.find("2").expect("the current step's number");
    let acc = r.h.cell(c, row).unwrap().bg;
    assert_eq!(acc, Rgb(0, 120, 215), "the current step is the accent");
    let (c, row) = r.h.find("3").expect("the upcoming step's number");
    assert_ne!(
        r.h.cell(c, row).unwrap().bg,
        acc,
        "an upcoming step is quiet"
    );
}

#[cfg(feature = "breadcrumb")]
#[test]
fn a_breadcrumb_has_chevrons_and_a_bold_last_part() {
    let mut r = rig(100, 30, false);
    let id = make(&mut r, "Breadcrumb", Rect::bounds(320, 24, 400, 24), &[]);
    r.app
        .get_mut::<crate::breadcrumb::Breadcrumb>(id)
        .unwrap()
        .set_path("Home/Docs/Report");
    r.app.pump(3);
    let s = r.h.screen();
    assert!(s.contains('›') && !s.contains("Home >"), "chevrons:\n{s}");
    let (c, row) = r.h.find("Report").unwrap();
    assert!(
        r.h.cell(c, row).unwrap().attrs & super::cell::attr::BOLD != 0,
        "the current part is bold"
    );
}

#[cfg(feature = "avatar")]
#[test]
fn avatars_are_pills_with_initials_in_their_own_color() {
    use crate::reflect::Value;
    let mut r = rig(100, 30, false);
    make(
        &mut r,
        "Avatar",
        Rect::bounds(320, 24, 40, 24),
        &[("Caption", Value::Str("Ada Lovelace".into()))],
    );
    r.app.pump(3);
    let (c, row) = r.h.find("AL").expect("the initials");
    let cell = r.h.cell(c, row).unwrap();
    assert_eq!(
        cell.bg,
        super::canvas::rgb_of(crate::avatar::avatar_color("Ada Lovelace")),
        "the color comes from the name"
    );
    assert!(r.h.cell(c - 1, row).unwrap().ch == '▐', "a rounded start");
}

#[cfg(feature = "chip")]
#[test]
fn chips_in_a_group_are_pills_and_checked_ones_are_the_accent() {
    let mut r = rig(100, 30, false);
    let id = make(
        &mut r,
        "ChipGroup",
        Rect::bounds(320, 24, 400, 48),
        &[(
            "SelectionMode",
            crate::reflect::Value::Ident("csmMulti".into()),
        )],
    );
    {
        let g = r.app.get_mut::<crate::chip::ChipGroup>(id).unwrap();
        let mut a = crate::chip::ChipItem::new("Rust");
        a.checked = true;
        g.items_mut().push(a);
        g.items_mut().push(crate::chip::ChipItem::new("Zig"));
    }
    r.app.pump(3);
    let s = r.h.screen();
    assert!(s.contains("Rust") && s.contains("Zig"), "{s}");
    let (c, row) = r.h.find("Rust").unwrap();
    assert_eq!(
        r.h.cell(c, row).unwrap().bg,
        Rgb(0, 120, 215),
        "a checked chip is the accent"
    );
    let (c2, row2) = r.h.find("Zig").unwrap();
    assert_ne!(r.h.cell(c2, row2).unwrap().bg, Rgb(0, 120, 215));
}

#[cfg(feature = "graph-view")]
#[test]
fn a_graph_is_cards_and_routed_lines_not_a_list() {
    use crate::graphview::{GraphEdge, GraphEdgeKind, GraphNode, GraphView};
    let mut r = rig(120, 40, false);
    let id = make(&mut r, "GraphView", Rect::bounds(16, 24, 880, 600), &[]);
    {
        let g = r.app.get_mut::<GraphView>(id).unwrap();
        g.add_node(GraphNode::new("a", "Order").at(0, 0));
        g.add_node(GraphNode::new("b", "Customer").at(0, 168));
        g.add_edge(GraphEdge::new("a", "b", GraphEdgeKind::Association));
    }
    r.app.pump(3);
    let s = r.h.screen();
    assert!(
        s.contains("Order") && s.contains("Customer"),
        "the titles:\n{s}"
    );
    assert!(
        !s.contains("[Order]") && !s.contains("-> b"),
        "no text list:\n{s}"
    );
    assert!(
        s.contains('│') && s.contains('▼'),
        "a line down to an arrow:\n{s}"
    );
}

#[cfg(feature = "buttongroup")]
#[test]
fn a_button_group_has_a_segment_for_each_button() {
    let mut r = rig(100, 30, false);
    let id = make(
        &mut r,
        "ButtonGroup",
        Rect::bounds(320, 24, 328, 48),
        &[("ButtonWidth", crate::reflect::Value::Int(80))],
    );
    {
        let g = r
            .app
            .get_mut::<crate::buttongroup::ButtonGroup>(id)
            .unwrap();
        for c in ["Day", "Week", "Month"] {
            g.items_mut().push(crate::buttongroup::GrpButtonItem {
                caption: c.into(),
                ..Default::default()
            });
        }
    }
    r.app.pump(3);
    let (c, row) = r.h.find("Day").unwrap();
    let (c2, row2) = r.h.find("Week").unwrap();
    let face = r.h.cell(c, row).unwrap().bg;
    assert_ne!(
        face,
        r.h.cell(c - 3, row.saturating_sub(5))
            .map_or(face, |x| x.bg),
        "the segment has a face of its own"
    );
    assert_eq!(row, row2);
    // Each button is a segment of 80 px (ten cells) and every segment has the same face.
    assert_eq!(c2 - c, 10, "one segment apart:\n{}", r.h.screen());
    assert_eq!(r.h.cell(c2, row2).unwrap().bg, face, "the same face");
    let (c3, _) = r.h.find("Month").unwrap();
    assert_eq!(c3 - c2, 10, "the third segment");
}
