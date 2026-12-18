//! Event handlers of Form1 (unit1.rfm).

#![allow(unused_variables, unused_imports)]

use ccl::prelude::*;

ccl::form! {
    pub Form1 in "unit1.rfm" {
        HeaderPanel: Panel,
        OKButton: Button,
        CancelButton: Button,
    }
}

#[ccl::handlers]
impl Form1 {
    /// Handles `OnClick` (`OKButtonClick` in the form).
    fn ok_button_click(&mut self, sender: &mut Button) {
    }
}
