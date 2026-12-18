//! The Charts package: `Chart` and its `ChartToolset`, aimed at scientific
//! applications first, with finance and business charts too.
//!
//! - [`chart`]: the control, its tools, hit-testing, live data and binding.
//! - [`model`]: series, axes, panes and annotations (streamed to `.rfm`).
//! - [`layout`], [`paint`]: the geometry and the drawing, on any `Canvas`.
//! - [`scale`]: ticks, transforms and number formats.
//! - [`numeric`]: decimation, splines, histograms, a least-squares fit.
//! - [`data`]: the columnar storage of a series.
//! - [`export`]: PNG, SVG, PDF and the clipboard.

#[allow(unused_imports)]
use ccl::types::EnumValue;

pub mod chart;
pub mod charttools;
pub mod data;
pub mod draw;
pub mod export;
pub mod layout;
pub mod look;
#[cfg(feature = "reflect-methods")]
mod methods;
pub mod model;
pub mod numeric;
pub mod paint;
pub mod scale;

pub use chart::{Chart, ChartClickArgs, ChartExtent, ChartPointArgs, ChartSelectionArgs};
pub use charttools::{ChartToolKind, ChartToolset};
pub use model::*;

/// The package's classes (what Final Forge and programs register).
pub fn register_classes(classes: &mut ccl::component::ClassRegistry) {
    classes.register::<chart::Chart>();
    charttools::register_classes(classes);
    ccl::event::register_args_type::<chart::ChartClickArgs>("ccl_charts::chart::ChartClickArgs");
    ccl::event::register_args_type::<chart::ChartPointArgs>("ccl_charts::chart::ChartPointArgs");
    ccl::event::register_args_type::<chart::ChartSelectionArgs>(
        "ccl_charts::chart::ChartSelectionArgs",
    );
    #[cfg(feature = "reflect-methods")]
    {
        ccl::methods::register_package_args::<chart::ChartClickArgs>();
        ccl::methods::register_package_args::<chart::ChartPointArgs>();
        ccl::methods::register_package_args::<chart::ChartSelectionArgs>();
    }
    ccl::reflect::register_key_props("Chart", &["Visible", "Title"]);
    ccl::access::set_class_accessible_info::<chart::Chart>(|c, _app, info| {
        if info.name.is_empty() {
            info.name = c.title().to_string();
        }
        if info.description.is_empty() {
            let s = c.summary();
            if !s.is_empty() {
                info.description = format!("Series: {s}");
            }
        }
        if let Some(r) = c.cursor_readout() {
            info.value = Some(r);
        }
    });
}

ccl::reflect_args! {
    "ChartClickArgs" => chart::ChartClickArgs {
        series: Int (series);
        index: Int (index);
        button: Int { get(a) a.button.ord(); set(a, v) if let Some(e) = ccl::methods::enum_ord(v) { a.button = e }; }
        x: Int (x);
        y: Int (y);
    }
}
ccl::reflect_args! {
    "ChartPointArgs" => chart::ChartPointArgs {
        series: Int (series);
        index: Int (index);
    }
}
ccl::reflect_args! {
    "ChartSelectionArgs" => chart::ChartSelectionArgs {
        count: Int (count);
        x_min: Float (x_min);
        x_max: Float (x_max);
        y_min: Float (y_min);
        y_max: Float (y_max);
    }
}
