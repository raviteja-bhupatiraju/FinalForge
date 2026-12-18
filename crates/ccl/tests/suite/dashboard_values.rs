//! The dashboard's value controls (features `sparkline`, `gauge`,
//! `kpi-card`; all in `dashboard`): `Sparkline`, `RadialGauge`,
//! `LinearGauge` and `KpiCard`: geometry and hit testing, values and
//! formats, keys, screen reader text, `.rfm` streaming, binding, and the
//! value animation.
//!
//! `CCL_DASH_PNG=<dir> cargo test -p ccl --test suite dashboard_values_render -- --ignored`
//! renders every control at 192 DPI in light, dark and high contrast.

#![cfg(all(feature = "sparkline", feature = "gauge", feature = "kpi-card"))]

use std::cell::Cell;
use std::rc::Rc;

use ccl::dashboard::gauge::{
    GaugeBandKind, GaugeOrientation, LinearGauge, LinearGaugeStyle, RadialGauge, RadialGaugeStyle,
};
use ccl::dashboard::kpicard::{KpiCard, Trend};
use ccl::dashboard::sparkline::{Sparkline, SparklineKind};
use ccl::dashboard::{Tween, format_value};
use ccl::prelude::*;
use ccl::visuals;
use ccl::widgetset::NoGui;

fn pixel_app() -> App {
    App::new(Box::new(NoGui::pixel()))
}

fn form(app: &mut App) -> Handle<Form> {
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(600, 400);
    f
}

fn place<T: Control + Default>(app: &mut App, f: ComponentId, name: &str, r: Rect) -> Handle<T> {
    let h = app.create_control::<T>(Some(f), f);
    let c = app.control_mut(h.id()).unwrap().ctl_mut();
    c.set_name(name);
    c.set_bounds(r.left, r.top, r.width(), r.height());
    h
}

fn round_trip(app: &mut App, form: ComponentId) -> (String, ComponentId) {
    let text = ccl::rfm::write(app, form);
    let f2 = app.create::<Form>(None);
    let r = ccl::rfm::load_into(app, f2, &text).unwrap();
    assert!(r.warnings.is_empty(), "{:?}\n{text}", r.warnings);
    (text, f2.id())
}

fn key(app: &mut App, k: VirtualKey) {
    app.key_down(k, ShiftState::empty());
}

/// The controls' paint on a character canvas (the text widgetset's
/// fallback): what it wrote.
fn recorded(app: &App, id: ComponentId) -> String {
    let mut c = ccl::graphics::RecordingCanvas::new();
    let info = app.paint_info(id).unwrap();
    app.control(id).unwrap().paint_with_app(app, &mut c, &info);
    c.ops.join("\n")
}

// ---- Sparkline ------------------------------------------------------------------

#[test]
fn sparkline_places_points_and_finds_them_again() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let s = place::<Sparkline>(&mut app, f.id(), "Spark1", Rect::bounds(10, 10, 124, 34));
    app[s].set_values(&[3.0, 7.0, 5.0, f64::NAN, 9.0]);
    assert_eq!(
        app[s].values(),
        [3.0, 7.0, 5.0, 9.0],
        "non-finite values are dropped"
    );
    let first = app[s].point_pos(0).unwrap();
    let last = app[s].point_pos(3).unwrap();
    assert!(first.0 < 10.0 && last.0 > 110.0, "{first:?} {last:?}");
    // The highest value is drawn at the top, the lowest at the bottom.
    assert!(last.1 < first.1);
    for i in 0..4 {
        let x = app[s].point_pos(i).unwrap().0.round() as i32;
        assert_eq!(app[s].point_at(x), Some(i));
    }
    assert_eq!(app[s].point_at(-5), None);
    // Bars include zero; win/loss is up, down or flat.
    app[s].set_kind(SparklineKind::Bar);
    assert_eq!(app[s].spark_style().range(&[3.0, 7.0]).0, 0.0);
    app[s].set_kind(SparklineKind::WinLoss);
    app[s].set_values(&[1.0, -1.0, 0.0]);
    let (up, down, flat) = (
        app[s].point_pos(0).unwrap().1,
        app[s].point_pos(1).unwrap().1,
        app[s].point_pos(2).unwrap().1,
    );
    assert!(up < flat && flat < down);
    // A fixed range.
    app[s].set_auto_range(false);
    app[s].set_min(-10.0);
    app[s].set_max(10.0);
    assert_eq!(app[s].spark_style().range(&[1.0]), (-10.0, 10.0));
}

#[test]
fn sparkline_arrow_keys_pick_a_point_and_the_summary_names_it() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let s = place::<Sparkline>(&mut app, f.id(), "Spark1", Rect::bounds(10, 10, 124, 34));
    app[s].set_values(&[4.0, 8.0, 2.0, 6.0]);
    app[s].set_value_format("0.0".to_string());
    app.show_form(f.id());
    app.set_focus(s.id());
    key(&mut app, VirtualKey::LEFT);
    assert_eq!(
        app[s].hot_index(),
        Some(3),
        "Left first picks the last point"
    );
    key(&mut app, VirtualKey::LEFT);
    key(&mut app, VirtualKey::HOME);
    assert_eq!(app[s].hot_index(), Some(0));
    key(&mut app, VirtualKey::RIGHT);
    assert_eq!(app[s].hot_index(), Some(1));
    key(&mut app, VirtualKey::END);
    assert_eq!(app[s].hot_index(), Some(3));
    assert_eq!(
        app[s].summary(),
        "4 values, lowest 2.0, highest 8.0, last 6.0"
    );
    let info = ccl::access::accessible_info(&app, s.id()).unwrap();
    assert_eq!(info.role, ccl::access::AccessibleRole::Chart);
    assert_eq!(info.value.as_deref(), Some("6.0"));
    assert!(
        info.description.contains("lowest 2.0"),
        "{}",
        info.description
    );
}

#[test]
fn sparkline_streams_its_values_and_style() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let s = place::<Sparkline>(&mut app, f.id(), "Spark1", Rect::bounds(10, 10, 124, 34));
    app[s].set_values(&[1.5, -2.0, 3.0]);
    app[s].set_kind(SparklineKind::Area);
    app[s].set_show_min_marker(true);
    app[s].set_show_reference_line(true);
    app[s].set_reference_value(1.0);
    let (text, f2) = round_trip(&mut app, f.id());
    assert!(
        text.contains("Values = '1.5, -2, 3'")
            && text.contains("Kind = skArea")
            && text.contains("ShowMinMarker = True"),
        "{text}"
    );
    let s2 = app.find::<Sparkline>(f2, "Spark1").unwrap();
    assert_eq!(app[s2].values(), [1.5, -2.0, 3.0]);
    assert_eq!(app[s2].kind(), SparklineKind::Area);
    assert!(app[s2].show_reference_line());
    assert_eq!(app[s2].reference_value(), 1.0);
}

ccl::observable! {
    #[derive(Debug, Default, Clone)]
    pub struct Sale {
        amount, set_amount: f64 => Amount: Float;
    }
}

#[test]
fn a_list_binding_fills_a_sparkline_from_a_field() {
    use ccl::binding::{ListBinding, ObservableList};
    let mut app = pixel_app();
    let f = form(&mut app);
    let s = place::<Sparkline>(&mut app, f.id(), "Spark1", Rect::bounds(10, 10, 124, 34));
    let sale = |v: f64| {
        let mut x = Sale::default();
        x.set_amount(v);
        x
    };
    let list = ObservableList::from_vec(vec![sale(120.0), sale(95.5), sale(180.0)]);
    let link = app.create::<ListBinding>(Some(f.id()));
    app[link].set_source_list(Some(list.as_object_list()));
    app[link].set_target(Some(s.id()));
    app[link].set_display_path("Amount");
    app.pump(2);
    assert_eq!(app[s].values(), [120.0, 95.5, 180.0]);
    list.push(sale(210.0));
    app.pump(2);
    assert_eq!(app[s].values().len(), 4);
    // A Binding can target `Values`: it is a text property.
    assert!(
        app.get_dyn_mut(s.id())
            .unwrap()
            .set_prop("Values", ccl::Value::Str("1, 2".into()))
            .is_ok()
    );
    assert_eq!(app[s].values(), [1.0, 2.0]);
}

#[test]
fn sparkline_shows_sample_values_while_designing_and_blocks_in_text_mode() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let s = place::<Sparkline>(&mut app, f.id(), "Spark1", Rect::bounds(10, 10, 124, 34));
    assert!(app[s].shown_values().is_empty());
    app[s]
        .ctl_mut()
        .base
        .state
        .include(ccl::component::ComponentStateFlag::Designing);
    assert!(app[s].shown_values().len() > 5);
    let ops = recorded(&app, s.id());
    assert!(ops.contains('▁') || ops.contains('█'), "{ops}");
}

// ---- Gauges ---------------------------------------------------------------------

#[test]
fn gauge_values_clamp_format_and_tell_their_band() {
    visuals::set_motion_override(Some(false));
    let mut app = pixel_app();
    let f = form(&mut app);
    let g = place::<RadialGauge>(&mut app, f.id(), "Gauge1", Rect::bounds(10, 10, 180, 160));
    app[g].set_bands(&[
        (0.0, 60.0, GaugeBandKind::Good),
        (60.0, 85.0, GaugeBandKind::Warning),
        (85.0, 100.0, GaugeBandKind::Critical),
    ]);
    app[g].bands_mut().get_mut(2).unwrap().caption = "Overload".into();
    app[g].set_units("%".to_string());
    app[g].set_value(150.0);
    assert_eq!(app[g].value(), 100.0, "clamped to Max");
    assert_eq!(
        app[g].shown_value(),
        100.0,
        "no animation with reduced motion"
    );
    app[g].set_value(72.4);
    assert_eq!(app[g].value_text(), "72 %");
    assert_eq!(app[g].accessible_value(), "72 %");
    app[g].set_value(90.0);
    assert_eq!(app[g].accessible_value(), "90 % (Overload)");
    app[g].set_title("CPU".to_string());
    let info = ccl::access::accessible_info(&app, g.id()).unwrap();
    assert_eq!(
        (info.role, info.name.as_str(), info.value.as_deref()),
        (
            ccl::access::AccessibleRole::ProgressBar,
            "CPU",
            Some("90 % (Overload)")
        )
    );
    assert_eq!(format_value(0.256, "0.0%"), "25.6%");
    visuals::set_motion_override(None);
}

#[test]
fn radial_gauge_maps_angles_to_values() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let g = place::<RadialGauge>(&mut app, f.id(), "Gauge1", Rect::bounds(0, 0, 200, 200));
    let (cx, cy, r) = app[g].dial();
    assert!(r > 50.0 && (cx - 100.0).abs() < 1.0, "{cx} {cy} {r}");
    // The default opens at the bottom: 135 degrees (lower left) is Min,
    // straight up is the middle, 45 degrees (lower right) is Max.
    let at = |deg: f64| {
        let a = f64::to_radians(deg);
        Point::new(
            (cx + r * 0.8 * a.cos()).round() as i32,
            (cy + r * 0.8 * a.sin()).round() as i32,
        )
    };
    assert!(app[g].value_at_point(at(135.0)).unwrap() < 1.0);
    assert!((app[g].value_at_point(at(270.0)).unwrap() - 50.0).abs() < 1.0);
    assert!(app[g].value_at_point(at(45.0)).unwrap() > 99.0);
    // In the gap at the bottom: the nearer end.
    assert!(app[g].value_at_point(at(80.0)).unwrap() > 99.0);
    assert_eq!(app[g].angle_of(50.0), 270.0);
}

#[test]
fn a_gauge_that_is_not_read_only_is_a_slider() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let g = place::<LinearGauge>(&mut app, f.id(), "Gauge1", Rect::bounds(10, 10, 220, 64));
    let changes = Rc::new(Cell::new(0));
    let c = changes.clone();
    app[g].on_change.set(move |_, _, _| c.set(c.get() + 1));
    app.show_form(f.id());
    app.set_focus(g.id());
    key(&mut app, VirtualKey::RIGHT);
    assert_eq!(
        (app[g].value(), changes.get()),
        (0.0, 0),
        "ReadOnly by default"
    );
    app[g].set_read_only(false);
    key(&mut app, VirtualKey::RIGHT);
    key(&mut app, VirtualKey::PRIOR);
    assert_eq!(app[g].value(), 11.0);
    key(&mut app, VirtualKey::END);
    assert_eq!(app[g].value(), 100.0);
    key(&mut app, VirtualKey::END);
    assert_eq!(changes.get(), 3, "no event when nothing changed");
    // The bar maps both ways.
    let x = app[g].pos_of(25.0).round() as i32;
    assert!((app[g].value_at_point(Point::new(x, 30)).unwrap() - 25.0).abs() < 1.0);
    // A click on the bar sets the value there.
    let b = app[g].layout().bar;
    app.click_at(
        f.id(),
        Point::new(10 + b.left + b.width() / 2, 10 + b.top + 2),
    );
    assert!((app[g].value() - 50.0).abs() < 2.0, "{}", app[g].value());
    let info = ccl::access::accessible_info(&app, g.id()).unwrap();
    assert_eq!(info.role, ccl::access::AccessibleRole::Slider);
    // Vertical: up is more.
    app[g].set_orientation(GaugeOrientation::Vertical);
    app.control_mut(g.id()).unwrap().ctl_mut().set_size(64, 200);
    assert!(app[g].pos_of(80.0) < app[g].pos_of(20.0));
}

#[test]
fn gauges_stream_with_their_bands() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let g = place::<RadialGauge>(&mut app, f.id(), "Gauge1", Rect::bounds(10, 10, 180, 160));
    app[g].set_bands(&[
        (0.0, 70.0, GaugeBandKind::Good),
        (70.0, 100.0, GaugeBandKind::Critical),
    ]);
    app[g].set_style(RadialGaugeStyle::Needle);
    app[g].set_value(42.0);
    app[g].set_value_format("0.0".to_string());
    let l = place::<LinearGauge>(&mut app, f.id(), "Linear1", Rect::bounds(10, 200, 220, 64));
    app[l].set_style(LinearGaugeStyle::Pointer);
    app[l].set_min(-20.0);
    app[l].set_max(40.0);
    app[l].set_value(21.5);
    let (text, f2) = round_trip(&mut app, f.id());
    assert!(
        text.contains("Style = rgsNeedle")
            && text.contains("Kind = gbCritical")
            && text.contains("Value = 42"),
        "{text}"
    );
    let g2 = app.find::<RadialGauge>(f2, "Gauge1").unwrap();
    assert_eq!(app[g2].bands().len(), 2);
    assert_eq!(app[g2].bands().get(1).unwrap().start_value, 70.0);
    assert_eq!(app[g2].value(), 42.0);
    assert_eq!(app[g2].value_text(), "42.0");
    let l2 = app.find::<LinearGauge>(f2, "Linear1").unwrap();
    assert_eq!(
        (
            app[l2].min(),
            app[l2].max(),
            app[l2].value(),
            app[l2].style()
        ),
        (-20.0, 40.0, 21.5, LinearGaugeStyle::Pointer)
    );
}

#[test]
fn the_value_animates_unless_motion_is_reduced() {
    visuals::set_motion_override(Some(true));
    let mut t = Tween::new(0.0);
    let until = t.set(100.0, 400);
    assert!(until.is_some() && t.running());
    assert_eq!(t.target(), 100.0);
    let now = std::time::Instant::now();
    let mid = t.value_at(now + std::time::Duration::from_millis(200));
    assert!(
        mid > 50.0 && mid < 100.0,
        "ease out: past half way at half time ({mid})"
    );
    assert_eq!(
        t.value_at(now + std::time::Duration::from_millis(1000)),
        100.0
    );
    visuals::set_motion_override(Some(false));
    assert!(t.set(20.0, 400).is_none());
    assert_eq!(t.value(), 20.0);
    visuals::set_motion_override(None);
    // Works with the Animator too: `Value` is a Float property.
    let mut app = pixel_app();
    let f = form(&mut app);
    let g = place::<RadialGauge>(&mut app, f.id(), "Gauge1", Rect::bounds(10, 10, 180, 160));
    assert_eq!(
        app.get_dyn(g.id()).unwrap().get_prop("Value"),
        Some(ccl::Value::Float(0.0))
    );
}

#[test]
fn gauges_draw_text_in_text_mode() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let g = place::<LinearGauge>(&mut app, f.id(), "Gauge1", Rect::bounds(10, 10, 220, 64));
    app[g].set_value(50.0);
    let ops = recorded(&app, g.id());
    assert!(ops.contains('█') && ops.contains("50"), "{ops}");
    let r = place::<RadialGauge>(&mut app, f.id(), "Gauge2", Rect::bounds(10, 80, 180, 160));
    app[r].set_title("Load".to_string());
    app[r].set_value(30.0);
    assert!(recorded(&app, r.id()).contains("Load 30"));
}

// ---- KpiCard --------------------------------------------------------------------

#[test]
fn kpi_card_formats_its_value_and_change() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let k = place::<KpiCard>(&mut app, f.id(), "Kpi1", Rect::bounds(10, 10, 240, 140));
    app[k].set_title("Revenue".to_string());
    app[k].set_value(1_284_500.0);
    app[k].set_value_format("$#,##0".to_string());
    app[k].set_delta(0.084);
    app[k].set_delta_caption("vs last month".to_string());
    assert_eq!(app[k].display_value(), "$1,284,500");
    assert_eq!(app[k].display_delta(), "+8.4%");
    assert_eq!((app[k].trend(), app[k].is_good()), (Trend::Up, Some(true)));
    app[k].set_higher_is_better(false);
    assert_eq!(app[k].is_good(), Some(false), "a rising cost is bad news");
    app[k].set_delta(-0.02);
    assert_eq!(
        (app[k].trend(), app[k].display_delta(), app[k].is_good()),
        (Trend::Down, "−2.0%".to_string(), Some(true))
    );
    app[k].set_delta(0.0);
    assert_eq!((app[k].trend(), app[k].is_good()), (Trend::Flat, None));
    app[k].set_value_text("n/a".to_string());
    assert_eq!(app[k].display_value(), "n/a");
    app[k].set_value_text(String::new());
    app[k].set_delta(0.12);
    let info = ccl::access::accessible_info(&app, k.id()).unwrap();
    assert_eq!(info.name, "Revenue");
    assert_eq!(
        info.value.as_deref(),
        Some("$1,284,500, up 12.0% vs last month")
    );
}

#[test]
fn kpi_card_lays_out_title_value_change_and_history() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let k = place::<KpiCard>(&mut app, f.id(), "Kpi1", Rect::bounds(10, 10, 260, 150));
    app[k].set_title("Active users".to_string());
    app[k].set_icon_name("users".to_string());
    app[k].set_values(&[1.0, 3.0, 2.0, 5.0]);
    let font = Font::default();
    let lay = app[k].layout(app.metrics(), &font);
    assert!(
        !lay.icon.is_empty() && lay.icon.right <= 260 - 16,
        "{lay:?}"
    );
    assert!(
        lay.title.right <= lay.icon.left,
        "the title stops before the icon"
    );
    assert!(
        lay.value.top >= lay.title.bottom
            && lay.delta.top >= lay.value.bottom
            && lay.spark.top > lay.delta.bottom,
        "{lay:?}"
    );
    assert!(lay.spark.bottom <= 150 - 12);
    // No history, no sparkline.
    app[k].set_values(&[]);
    assert!(app[k].layout(app.metrics(), &font).spark.is_empty());
}

#[test]
fn kpi_card_clicks_from_the_keyboard_and_streams() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let k = place::<KpiCard>(&mut app, f.id(), "Kpi1", Rect::bounds(10, 10, 240, 140));
    let clicks = Rc::new(Cell::new(0));
    let c = clicks.clone();
    app[k]
        .ctl_mut()
        .on_click
        .set(move |_, _, _| c.set(c.get() + 1));
    app.show_form(f.id());
    app.set_focus(k.id());
    key(&mut app, VirtualKey::SPACE);
    key(&mut app, VirtualKey::RETURN);
    assert_eq!(clicks.get(), 2);
    app[k].set_title("Orders".to_string());
    app[k].set_value(842.0);
    app[k].set_delta(-0.031);
    app[k].set_icon_name("shopping-cart".to_string());
    app[k].set_values_text("5, 6, 4, 8");
    app[k].set_spark_kind(SparklineKind::Bar);
    let (text, f2) = round_trip(&mut app, f.id());
    assert!(
        text.contains("IconName = 'shopping-cart'")
            && text.contains("SparkKind = skBar")
            && text.contains("Values = '5, 6, 4, 8'"),
        "{text}"
    );
    let k2 = app.find::<KpiCard>(f2, "Kpi1").unwrap();
    assert_eq!(
        (app[k2].title(), app[k2].value(), app[k2].delta()),
        ("Orders", 842.0, -0.031)
    );
    assert_eq!(app[k2].values(), [5.0, 6.0, 4.0, 8.0]);
}

#[test]
fn kpi_card_shows_sample_figures_while_designing() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let k = place::<KpiCard>(&mut app, f.id(), "Kpi1", Rect::bounds(10, 10, 240, 140));
    app[k].set_title("Revenue".to_string());
    app[k]
        .ctl_mut()
        .base
        .state
        .include(ccl::component::ComponentStateFlag::Designing);
    assert_eq!(app[k].display_value(), "61,250");
    let ops = recorded(&app, k.id());
    assert!(
        ops.contains("Revenue") && ops.contains("61,250") && ops.contains("+12.4%"),
        "{ops}"
    );
}

// ---------------------------------------------------------------------------
// Rendering at 192 DPI (Windows, GDI)
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod render {
    use super::*;
    use ccl::graphics::{Canvas, Image};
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
        ctl.paint_with_app(app, c, &info);
        c.set_origin(Point::default());
        c.set_clip(clip);
        c.set_origin(o);
    }
}

#[cfg(windows)]
#[test]
#[ignore = "tool: writes dashboard PNGs to $CCL_DASH_PNG"]
fn dashboard_values_render() {
    let Ok(dir) = std::env::var("CCL_DASH_PNG") else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    visuals::set_motion_override(Some(false));
    ccl::icons::register_all();
    for theme in ["light", "dark", "hc"] {
        let mut app = pixel_app();
        ccl::styles::bundled::register_all();
        match theme {
            "dark" => {
                visuals::set_high_contrast_override(Some(false));
                assert!(app.set_style("Windows11 Dark"));
            }
            "hc" => {
                app.register_style(crate::dashboard_grids::hc_black_style());
                assert!(app.set_style("HC Test Black"));
                visuals::set_high_contrast_override(Some(true));
            }
            _ => {
                visuals::set_high_contrast_override(Some(false));
                app.set_style("Native");
            }
        }
        let f = form(&mut app);
        let history = [
            42.0, 45.0, 44.0, 49.0, 47.0, 52.0, 50.0, 55.0, 54.0, 58.0, 57.0, 61.0,
        ];
        let mut ids: Vec<(ComponentId, Point, bool)> = Vec::new();
        // Row 1: KPI cards.
        let cards: [(&str, f64, &str, f64, bool, &str, SparklineKind); 3] = [
            (
                "Revenue",
                1_284_500.0,
                "$#,##0",
                0.084,
                true,
                "dollar-sign",
                SparklineKind::Area,
            ),
            (
                "Active users",
                48_210.0,
                "compact",
                -0.021,
                true,
                "users",
                SparklineKind::Line,
            ),
            (
                "Error rate",
                0.0042,
                "0.00%",
                0.18,
                false,
                "triangle-alert",
                SparklineKind::Bar,
            ),
        ];
        for (i, (title, v, fmt, d, hib, icon, kind)) in cards.iter().enumerate() {
            let k = place::<KpiCard>(
                &mut app,
                f.id(),
                &format!("Kpi{i}"),
                Rect::bounds(0, 0, 250, 150),
            );
            app[k].set_title(title.to_string());
            app[k].set_value(*v);
            app[k].set_value_format(fmt.to_string());
            app[k].set_delta(*d);
            app[k].set_higher_is_better(*hib);
            app[k].set_delta_caption("vs last month".to_string());
            app[k].set_icon_name(icon.to_string());
            app[k].set_spark_kind(*kind);
            app[k].set_values(
                &history
                    .iter()
                    .enumerate()
                    .map(|(j, h)| {
                        if i == 2 {
                            (h * 7.0 + j as f64 * 13.0) % 9.0 + 1.0
                        } else {
                            *h
                        }
                    })
                    .collect::<Vec<_>>(),
            );
            ids.push((k.id(), Point::new(16 + i as i32 * 266, 16), i == 0));
        }
        // Row 2: sparklines of each kind.
        let kinds = [
            SparklineKind::Line,
            SparklineKind::Area,
            SparklineKind::Bar,
            SparklineKind::WinLoss,
        ];
        for (i, kind) in kinds.iter().enumerate() {
            let s = place::<Sparkline>(
                &mut app,
                f.id(),
                &format!("Spark{i}"),
                Rect::bounds(0, 0, 180, 40),
            );
            app[s].set_kind(*kind);
            let v: Vec<f64> = if *kind == SparklineKind::WinLoss {
                vec![
                    1.0, -1.0, 1.0, 1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 1.0, 1.0, 1.0,
                ]
            } else if *kind == SparklineKind::Bar {
                vec![3.0, 5.0, -2.0, 6.0, 4.0, 7.0, -1.0, 8.0, 6.0, 9.0]
            } else {
                history.to_vec()
            };
            app[s].set_values(&v);
            app[s].set_show_min_marker(true);
            app[s].set_show_max_marker(true);
            if i == 0 {
                app[s].set_hot_index(Some(7));
            }
            ids.push((s.id(), Point::new(16 + i as i32 * 200, 186), i == 1));
        }
        // Row 3: gauges.
        let g1 = place::<RadialGauge>(&mut app, f.id(), "G1", Rect::bounds(0, 0, 190, 170));
        app[g1].set_bands(&[
            (0.0, 60.0, GaugeBandKind::Good),
            (60.0, 85.0, GaugeBandKind::Warning),
            (85.0, 100.0, GaugeBandKind::Critical),
        ]);
        app[g1].set_value(72.0);
        app[g1].set_units("%".to_string());
        app[g1].set_title("CPU load".to_string());
        ids.push((g1.id(), Point::new(16, 250), false));
        let g2 = place::<RadialGauge>(&mut app, f.id(), "G2", Rect::bounds(0, 0, 190, 170));
        app[g2].set_style(RadialGaugeStyle::Needle);
        app[g2].set_max(8000.0);
        app[g2].set_tick_count(4);
        app[g2].set_bands(&[
            (0.0, 5500.0, GaugeBandKind::Neutral),
            (5500.0, 6800.0, GaugeBandKind::Warning),
            (6800.0, 8000.0, GaugeBandKind::Critical),
        ]);
        app[g2].set_value(3600.0);
        app[g2].set_value_format("#,##0".to_string());
        app[g2].set_units("rpm".to_string());
        app[g2].set_title("Engine".to_string());
        ids.push((g2.id(), Point::new(222, 250), true));
        let l1 = place::<LinearGauge>(&mut app, f.id(), "L1", Rect::bounds(0, 0, 240, 64));
        app[l1].set_bands(&[
            (0.0, 70.0, GaugeBandKind::Good),
            (70.0, 90.0, GaugeBandKind::Warning),
            (90.0, 100.0, GaugeBandKind::Critical),
        ]);
        app[l1].set_value(64.0);
        app[l1].set_units("%".to_string());
        app[l1].set_title("Disk usage".to_string());
        ids.push((l1.id(), Point::new(428, 254), false));
        let l2 = place::<LinearGauge>(&mut app, f.id(), "L2", Rect::bounds(0, 0, 240, 64));
        app[l2].set_style(LinearGaugeStyle::Pointer);
        app[l2].set_min(-20.0);
        app[l2].set_max(40.0);
        app[l2].set_tick_count(6);
        app[l2].set_bands(&[
            (-20.0, 0.0, GaugeBandKind::Custom),
            (0.0, 25.0, GaugeBandKind::Good),
            (25.0, 40.0, GaugeBandKind::Critical),
        ]);
        app[l2].bands_mut().get_mut(0).unwrap().color = Color::Rgb(0x2a, 0x78, 0xd6);
        app[l2].set_value(21.5);
        app[l2].set_value_format("0.0".to_string());
        app[l2].set_units("°C".to_string());
        app[l2].set_title("Temperature".to_string());
        ids.push((l2.id(), Point::new(428, 336), false));
        let l3 = place::<LinearGauge>(&mut app, f.id(), "L3", Rect::bounds(0, 0, 80, 170));
        app[l3].set_orientation(GaugeOrientation::Vertical);
        app[l3].set_value(38.0);
        app[l3].set_title("Tank".to_string());
        app[l3].set_units("%".to_string());
        ids.push((l3.id(), Point::new(684, 250), false));
        let (lw, lh) = (816, 436);
        let img = render::render(lw, lh, 192, |c| {
            c.fill_rect(Rect::new(0, 0, lw, lh), Color::FORM);
            for (id, at, focused) in &ids {
                visuals::set_focus_cues_for_paint(true);
                render::paint_control(&app, *id, c, *at, *focused);
            }
        });
        std::fs::write(format!("{dir}/dash-values-{theme}.png"), img.save_png()).unwrap();
    }
    visuals::set_high_contrast_override(None);
    visuals::set_motion_override(None);
}
