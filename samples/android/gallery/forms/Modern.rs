//! Event handlers of ModernPage (Modern.rfm).
//!
//! Final Forge adds a method here when you double-click an event;
//! the rest of the file is yours.  `#[ccl::handlers]` registers the
//! methods under the names the `.rfm` uses (`register(&mut
//! app.methods)`, before loading the form).

#![allow(unused_variables, unused_imports)]

use ccl::prelude::*;

ccl::form! {
    /// The form's components by their designer names (Final Forge keeps
    /// this list up to date): `self.Edit1()` is the control.
    pub ModernPage in "Modern.rfm" {
        Section1: Panel,
        MdText1001: ccl::material::MdText,
        Chip1: ccl::chip::Chip,
        Chip2: ccl::chip::Chip,
        Chip3: ccl::chip::Chip,
        Chip4: ccl::chip::Chip,
        Section2: Panel,
        MdText2001: ccl::material::MdText,
        InboxButton: ccl::material::MdButton,
        Badge1: ccl::badge::Badge,
        MdText2002: ccl::material::MdText,
        Avatar0: ccl::avatar::Avatar,
        Avatar1: ccl::avatar::Avatar,
        Avatar2: ccl::avatar::Avatar,
        Avatar3: ccl::avatar::Avatar,
        Section3: Panel,
        MdText3001: ccl::material::MdText,
        Rating3002: ccl::rating::Rating,
        MdText3003: ccl::material::MdText,
        Breadcrumb3004: ccl::breadcrumb::Breadcrumb,
        Section4: Panel,
        MdText4001: ccl::material::MdText,
        Stepper4002: ccl::stepper::Stepper,
        MdText4003: ccl::material::MdText,
        MdCard4004: ccl::material::MdCard,
        Skel1: ccl::skeleton::Skeleton,
        Skel2: ccl::skeleton::Skeleton,
        Section5: Panel,
        MdText5001: ccl::material::MdText,
        MdCard5002: ccl::material::MdCard,
        EmptyState500201: ccl::emptystate::EmptyState,
        Section6: Panel,
        MdText6001: ccl::material::MdText,
        ToggleSwitch6002: ccl::toggleswitch::ToggleSwitch,
        Busy1: ccl::activityindicator::ActivityIndicator,
        SearchBox6003: ccl::searchbox::SearchBox,
        NumberBox6004: ccl::numberbox::NumberBox,
    }
}

#[ccl::handlers]
impl ModernPage {}

// Form revision: 2 (touch-sized rows in the last sections).
