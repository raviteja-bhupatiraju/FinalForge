//! Package E's native parts: progress bar marquee and state, multi-line
//! buttons, check boxes with the box on the right.

use super::*;
use crate::extctrls::{ProgressBarState, ProgressBarStyle};

const PBS_MARQUEE: u32 = 0x08;
const PBM_SETMARQUEE: UINT = 0x0400 + 10;
const PBM_SETSTATE: UINT = 0x0400 + 16;
const PBST_NORMAL: usize = 1;
const PBST_ERROR: usize = 2;
const PBST_PAUSED: usize = 3;
const BS_MULTILINE: u32 = 0x2000;
const BS_LEFTTEXT: u32 = 0x20;

/// Extra window styles for a control about to be created.
pub(super) fn create_style(app: &App, id: ComponentId, kind: NativeKind) -> u32 {
    let wrap = |on: bool| if on { BS_MULTILINE } else { 0 };
    let left = |a: Alignment| {
        if a == Alignment::LeftJustify {
            BS_LEFTTEXT
        } else {
            0
        }
    };
    match kind {
        NativeKind::ProgressBar => app.get::<ProgressBar>(id).map_or(0, |p| {
            if p.style == ProgressBarStyle::Marquee {
                PBS_MARQUEE
            } else {
                0
            }
        }),
        NativeKind::Button => app
            .get::<crate::stdctrls::Button>(id)
            .map_or(0, |b| wrap(b.word_wrap)),
        NativeKind::CheckBox => app
            .get::<CheckBox>(id)
            .map_or(0, |b| wrap(b.word_wrap) | left(b.alignment)),
        NativeKind::RadioButton => app
            .get::<RadioButton>(id)
            .map_or(0, |b| wrap(b.word_wrap) | left(b.alignment)),
        _ => 0,
    }
}

/// Pushes a progress bar's marquee and state.
pub(super) unsafe fn sync_control(
    app: &App,
    id: ComponentId,
    hwnd: HWND,
    kind: NativeKind,
    dirty: Dirty,
) {
    if kind != NativeKind::ProgressBar || !dirty.contains(Dirty::CONTENT) {
        return;
    }
    let Some(p) = app.get::<ProgressBar>(id) else {
        return;
    };
    unsafe {
        if p.style == ProgressBarStyle::Marquee {
            let run = p.state != ProgressBarState::Paused;
            SendMessageW(
                hwnd,
                PBM_SETMARQUEE,
                run as usize,
                p.marquee_interval.max(1) as LPARAM,
            );
        }
        let state = match p.state {
            ProgressBarState::Normal => PBST_NORMAL,
            ProgressBarState::Error => PBST_ERROR,
            ProgressBarState::Paused => PBST_PAUSED,
        };
        SendMessageW(hwnd, PBM_SETSTATE, state, 0);
    }
}
