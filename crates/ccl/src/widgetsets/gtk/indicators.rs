//! Package E: a native `GtkProgressBar` in marquee style pulses (the
//! progress bar's idle repaints it every `MarqueeInterval` steps).  Error
//! and paused states have no GTK look; CCL-drawn bars show them.

use std::sync::OnceLock;

use super::*;
use crate::extctrls::{ProgressBarState, ProgressBarStyle};

struct IndicatorApi {
    gtk_progress_bar_pulse: unsafe extern "C" fn(P),
    gtk_progress_bar_set_pulse_step: unsafe extern "C" fn(P, f64),
    _libs: Vec<libloading::Library>,
}

static INDICATOR_API: OnceLock<Option<IndicatorApi>> = OnceLock::new();

fn iapi() -> Option<&'static IndicatorApi> {
    INDICATOR_API
        .get_or_init(|| {
            let libs = super::runtime::load_libraries().ok()?;
            let pulse = libs.iter().find_map(|l| {
                unsafe { l.get::<unsafe extern "C" fn(P)>(b"gtk_progress_bar_pulse\0") }
                    .ok()
                    .map(|s| *s)
            })?;
            let step = libs.iter().find_map(|l| {
                unsafe {
                    l.get::<unsafe extern "C" fn(P, f64)>(b"gtk_progress_bar_set_pulse_step\0")
                }
                .ok()
                .map(|s| *s)
            })?;
            Some(IndicatorApi {
                gtk_progress_bar_pulse: pulse,
                gtk_progress_bar_set_pulse_step: step,
                _libs: libs,
            })
        })
        .as_ref()
}

/// Pulses a marquee progress bar on each repaint its idle asks for.
pub(super) fn sync(app: &App, id: ComponentId, n: &Native, dirty: Dirty) {
    if n.kind != NativeKind::ProgressBar || !dirty.contains(Dirty::PAINT | Dirty::CONTENT) {
        return;
    }
    let Some(p) = app.get::<ProgressBar>(id) else {
        return;
    };
    if p.style != ProgressBarStyle::Marquee || p.state == ProgressBarState::Paused {
        return;
    }
    let Some(i) = iapi() else { return };
    unsafe {
        (i.gtk_progress_bar_set_pulse_step)(n.inner, 0.05);
        (i.gtk_progress_bar_pulse)(n.inner);
    }
}
