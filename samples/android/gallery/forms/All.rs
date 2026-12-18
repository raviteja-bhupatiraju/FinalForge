//! Event handlers of AllPage (All.rfm).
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
    pub AllPage in "All.rfm" {
        Section1: Panel,
        MdText1001: ccl::material::MdText,
        AvatarGroup1002: ccl::avatar::AvatarGroup,
        MdText1003: ccl::material::MdText,
        Bevel1004: ccl::extctrls::Bevel,
        MdText1005: ccl::material::MdText,
        ButtonGroup1006: ccl::buttongroup::ButtonGroup,
        MdText1007: ccl::material::MdText,
        ButtonPanel1008: ccl::buttonpanel::ButtonPanel,
        MdText1009: ccl::material::MdText,
        CalcEdit1010: ccl::calcedit::CalcEdit,
        Section2: Panel,
        MdText2001: ccl::material::MdText,
        CaptionPanel2002: ccl::captionpanel::CaptionPanel,
        MdText2003: ccl::material::MdText,
        Card2004: ccl::cardpanel::Card,
        MdText2005: ccl::material::MdText,
        CardPanel2006: ccl::cardpanel::CardPanel,
        MdText2007: ccl::material::MdText,
        CategoryButtons2008: ccl::buttongroup::CategoryButtons,
        MdText2009: ccl::material::MdText,
        CategoryPanel2010: ccl::categorypanel::CategoryPanel,
        Section3: Panel,
        MdText3001: ccl::material::MdText,
        CategoryPanelGroup3002: ccl::categorypanel::CategoryPanelGroup,
        MdText3003: ccl::material::MdText,
        CheckComboBox3004: ccl::comboex::CheckComboBox,
        MdText3005: ccl::material::MdText,
        CheckGroup3006: ccl::extctrls::CheckGroup,
        MdText3007: ccl::material::MdText,
        ChipGroup3008: ccl::chip::ChipGroup,
        MdText3009: ccl::material::MdText,
        ColorBox3010: ccl::colorbox::ColorBox,
        Section4: Panel,
        MdText4001: ccl::material::MdText,
        ColorButton4002: ccl::colorbutton::ColorButton,
        MdText4003: ccl::material::MdText,
        ColorListBox4004: ccl::colorbox::ColorListBox,
        MdText4005: ccl::material::MdText,
        ComboBoxEx4006: ccl::comboex::ComboBoxEx,
        MdText4007: ccl::material::MdText,
        ControlList4008: ccl::controllist::ControlList,
        MdText4009: ccl::material::MdText,
        DateEdit4010: ccl::dateedit::DateEdit,
        Section5: Panel,
        MdText5001: ccl::material::MdText,
        DirectoryEdit5002: ccl::editbtn::DirectoryEdit,
        MdText5003: ccl::material::MdText,
        DividerBevel5004: ccl::captionpanel::DividerBevel,
        MdText5005: ccl::material::MdText,
        DrawGrid5006: ccl::grids::DrawGrid,
        MdText5007: ccl::material::MdText,
        EditButton5008: ccl::editbtn::EditButton,
        MdText5009: ccl::material::MdText,
        EmbeddedFormPanel5010: ccl::embeddedform::EmbeddedFormPanel,
        Section6: Panel,
        MdText6001: ccl::material::MdText,
        ErrorControl6002: ccl::extra::errorindicator::ErrorMark,
        MdText6003: ccl::material::MdText,
        FileNameEdit6004: ccl::editbtn::FileNameEdit,
        MdText6005: ccl::material::MdText,
        FloatSpinEdit6006: ccl::spin::FloatSpinEdit,
        MdText6007: ccl::material::MdText,
        FlowPanel6008: ccl::panels::FlowPanel,
        MdText6009: ccl::material::MdText,
        Gantt6010: ccl::dashboard::gantt::Gantt,
        Section7: Panel,
        MdText7001: ccl::material::MdText,
        GridPanel7002: ccl::panels::GridPanel,
        MdText7003: ccl::material::MdText,
        GroupHeader7004: ccl::captionpanel::DividerBevel,
        MdText7005: ccl::material::MdText,
        HeaderControl7006: ccl::headerctrl::HeaderControl,
        MdText7007: ccl::material::MdText,
        HeatMap7008: ccl::dashboard::heatmap::HeatMap,
        MdText7009: ccl::material::MdText,
        HotKey7010: ccl::hotkey::HotKey,
        Section8: Panel,
        MdText8001: ccl::material::MdText,
        Image8002: ccl::extctrls::ImageControl,
        MdText8003: ccl::material::MdText,
        ImageListBox8004: ccl::comboex::ImageListBox,
        MdText8005: ccl::material::MdText,
        LabeledEdit8006: ccl::extctrls::LabeledEdit,
        MdText8007: ccl::material::MdText,
        ListFilterEdit8008: ccl::filteredit::ListFilterEdit,
        MdText8009: ccl::material::MdText,
        ListViewFilterEdit8010: ccl::filteredit::ListViewFilterEdit,
        Section9: Panel,
        MdText9001: ccl::material::MdText,
        MarkupLabel9002: ccl::markuplabel::MarkupLabel,
        MdText9003: ccl::material::MdText,
        NavigationPane9004: ccl::navpane::NavigationPane,
        MdText9005: ccl::material::MdText,
        NavPanePage9006: ccl::navpane::NavPanePage,
        MdText9007: ccl::material::MdText,
        Notebook9008: ccl::cardpanel::Notebook,
        MdText9009: ccl::material::MdText,
        Page9010: ccl::cardpanel::Page,
        Section10: Panel,
        MdText10001: ccl::material::MdText,
        PageList10002: ccl::pagelist::PageList,
        MdText10003: ccl::material::MdText,
        PageListTreeView10004: ccl::pagelist::PageListTreeView,
        MdText10005: ccl::material::MdText,
        PaintBox10006: ccl::extctrls::PaintBox,
        MdText10007: ccl::material::MdText,
        PairSplitter10008: ccl::pairsplitter::PairSplitter,
        MdText10009: ccl::material::MdText,
        PairSplitterSide10010: ccl::pairsplitter::PairSplitterSide,
        Section11: Panel,
        MdText11001: ccl::material::MdText,
        Panel11002: Panel,
        MdText11003: ccl::material::MdText,
        RichEdit11004: ccl::richedit::RichEdit,
        MdText11005: ccl::material::MdText,
        RollOut11006: ccl::categorypanel::CategoryPanel,
        MdText11007: ccl::material::MdText,
        ScrollBox11008: ScrollBox,
        MdText11009: ccl::material::MdText,
        Shape11010: ccl::extctrls::Shape,
        Section12: Panel,
        MdText12001: ccl::material::MdText,
        SkeletonPanel12002: ccl::skeleton::SkeletonPanel,
        MdText12003: ccl::material::MdText,
        SpeedButton12004: ccl::buttons::SpeedButton,
        MdText12005: ccl::material::MdText,
        Splitter12006: Splitter,
        MdText12007: ccl::material::MdText,
        SplitView12008: ccl::splitview::SplitView,
        MdText12009: ccl::material::MdText,
        StackPanel12010: ccl::pairsplitter::StackPanel,
        Section13: Panel,
        MdText13001: ccl::material::MdText,
        StatusBar13002: StatusBar,
        MdText13003: ccl::material::MdText,
        TabBar13004: ccl::tabbar::TabBar,
        MdText13005: ccl::material::MdText,
        TabControl13006: ccl::comctrls::TabControl,
        MdText13007: ccl::material::MdText,
        TabSet13008: ccl::tabbar::TabSet,
        MdText13009: ccl::material::MdText,
        TabSheet13010: TabSheet,
        Section14: Panel,
        MdText14001: ccl::material::MdText,
        TimeEdit14002: ccl::dateedit::TimeEdit,
        MdText14003: ccl::material::MdText,
        ToggleBox14004: ccl::buttons::ToggleBox,
        MdText14005: ccl::material::MdText,
        ToolBar14006: ToolBar,
        MdText14007: ccl::material::MdText,
        ToolButton14008: ToolButton,
        MdText14009: ccl::material::MdText,
        TreeFilterEdit14010: ccl::filteredit::TreeFilterEdit,
        Section15: Panel,
        MdText15001: ccl::material::MdText,
        UpDown15002: ccl::comctrls::UpDown,
        MdText15003: ccl::material::MdText,
        ValidateEdit15004: ccl::numberbox::ValidateEdit,
        MdText15005: ccl::material::MdText,
        ValueListEditor15006: ccl::valedit::ValueListEditor,
        MdText15007: ccl::material::MdText,
        WizardPage15008: ccl::wizard::WizardPage,
    }
}

#[ccl::handlers]
impl AllPage {}

/// Parts that mean nothing on their own, or need a service the gallery has none of: they stay in the form (the
/// designer shows every class) but are hidden here, with their label.
const NOT_ON_A_PHONE: &[&str] = &[
    // Pages of a container: shown inside NavigationPane, Notebook, PageList, CardPanel, TabControl and the wizard.
    "Card",
    "NavPanePage",
    "Page",
    "TabSheet",
    "WizardPage",
    "PairSplitterSide",
    // Drag bars of a split layout: nothing to split here.
    "Splitter",
    "SplitView",
    "PairSplitter",
    // Need a form to embed, a picture, an OnPaint handler, an error to flag or a data source (HeatMap), or are an
    // empty shimmer placeholder (SkeletonPanel).
    "EmbeddedFormPanel",
    "Image",
    "PaintBox",
    "ErrorControl",
    "HeatMap",
    "SkeletonPanel",
    // A tree that is the face of a PageList, and a lone tool button: shown with their owners.
    "PageListTreeView",
    "ToolButton",
    "SpeedButton",
];

/// What a control shows before anyone touches it: a checked item or two.
fn sample_values(app: &mut App, id: ComponentId, class: &str) {
    match class {
        "CheckComboBox" => {
            if let Some(c) = app.get_mut::<ccl::comboex::CheckComboBox>(id) {
                c.set_checked(0, true);
                c.set_checked(2, true);
            }
        }
        "TabBar" => {
            // A tab bar shows which tab is current.
            if let Some(t) = app.get_mut::<ccl::tabbar::TabBar>(id) {
                t.set_tab_index(0);
            }
        }
        _ => {}
    }
}

/// Lays the page out for a phone: the generated form put docked controls (`Align` of their class: Card, StatusBar,
/// ToolBar, Splitter...) at the section's edges and stacked everything on guessed positions, so the sections are
/// re-flowed here: every control is undocked, gets the column's width and a height that suits its class, and sits
/// under its label.  The sections' heights follow (`lib.rs` reads them afterwards).
pub fn arrange(app: &mut App, page: ComponentId) {
    let secs: Vec<ComponentId> = app
        .control(page)
        .map(|c| c.ctl().children().to_vec())
        .unwrap_or_default();
    for s in secs {
        let kids: Vec<ComponentId> = app
            .control(s)
            .map(|c| c.ctl().children().to_vec())
            .unwrap_or_default();
        let mut y = 6;
        // A label waits for its control: it goes away with it when the control is not shown.
        let mut label: Option<ComponentId> = None;
        for k in kids {
            let Some(c) = app.control_mut(k) else {
                continue;
            };
            let class = c.class_name();
            if class == "MdText" {
                c.ctl_mut().set_bounds(16, y, 328, 22);
                label = Some(k);
                y += 28;
                continue;
            }
            let t = c.ctl_mut();
            let hide = NOT_ON_A_PHONE.contains(&class);
            if hide {
                // (The label's room is given back.)
                y -= 28;
                t.set_visible(false);
                if let Some(l) = label.take() {
                    if let Some(l) = app.control_mut(l) {
                        l.ctl_mut().set_visible(false);
                    }
                }
                continue;
            }
            let t = app.control_mut(k).unwrap().ctl_mut();
            let docked = matches!(t.align(), Align::Client | Align::Left | Align::Right);
            let h = match class {
                "AvatarGroup" => 40,
                "Bevel" => 16,
                "StatusBar" => 28,
                // The Material strips are 48 dp high (the touch height).
                "TabBar" | "TabSet" | "HeaderControl" => 48,
                "Shape" => 96,
                "MarkupLabel" => 28,
                "ButtonGroup" => 48,
                "ChipGroup" | "CheckComboBox" => t.height().max(40),
                "CategoryButtons" => 200,
                "Notebook" | "PageList" => 150,
                "CardPanel" => 90,
                "CaptionPanel" => 110,
                "CheckGroup" | "ControlList" | "GridPanel" | "StackPanel" | "TabControl" => 130,
                "FlowPanel" => 56,
                "NavigationPane" => 220,
                "CategoryPanelGroup" => 330,
                "ImageListBox" => 120,
                "LabeledEdit" => 56,
                _ if docked => 140,
                _ => t.height().max(24),
            };
            t.set_align(Align::None);
            sample_values(app, k, class);
            let t = app.control_mut(k).unwrap().ctl_mut();
            // A label wait: its own label sits above the field of a LabeledEdit.
            if class == "LabeledEdit" {
                y += 18;
            }
            t.set_bounds(16, y, 328, h);
            y += h + 16;
            label = None;
        }
        // The section is as tall as what it holds (nothing: hidden).
        if let Some(c) = app.control_mut(s) {
            c.ctl_mut().set_height((y + 4).max(1));
        }
    }
}
