//! The methods of `Chart` and `ChartToolset` that programs reach by name
//! (`ccl_call` of the C ABI, so Craw, Nim, Zig and Go programs can build a
//! chart in code: add series, give them data, append live points, save the
//! picture).  Built when CCL has `reflect-methods`; the data itself is set
//! through the published properties (`Series[0].Values`, `Series[0].Color`).

use ccl::controls::ControlAccess as _;
use ccl::methods::{MethodError, fail};
use ccl::types::{EnumValue, MouseButton, ShiftKey, ShiftState};

use crate::chart::Chart;
use crate::charttools::{ChartToolKind, ChartToolset};
use crate::model::*;

/// A `Kind` text: the identifier (`skLine`), or the bare word (`line`).
fn word<E: EnumValue>(text: &str, prefix: &str) -> Result<E, MethodError> {
    let t = text.trim();
    E::from_ident(t)
        .or_else(|| E::from_ident(&format!("{prefix}{t}")))
        .ok_or_else(|| {
            fail(format!(
                "'{text}' is not one of: {}",
                E::ALL
                    .iter()
                    .map(|e| e.ident().trim_start_matches(prefix).to_ascii_lowercase())
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
        })
}

/// Numbers separated by spaces, commas or lines.
fn numbers(text: &str) -> Result<Vec<f64>, MethodError> {
    text.split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .filter(|t| !t.is_empty())
        .map(|t| {
            t.parse::<f64>()
                .map_err(|_| fail(format!("'{t}' is not a number")))
        })
        .collect()
}

fn series(s: &mut Chart, i: i64) -> Result<&mut ChartSeries, MethodError> {
    let n = s.series().len();
    usize::try_from(i)
        .ok()
        .and_then(|i| s.series_mut().get_mut(i))
        .ok_or_else(|| fail(format!("series {i} does not exist (count {n})")))
}

fn fit_text((i, (a, b, r2)): (usize, (f64, f64, f64))) -> String {
    format!("{i};{a};{b};{r2}")
}

ccl::reflect_methods! {
    impl Chart : ccl::methods::CONTROL {
        /// Adds a series of `kind` (`line`, `bar`, `area`, `point`, `pie`, `constantline`, `errorbar`, `band`, `histogram`); its index.
        fn AddSeries(s, app, kind: Str, title: Str) -> Int {
            let k = word::<SeriesKind>(&kind, "sk")?;
            s.add_series(k, &title) as i64
        }
        fn SeriesCount(s, app) -> Int { s.series().len() }
        /// Removes every series.
        fn ClearSeries(s, app) { s.series_mut().clear() }
        /// Replaces the data of series `series` by the numbers in `xs` and `ys`.
        fn SetXY(s, app, series_index: Int, xs: Str, ys: Str) {
            let (x, y) = (numbers(&xs)?, numbers(&ys)?);
            if x.len() != y.len() {
                return Err(fail(format!("xs has {} numbers, ys {}", x.len(), y.len())));
            }
            series(s, series_index)?.set_xy(&x, &y);
            s.ctl_mut().invalidate();
        }
        /// Appends a point to a series (live data; give the series a RingSize).
        fn AppendPoint(s, app, series_index: Int, x: Float, y: Float) {
            let n = s.series().len();
            if series_index < 0 || series_index as usize >= n {
                return Err(fail(format!("series {series_index} does not exist (count {n})")));
            }
            s.append_point(series_index as usize, x, y);
        }
        /// Empties one series.
        fn ClearData(s, app, series_index: Int) {
            series(s, series_index)?.clear();
            s.ctl_mut().invalidate();
        }
        /// Adds the least-squares line through a series; "index;intercept;slope;r2".
        fn AddLinearFit(s, app, series_index: Int) -> Str {
            let i = usize::try_from(series_index).map_err(|_| fail("no such series"))?;
            fit_text(s.add_linear_fit(i).ok_or_else(|| fail("the series has too few points to fit"))?)
        }
        /// Adds the power law `y = A x^b` through a series; "index;A;b;r2".
        fn AddPowerFit(s, app, series_index: Int) -> Str {
            let i = usize::try_from(series_index).map_err(|_| fail("no such series"))?;
            fit_text(s.add_power_fit(i).ok_or_else(|| fail("the series has too few positive points to fit"))?)
        }
        /// Adds a pane below the main one; its index.
        fn AddPane(s, app, title: Str, weight: Float) -> Int {
            let p = s.panes_mut().add();
            p.title = title;
            p.weight = if weight > 0.0 { weight } else { 1.0 };
            (s.panes().len() - 1) as i64
        }
        /// Adds an annotation of `kind` (`hline`, `vline`, `hspan`, `vspan`, `line`, `arrow`, `rect`, `ellipse`, `text`); its index.
        fn AddAnnotation(s, app, kind: Str, x1: Float, y1: Float, x2: Float, y2: Float, text: Str) -> Int {
            let k = word::<AnnotationKind>(&kind, "ak")?;
            let a = s.annotations_mut().add();
            a.kind = k;
            (a.x1, a.y1, a.x2, a.y2, a.text) = (x1, y1, x2, y2, text);
            (s.annotations().len() - 1) as i64
        }
        fn ClearAnnotations(s, app) { s.annotations_mut().clear() }
        /// Shows the whole data again.
        fn ZoomFull(s, app) { s.zoom_full(app) }
        /// Undoes the last zoom.
        fn ZoomBack(s, app) { s.zoom_back(app) }
        /// Whether the view is zoomed in.
        fn IsZoomed(s, app) -> Bool { s.is_zoomed() }
        /// The data as text (tab separated).
        fn DataText(s, app) -> Str { s.data_text() }
        /// Puts the picture (PNG, SVG) and the data on the clipboard.
        fn CopyToClipboard(s, app) { s.copy_image_to_clipboard(app) }
        /// Writes a PNG (`dpi` 96: screen size; 300: print); "" or the error.
        fn SavePng(s, app, path: Str, dpi: Int) -> Str { s.save_png(&path, dpi.clamp(24, 1200) as u32).err().unwrap_or_default() }
        /// Writes an SVG; "" or the error.
        fn SaveSvg(s, app, path: Str) -> Str { s.save_svg(app, &path).err().unwrap_or_default() }
        /// Writes a PDF; "" or the error.
        fn SavePdf(s, app, path: Str) -> Str { s.save_pdf(&path).err().unwrap_or_default() }
    }
}

ccl::reflect_methods! {
    impl ChartToolset : ccl::methods::COMPONENT {
        /// Adds a tool: `kind` (`zoomdrag`, `zoomwheel`, `pandrag`, `panwheel`, `datapointhint`, `crosshair`, `datacursor`, `select`, `legendtoggle`, `reset`), the mouse `button` (`left`, `right`, `middle`) and keys held (`ctrl`, `shift`, `alt`, joined by spaces or empty); its index.
        fn AddTool(s, app, kind: Str, button: Str, keys: Str) -> Int {
            let k = word::<ChartToolKind>(&kind, "ct")?;
            let b = word::<MouseButton>(&button, "mb")?;
            let mut held = Vec::new();
            for t in keys.split(|c: char| c.is_whitespace() || c == ',').filter(|t| !t.is_empty()) {
                held.push(word::<ShiftKey>(t, "ss")?);
            }
            s.add(k, b, ShiftState::of(&held)) as i64
        }
        fn ClearTools(s, app) { s.tools_mut().clear() }
        /// The usual tools: left drag zooms, right drag pans, the wheel zooms, hints.
        fn UseStandard(s, app) { *s.tools_mut() = ChartToolset::standard().tools().clone(); }
        /// `UseStandard` plus a crosshair, legend toggle, double click reset, Ctrl+click data cursors and Shift+drag selection.
        fn UseScientific(s, app) { *s.tools_mut() = ChartToolset::scientific().tools().clone(); }
    }
}
