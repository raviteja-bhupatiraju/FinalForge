//! Event handlers of DataPage (Data.rfm).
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
    pub DataPage in "Data.rfm" {
        Section1: Panel,
        MdText1001: ccl::material::MdText,
        KpiCard1002: ccl::dashboard::kpicard::KpiCard,
        KpiCard1003: ccl::dashboard::kpicard::KpiCard,
        Section2: Panel,
        MdText2001: ccl::material::MdText,
        Sparkline2002: ccl::dashboard::sparkline::Sparkline,
        Sparkline2003: ccl::dashboard::sparkline::Sparkline,
        Sparkline2004: ccl::dashboard::sparkline::Sparkline,
        Section3: Panel,
        MdText3001: ccl::material::MdText,
        RadialGauge3002: ccl::dashboard::gauge::RadialGauge,
        LinearGauge3003: ccl::dashboard::gauge::LinearGauge,
        Section4: Panel,
        MdText4001: ccl::material::MdText,
        FlameGraph4002: ccl::dashboard::flamegraph::FlameGraph,
    }
}

#[ccl::handlers]
impl DataPage {
    /// Handles `OnCreate`: the flame graph's data is set from code.
    fn form_create(&mut self, sender: &mut Form) {
        use ccl::dashboard::flamegraph::FlameFrame;
        let root = FlameFrame::with_total(
            "main",
            100.0,
            vec![
                FlameFrame::with_total(
                    "parse",
                    40.0,
                    vec![
                        FlameFrame::new("lex", 15.0),
                        FlameFrame::new("build tree", 20.0),
                    ],
                ),
                FlameFrame::with_total(
                    "layout",
                    35.0,
                    vec![
                        FlameFrame::new("measure", 20.0),
                        FlameFrame::new("place", 10.0),
                    ],
                ),
                FlameFrame::new("paint", 15.0),
            ],
        );
        self.FlameGraph4002().set_root(Some(root));
    }
}
