//! Event handlers of MaterialPage (Material.rfm).
//!
//! Final Forge adds a method here when you double-click an event;
//! the rest of the file is yours.  `#[ccl::handlers]` registers the
//! methods under the names the `.rfm` uses (`register(&mut
//! app.methods)`, before loading the form).

#![allow(unused_variables, unused_imports)]

use ccl::prelude::*;

// Material.rfm is embedded when this file is compiled (the macro does not track it): change this line with the form.
// Form revision: 5 (card actions at the end of the card; the elevated card takes the theme color).
ccl::form! {
    /// The form's components by their designer names (Final Forge keeps
    /// this list up to date): `self.Edit1()` is the control.
    pub MaterialPage in "Material.rfm" {
        Section1: Panel,
        MdText1001: ccl::material::MdText,
        Divider1: ccl::material::MdDivider,
        MdCard1002: ccl::material::MdCard,
        MdButton100201: ccl::material::MdButton,
        MdButton100202: ccl::material::MdButton,
        MdButton100203: ccl::material::MdButton,
        MdButton100204: ccl::material::MdButton,
        MdButton100205: ccl::material::MdButton,
        Section2: Panel,
        MdText2001: ccl::material::MdText,
        Fab1: ccl::material::MdFab,
        Fab2: ccl::material::MdFab,
        MdText2002: ccl::material::MdText,
        MdSegmented2003: ccl::material::MdSegmented,
        Section3: Panel,
        MdText3001: ccl::material::MdText,
        MdCard3002: ccl::material::MdCard,
        MdSwitch300201: ccl::material::MdSwitch,
        DarkSwitch: ccl::material::MdSwitch,
        MdCheck300202: ccl::material::MdCheck,
        MdCheck300203: ccl::material::MdCheck,
        MdRadio300204: ccl::material::MdRadio,
        MdRadio300205: ccl::material::MdRadio,
        MdRadio300206: ccl::material::MdRadio,
        Section4: Panel,
        MdText4001: ccl::material::MdText,
        MdSlider4002: ccl::material::MdSlider,
        MdText4003: ccl::material::MdText,
        MdProgress4004: ccl::material::MdProgress,
        MdProgress4005: ccl::material::MdProgress,
        Spin1: ccl::material::MdProgress,
        Spin2: ccl::material::MdProgress,
        Section5: Panel,
        MdText5001: ccl::material::MdText,
        MdTextField5002: ccl::material::MdTextField,
        MdTextField5003: ccl::material::MdTextField,
        MdTextField5004: ccl::material::MdTextField,
        Section6: Panel,
        MdText6001: ccl::material::MdText,
        MdCard6002: ccl::material::MdCard,
        MdText600201: ccl::material::MdText,
        MdText600202: ccl::material::MdText,
        MdButton600203: ccl::material::MdButton,
        MdCard6003: ccl::material::MdCard,
        MdText600301: ccl::material::MdText,
        MdText600302: ccl::material::MdText,
        Section7: Panel,
        MdText7001: ccl::material::MdText,
        MdCard7002: ccl::material::MdCard,
        MdListTile700201: ccl::material::MdListTile,
        MdListTile700202: ccl::material::MdListTile,
        MdListTile700203: ccl::material::MdListTile,
        MdListTile700204: ccl::material::MdListTile,
        MdListTile700205: ccl::material::MdListTile,
    }
}

#[ccl::handlers]
impl MaterialPage {
    /// Handles `OnChange` (`DarkSwitchChange` in the form).
    fn dark_switch_change(&mut self, sender: &mut ccl::material::MdSwitch) {
        // The page's theme switch (the app bar's moon does the same).
        crate::toggle_dark_theme(self);
    }
}
