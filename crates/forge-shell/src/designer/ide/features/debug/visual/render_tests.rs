use super::plot;
use ccl::graphics::{RecordingCanvas, TextMetrics};
use ccl::ownerdraw::PaintArgs;
use ccl::types::{Color, Font, Rect};

fn draw(points: &[Option<f64>]) -> RecordingCanvas {
    let mut canvas = RecordingCanvas::new();
    let args = PaintArgs {
        rect: Rect::bounds(0, 0, 640, 320),
        font: Font::default(),
        color: Color::Rgb(0, 0, 0),
        enabled: true,
        focused: false,
    };
    plot(&mut canvas, &args, points, false);
    canvas
}

fn coordinates(op: &str) -> Vec<i32> {
    op.split(|c: char| !c.is_ascii_digit() && c != '-')
        .filter_map(|part| part.parse().ok())
        .collect()
}

#[test]
fn finite_extremes_reach_both_plot_edges() {
    for (low, high) in [
        (0.0, f64::from_bits(1)),
        (f64::from_bits(3), f64::from_bits(4)),
        (-f64::MAX, f64::MAX),
        (1e-100, 2e-100),
        (-10.0, 10.0),
    ] {
        let canvas = draw(&[Some(low), Some(high)]);
        let markers: Vec<_> = canvas
            .ops
            .iter()
            .filter(|op| op.starts_with("fill "))
            .collect();
        assert_eq!(markers.len(), 2);
        assert_eq!(coordinates(markers[0])[1], 286, "low endpoint: {low}");
        assert_eq!(coordinates(markers[1])[1], 22, "high endpoint: {high}");
        for marker in markers {
            let rect = coordinates(marker);
            assert!((0..640).contains(&rect[0]));
            assert!((0..640).contains(&rect[2]));
        }
    }
}

#[test]
fn axis_labels_preserve_tiny_and_large_values_without_overlapping_plot() {
    for (low, high) in [
        (f64::from_bits(1), f64::from_bits(2)),
        (-f64::MAX, f64::MAX),
        (1e-100, 2e-100),
    ] {
        let canvas = draw(&[Some(low), Some(high)]);
        let axis_x = coordinates(&canvas.ops[0])[0];
        let labels: Vec<_> = canvas
            .ops
            .iter()
            .filter(|op| op.starts_with("text "))
            .take(2)
            .collect();
        assert_eq!(labels.len(), 2);
        for (op, expected) in labels.iter().zip([high, low]) {
            let label = op.split('"').nth(1).unwrap();
            let value: f64 = label.parse().expect("numeric axis label");
            assert!(value.is_finite());
            assert!(
                (value / expected - 1.0).abs() < 0.001,
                "{label} loses {expected}"
            );
            let width = canvas.text_extent(label, &Font::default()).cx;
            assert!(4 + width < axis_x, "label overlaps axis: {label}");
        }
    }
}

#[test]
fn constant_series_is_centered_and_missing_rows_break_connections() {
    let canvas = draw(&[Some(7.0), Some(7.0), None, Some(7.0)]);
    let markers: Vec<_> = canvas
        .ops
        .iter()
        .filter(|op| op.starts_with("fill "))
        .collect();
    assert_eq!(markers.len(), 3);
    for marker in markers {
        assert_eq!(coordinates(marker)[1], 154);
    }
    let lines: Vec<_> = canvas
        .ops
        .iter()
        .filter(|op| op.starts_with("line "))
        .collect();
    assert_eq!(lines.len(), 3, "two axes and one connection before the gap");
}
