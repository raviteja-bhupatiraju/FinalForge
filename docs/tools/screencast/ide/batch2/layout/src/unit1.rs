//! Event handlers of Form1 (unit1.rfm).
//!
//! Final Forge adds a method here when you double-click an event;
//! the rest of the file is yours.  `#[ccl::handlers]` registers the
//! methods under the names the `.rfm` uses (`register(&mut
//! app.methods)`, before loading the form).

#![allow(unused_variables, unused_imports)]

use ccl::prelude::*;

ccl::form! {
    pub Form1 in "unit1.rfm" {}
}

#[ccl::handlers]
impl Form1 {
    /// Handles `OnCreate` (`Form1Create` in the form).
    fn form1_create(&mut self, sender: &mut Form) {
        // OnCreate runs once, when the form is created.  In Rust a property is set with its setter:
        // set_<property>(value), here the caption.
        sender.set_caption("Form1 - set by OnCreate");
    }
}
