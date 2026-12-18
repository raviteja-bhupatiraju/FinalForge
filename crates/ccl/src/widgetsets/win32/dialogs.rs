//! Package H's native dialogs on Win32: the color dialog with custom
//! colors and options (`ColorDialog.CustomColors`, `Options`).

use super::canvas::colorref;
use super::ffi::*;
use super::{AppGuard, hwnd_of};
use crate::app::App;
use crate::dialogs::{ColorDialogOption, ColorDialogParams};
use crate::types::Color;

const CC_PREVENTFULLOPEN: u32 = 0x0000_0004;
const CC_SOLIDCOLOR: u32 = 0x0000_0080;
const CC_ANYCOLOR: u32 = 0x0000_0100;

fn color_of(v: u32) -> Color {
    Color::Rgb(
        (v & 0xFF) as u8,
        ((v >> 8) & 0xFF) as u8,
        ((v >> 16) & 0xFF) as u8,
    )
}

/// `ChooseColorW` with the custom colors in and out.
pub(super) fn color_dialog_ex(app: &App, params: &mut ColorDialogParams) -> Option<Color> {
    let _g = AppGuard::set(app);
    let mut custom = [0xFFFFFFu32; 16];
    for (slot, c) in custom.iter_mut().zip(params.custom_colors.iter()) {
        *slot = colorref(*c);
    }
    let owner = app
        .screen
        .active_form()
        .and_then(hwnd_of)
        .unwrap_or(std::ptr::null_mut());
    let o = params.options;
    let mut flags = CC_RGBINIT;
    if o.contains(ColorDialogOption::FullOpen) {
        flags |= CC_FULLOPEN;
    }
    if o.contains(ColorDialogOption::PreventFullOpen) {
        flags |= CC_PREVENTFULLOPEN;
    }
    if o.contains(ColorDialogOption::SolidColor) {
        flags |= CC_SOLIDCOLOR;
    }
    if o.contains(ColorDialogOption::AnyColor) {
        flags |= CC_ANYCOLOR;
    }
    let mut cc = CHOOSECOLORW {
        lStructSize: std::mem::size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: owner,
        hInstance: std::ptr::null_mut(),
        rgbResult: colorref(params.color),
        lpCustColors: custom.as_mut_ptr(),
        Flags: flags,
        lCustData: 0,
        lpfnHook: std::ptr::null(),
        lpTemplateName: std::ptr::null(),
    };
    let ok = unsafe { ChooseColorW(&mut cc) } != 0;
    // The custom colors change even when the dialog is canceled.
    params.custom_colors = custom.iter().map(|v| color_of(*v)).collect();
    ok.then(|| color_of(cc.rgbResult))
}
