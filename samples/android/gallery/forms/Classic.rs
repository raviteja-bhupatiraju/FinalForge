//! Event handlers of ClassicPage (Classic.rfm).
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
    pub ClassicPage in "Classic.rfm" {
        Section1: Panel,
        MdText1001: ccl::material::MdText,
        Button1002: Button,
        BitBtn1003: ccl::buttons::BitBtn,
        Label1004: Label,
        StaticText1005: ccl::stdctrls::StaticText,
        LinkLabel1006: ccl::markuplabel::LinkLabel,
        Section2: Panel,
        MdText2001: ccl::material::MdText,
        Edit2002: Edit,
        MaskEdit2003: ccl::maskedit::MaskEdit,
        SpinEdit2004: ccl::spin::SpinEdit,
        Memo2005: Memo,
        Section3: Panel,
        MdText3001: ccl::material::MdText,
        CheckBox3002: CheckBox,
        RadioButton3003: RadioButton,
        ClassicCombo: ComboBox,
        ClassicList: ListBox,
        ClassicChecks: ccl::checklst::CheckListBox,
        RadioGroup3004: ccl::extctrls::RadioGroup,
        Section4: Panel,
        MdText4001: ccl::material::MdText,
        ProgressBar4002: ProgressBar,
        TrackBar4003: ccl::comctrls::TrackBar,
        ScrollBar4004: ccl::stdctrls::ScrollBar,
        DateTimePicker4005: ccl::calendar::DateTimePicker,
        MonthCalendar4006: ccl::calendar::MonthCalendar,
        Section5: Panel,
        MdText5001: ccl::material::MdText,
        GroupBox5002: GroupBox,
        ClassicPages: PageControl,
        Section6: Panel,
        MdText6001: ccl::material::MdText,
        ClassicGrid: StringGrid,
        ClassicTree: TreeView,
        ClassicListView: ccl::comctrls::ListView,
    }
}

#[ccl::handlers]
impl ClassicPage {
    /// Handles `OnCreate` (`ClassicCreate` in the form).
    fn classic_create(&mut self, sender: &mut Form) {
        // OnCreate runs once, when the form is made: fills the lists of this page.
        for s in ["Alpha", "Beta", "Gamma"] {
            self.ClassicCombo().items_mut().add(s);
        }
        self.ClassicCombo().set_item_index(0);
        for s in ["Mercury", "Venus", "Earth", "Mars", "Jupiter", "Saturn"] {
            self.ClassicList().items_mut().add(s);
        }
        let grid = self.ClassicGrid();
        for (c, t) in ["Name", "Role", "Year"].iter().enumerate() {
            grid.set_cell(c, 0, *t);
        }
        for (r, row) in [
            ["Ada", "Programmer", "1843"],
            ["Grace", "Admiral", "1952"],
            ["Alan", "Logician", "1936"],
            ["Edsger", "Theorist", "1968"],
        ]
        .iter()
        .enumerate()
        {
            for (c, t) in row.iter().enumerate() {
                grid.set_cell(c, r + 1, *t);
            }
        }
        for (c, w) in [92, 132, 92].into_iter().enumerate() {
            grid.set_col_width(c, w);
        }
        let list = self.ClassicListView();
        list.add_column("Name", 150);
        list.add_column("Kind", 90);
        list.add_column("Size", 70);
        for (name, kind, size) in [
            ("main.rs", "Rust", "4 KB"),
            ("lib.rs", "Rust", "12 KB"),
            ("Cargo.toml", "TOML", "1 KB"),
            ("README.md", "Markdown", "3 KB"),
        ] {
            list.add_item(ccl::comctrls::ListItem {
                caption: name.to_string(),
                sub_items: vec![kind.to_string(), size.to_string()],
                ..Default::default()
            });
        }
        let nodes = self.ClassicTree().items_mut();
        let src = nodes.add(None, "src");
        nodes.add(Some(src), "lib.rs");
        nodes.add(Some(src), "main.rs");
        let docs = nodes.add(None, "docs");
        nodes.add(Some(docs), "guide.md");
        nodes.add(None, "Cargo.toml");
    }
}

// Form revision: 3 (a link label with a link, grid column widths, a filled list view, a group box and tabs with content; full-width small controls).
