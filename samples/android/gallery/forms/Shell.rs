//! Event handlers of ShellForm (Shell.rfm).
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
    pub ShellForm in "Shell.rfm" {
        AppBar: ccl::material::MdAppBar,
        Nav: ccl::material::MdNavBar,
        Stage: Panel,
    }
}

#[ccl::handlers]
impl ShellForm {}
