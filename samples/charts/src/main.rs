//! Scientific charts with the Charts package: a log-log scatter with error
//! bars and a fit band, a histogram, two panes sharing an x axis, and a
//! secondary axis.
//!
//!   cargo run                    the window (drag to zoom, right drag to pan, wheel, Ctrl+click: cursors)
//!   cargo run -- --png DIR       writes the four figures as PNG files (300 dpi) and exits

use ccl::prelude::*;
use ccl_charts::*;

/// A small deterministic generator (the same figures every run).
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 11) as f64) / ((1u64 << 53) as f64)
    }
    /// About N(0, 1): the sum of twelve uniforms.
    fn normal(&mut self) -> f64 {
        (0..12).map(|_| self.next()).sum::<f64>() - 6.0
    }
}

/// A power law with scatter: measured points, their errors and the fit with its band.
fn log_log(chart: &mut Chart) {
    chart.set_title("Power-law decay (log-log)");
    chart.set_palette(ChartPalette::ColorBlind);
    let log = |a: &mut ChartAxis| {
        a.logarithmic = true;
        a.minor_ticks = true;
        a.minor_grid = true;
    };
    log(chart.left_axis_mut());
    log(chart.bottom_axis_mut());
    chart.left_axis_mut().title = "Intensity".into();
    chart.left_axis_mut().units = "a.u.".into();
    chart.bottom_axis_mut().title = "Frequency".into();
    chart.bottom_axis_mut().units = "Hz".into();
    let mut rng = Lcg(7);
    let x: Vec<f64> = (0..24).map(|i| 10f64.powf(0.5 + i as f64 * 0.1)).collect();
    let model = |x: f64| 40.0 * x.powf(-1.5);
    let y: Vec<f64> = x
        .iter()
        .map(|x| model(*x) * (1.0 + 0.06 * rng.normal()))
        .collect();
    let err: Vec<(f64, f64)> = x
        .iter()
        .zip(&y)
        .map(|(_, y)| (y * 0.08, y * 0.08))
        .collect();
    // The band first, so it lies under the points.
    let band = chart.add_series(SeriesKind::Band, "fit \u{b1} 10 %");
    let s = chart.series_mut().get_mut(band).unwrap();
    s.set_xy(&x, &x.iter().map(|x| model(*x) * 1.1).collect::<Vec<_>>());
    s.data
        .set_y2(&x.iter().map(|x| model(*x) * 0.9).collect::<Vec<_>>());
    s.color = Color::Rgb(0, 114, 178);
    let fit = chart.add_series(SeriesKind::Line, "fit y = 40 x^-1.5");
    let s = chart.series_mut().get_mut(fit).unwrap();
    s.set_xy(&x, &x.iter().map(|x| model(*x)).collect::<Vec<_>>());
    s.color = Color::Rgb(0, 114, 178);
    let pts = chart.add_series(SeriesKind::Point, "measured");
    let s = chart.series_mut().get_mut(pts).unwrap();
    s.set_xy(&x, &y);
    s.data.set_yerr(&err);
    s.marker = MarkerShape::Circle;
    s.color = Color::Rgb(213, 94, 0);
    chart.set_legend_position(LegendPosition::InsideTopRight);
}

/// A histogram with its density curve.
fn histogram(chart: &mut Chart) {
    chart.set_title("Residuals (n = 2000)");
    chart.left_axis_mut().title = "Density".into();
    chart.bottom_axis_mut().title = "Residual".into();
    chart.bottom_axis_mut().units = "mV".into();
    let mut rng = Lcg(11);
    let v: Vec<f64> = (0..2000).map(|_| 2.0 * rng.normal() + 0.3).collect();
    let h = chart.add_series(SeriesKind::Histogram, "histogram");
    let s = chart.series_mut().get_mut(h).unwrap();
    s.set_xy(&(0..v.len()).map(|i| i as f64).collect::<Vec<_>>(), &v);
    s.bin_rule = ccl_charts::numeric::BinRule::FreedmanDiaconis;
    s.hist_mode = ccl_charts::numeric::HistMode::Density;
    let g = chart.add_series(SeriesKind::Line, "normal fit");
    let curve: Vec<f64> = (-100..=100).map(|i| i as f64 / 10.0).collect();
    let s = chart.series_mut().get_mut(g).unwrap();
    s.set_xy(
        &curve,
        &curve
            .iter()
            .map(|x| (-(x - 0.3).powi(2) / 8.0).exp() / (2.0 * (2.0 * std::f64::consts::PI).sqrt()))
            .collect::<Vec<_>>(),
    );
    s.line_width = 2.5;
    chart.set_legend_position(LegendPosition::InsideTopRight);
}

/// Signal over residual, x shared: zoom one, the other follows.
fn two_panes(chart: &mut Chart) {
    chart.set_title("Damped oscillation and its residual");
    chart.set_main_weight(2.2);
    chart.left_axis_mut().title = "Amplitude".into();
    chart.left_axis_mut().units = "V".into();
    chart.left_axis_mut().number_format = ccl_charts::scale::NumberFormat::Auto;
    chart.bottom_axis_mut().title = "Time".into();
    chart.bottom_axis_mut().units = "s".into();
    let p = chart.panes_mut().add();
    p.title = "Residual".into();
    p.weight = 1.0;
    p.left_axis.title = "Residual".into();
    p.left_axis.units = "mV".into();
    p.bottom_axis.title = "Time".into();
    p.bottom_axis.units = "s".into();
    let mut rng = Lcg(3);
    let t: Vec<f64> = (0..800).map(|i| i as f64 * 0.0125).collect();
    let model = |t: f64| (-t / 4.0).exp() * (2.0 * std::f64::consts::PI * 0.8 * t).cos();
    let y: Vec<f64> = t.iter().map(|t| model(*t) + 0.02 * rng.normal()).collect();
    let a = chart.add_series(SeriesKind::Line, "measured");
    let s = chart.series_mut().get_mut(a).unwrap();
    s.set_xy(&t, &y);
    s.line_width = 1.5;
    let m = chart.add_series(SeriesKind::Line, "model");
    let s = chart.series_mut().get_mut(m).unwrap();
    s.set_xy(&t, &t.iter().map(|t| model(*t)).collect::<Vec<_>>());
    s.line_style = LineStyle::Dash;
    let r = chart.add_series(SeriesKind::Line, "residual");
    let s = chart.series_mut().get_mut(r).unwrap();
    s.set_xy(
        &t,
        &t.iter()
            .zip(&y)
            .map(|(t, y)| (y - model(*t)) * 1000.0)
            .collect::<Vec<_>>(),
    );
    s.pane = 1;
    s.line_width = 1.0;
    let note = chart.annotations_mut().add();
    note.kind = AnnotationKind::Text;
    note.text = "decay time 4 s".into();
    note.x1 = 3.0;
    note.y1 = 0.5;
}

/// Two quantities on their own axes.
fn secondary_axis(chart: &mut Chart) {
    chart.set_title("Temperature and pressure");
    chart.left_axis_mut().title = "Temperature".into();
    chart.left_axis_mut().units = "K".into();
    chart.right_axis_mut().title = "Pressure".into();
    chart.right_axis_mut().units = "Pa".into();
    chart.right_axis_mut().number_format = ccl_charts::scale::NumberFormat::SI;
    chart.right_axis_mut().grid = false;
    chart.bottom_axis_mut().title = "Time".into();
    chart.bottom_axis_mut().units = "min".into();
    let t: Vec<f64> = (0..120).map(|i| i as f64 * 0.5).collect();
    let a = chart.add_series(SeriesKind::Line, "T");
    let s = chart.series_mut().get_mut(a).unwrap();
    s.set_xy(
        &t,
        &t.iter()
            .map(|t| 290.0 + 40.0 * (1.0 - (-t / 15.0).exp()))
            .collect::<Vec<_>>(),
    );
    let b = chart.add_series(SeriesKind::Line, "p");
    let s = chart.series_mut().get_mut(b).unwrap();
    s.set_xy(
        &t,
        &t.iter()
            .map(|t| 101_325.0 + 25_000.0 * (1.0 - (-t / 25.0).exp()))
            .collect::<Vec<_>>(),
    );
    s.y_axis = YAxisId::Right;
    s.smooth = SmoothKind::Monotone;
    let limit = chart.annotations_mut().add();
    limit.kind = AnnotationKind::VSpan;
    limit.x1 = 20.0;
    limit.x2 = 35.0;
    limit.text = "warm-up".into();
}

fn main() {
    let png_dir = std::env::args().skip_while(|a| a != "--png").nth(1);
    let mut app = App::new(ccl::widgetsets::default_widgetset(Vec::new()));
    ccl_charts::register_classes(&mut app.classes);
    let form = app.create_form::<Form>();
    app.form_mut(form).unwrap().set_caption("Scientific charts");
    app.form_mut(form).unwrap().ctl_mut().set_size(1180, 780);
    let tools = app.create::<ChartToolset>(Some(form.id()));
    *app[tools].tools_mut() = ChartToolset::scientific().tools().clone();
    let make =
        |app: &mut App, parent: ComponentId, align: Align, width: i32, fill: fn(&mut Chart)| {
            let c = app.create_control::<Chart>(Some(form.id()), parent);
            app[c].set_toolset(Some(tools.id()));
            let ctl = app.control_mut(c).unwrap().ctl_mut();
            ctl.set_align(align);
            if width > 0 {
                ctl.set_width(width);
            }
            ctl.set_size(if width > 0 { width } else { 580 }, 380);
            fill(&mut app[c]);
            c
        };
    let row = |app: &mut App, align: Align| {
        let p = app.create_control::<Panel>(Some(form.id()), form.id());
        let c = app.control_mut(p).unwrap().ctl_mut();
        c.set_align(align);
        c.set_height(380);
        p.id()
    };
    let top = row(&mut app, Align::Top);
    let bottom = row(&mut app, Align::Client);
    let charts = [
        make(&mut app, top, Align::Left, 590, log_log),
        make(&mut app, top, Align::Client, 0, histogram),
        make(&mut app, bottom, Align::Left, 590, two_panes),
        make(&mut app, bottom, Align::Client, 0, secondary_axis),
    ];
    if let Some(dir) = png_dir {
        std::fs::create_dir_all(&dir).expect("the folder");
        for (i, c) in charts.iter().enumerate() {
            app[*c].ctl_mut().set_size(640, 420);
            let file = std::path::Path::new(&dir).join(format!("figure{}.png", i + 1));
            app[*c].save_png(&file, 300).expect("a PNG");
            println!("wrote {}", file.display());
        }
        return;
    }
    app.show_form(form);
    app.run();
}
