//! Event handlers of GalleryForm (gallery_form.rfm).
//!
//! Final Forge adds a method here when you double-click an event;
//! the rest of the file is yours.  `#[ccl::handlers]` registers the
//! methods under the names the `.rfm` uses (`register(&mut
//! app.methods)`, before loading the form).

#![allow(unused_variables, unused_imports)]

use ccl::graphics::Canvas;
use ccl::prelude::*;
use ccl::reflect::Value;

ccl::form! {
    /// The form's components by their designer names (Final Forge keeps
    /// this list up to date): `self.Edit1()` is the control.
    pub GalleryForm in "gallery_form.rfm" {
        ImageList1: ImageList,
        MainMenu1: MainMenu,
        FileMenu: MenuItem,
        OpenItem: MenuItem,
        SaveItem: MenuItem,
        FileSep1: MenuItem,
        PageSetupItem: MenuItem,
        PreviewItem: MenuItem,
        PrintItem: MenuItem,
        FileSep2: MenuItem,
        ExitItem: MenuItem,
        EditMenu: MenuItem,
        FindItem: MenuItem,
        ReplaceItem: MenuItem,
        EditSep1: MenuItem,
        FontItem: MenuItem,
        ColorItem: MenuItem,
        HelpMenu: MenuItem,
        AboutItem: MenuItem,
        ActionList1: ActionList,
        GreetAction: Action,
        PopupMenu1: PopupMenu,
        ClearMemoItem: MenuItem,
        ResetMemoItem: MenuItem,
        ToolBar1: ToolBar,
        OpenTool: ToolButton,
        SaveTool: ToolButton,
        ToolSep1: ToolButton,
        FontTool: ToolButton,
        ColorTool: ToolButton,
        ToolSep2: ToolButton,
        PreviewTool: ToolButton,
        PrintTool: ToolButton,
        ToolSep3: ToolButton,
        FindTool: ToolButton,
        AboutTool: ToolButton,
        TitleBand: Panel,
        AppTitle: Label,
        AppSubtitle: Label,
        GallerySearch: ccl::searchbox::SearchBox,
        StatusBar1: StatusBar,
        Pages: PageControl,
        CategoryTab0: TabSheet,
        SubPages0: PageControl,
        CategoryTab1: TabSheet,
        SubPages1: PageControl,
        CategoryTab2: TabSheet,
        SubPages2: PageControl,
        CategoryTab3: TabSheet,
        SubPages3: PageControl,
        CategoryTab4: TabSheet,
        SubPages4: PageControl,
        CategoryTab5: TabSheet,
        SubPages5: PageControl,
        CategoryTab6: TabSheet,
        SubPages6: PageControl,
        CategoryTab7: TabSheet,
        SubPages7: PageControl,
        CategoryTab8: TabSheet,
        SubPages8: PageControl,
        CategoryTab9: TabSheet,
        SubPages9: PageControl,
        CategoryTab10: TabSheet,
        SubPages10: PageControl,
        CategoryTab11: TabSheet,
        SubPages11: PageControl,
        StandardPage: TabSheet,
        StandardPageHeader: Panel,
        StandardPageTitle: Label,
        StandardPageInfo: Label,
        StandardPageClasses: Label,
        StandardLeft: Panel,
        StandardRight: Panel,
        ChoiceGroup: GroupBox,
        ToggleBox1: ccl::buttons::ToggleBox,
        CheckBox1: CheckBox,
        RadioButton1: RadioButton,
        RadioButton2: RadioButton,
        RadioGroup1: ccl::extctrls::RadioGroup,
        CheckGroup1: ccl::extctrls::CheckGroup,
        TextGroup: GroupBox,
        NameRow: Panel,
        NameLabel: Label,
        GreetButton: Button,
        NameEdit: Edit,
        Memo1: Memo,
        PanelGroup: GroupBox,
        Panel1: Panel,
        Panel2: Panel,
        ListGroup: GroupBox,
        ListSide: Panel,
        ComboLabel: Label,
        ComboBox1: ComboBox,
        ScrollLabel: Label,
        ScrollBar1: ccl::stdctrls::ScrollBar,
        ListMain: Panel,
        ListLabel: Label,
        ListBox1: ListBox,
        ButtonsPage: TabSheet,
        ButtonsPageHeader: Panel,
        ButtonsPageTitle: Label,
        ButtonsPageInfo: Label,
        ButtonsPageClasses: Label,
        ButtonsLeft: Panel,
        ButtonsRight: Panel,
        ButtonGroupBox: GroupBox,
        BitBtn1: ccl::buttons::BitBtn,
        BitBtn2: ccl::buttons::BitBtn,
        SpeedButton1: ccl::buttons::SpeedButton,
        ColorButtonLabel: Label,
        ColorButton1: ccl::colorbutton::ColorButton,
        SpecialEditGroup: GroupBox,
        LabeledEdit1: ccl::extctrls::LabeledEdit,
        PhoneLabel: Label,
        PhoneEdit: ccl::maskedit::MaskEdit,
        NumberLabel: Label,
        NumberBox1: ccl::numberbox::NumberBox,
        SearchLabel: Label,
        SearchBox1: ccl::searchbox::SearchBox,
        LabelGroup: GroupBox,
        StaticText1: ccl::stdctrls::StaticText,
        LinkLabel1: ccl::markuplabel::LinkLabel,
        MarkupLabel1: ccl::markuplabel::MarkupLabel,
        BigLabel: Label,
        KindGroup: GroupBox,
        KindBtn1: ccl::buttons::BitBtn,
        KindBtn2: ccl::buttons::BitBtn,
        KindBtn3: ccl::buttons::BitBtn,
        KindBtn4: ccl::buttons::BitBtn,
        KindBtn5: ccl::buttons::BitBtn,
        KindBtn6: ccl::buttons::BitBtn,
        SwitchGroup: GroupBox,
        ToggleSwitch1: ccl::toggleswitch::ToggleSwitch,
        ActivityIndicator1: ccl::activityindicator::ActivityIndicator,
        SwitchLabel: Label,
        StateGroup: GroupBox,
        DefaultButton: Button,
        DisabledButton: Button,
        TriStateCheck: CheckBox,
        ModernPage: TabSheet,
        ModernPageHeader: Panel,
        ModernPageTitle: Label,
        ModernPageInfo: Label,
        ModernPageClasses: Label,
        ModernLeft: Panel,
        ModernRight: Panel,
        ChipsGroup: GroupBox,
        ChipGroup1: ccl::chip::ChipGroup,
        Chip1: ccl::chip::Chip,
        Chip2: ccl::chip::Chip,
        PeopleGroup: GroupBox,
        InboxButton: Button,
        Badge1: ccl::badge::Badge,
        Avatar1: ccl::avatar::Avatar,
        Avatar2: ccl::avatar::Avatar,
        AvatarGroup1: ccl::avatar::AvatarGroup,
        Rating1: ccl::rating::Rating,
        RatingLabel: Label,
        EmptyGroup: GroupBox,
        EmptyState1: ccl::emptystate::EmptyState,
        StepperGroup: GroupBox,
        Stepper1: ccl::stepper::Stepper,
        StepBackButton: Button,
        StepNextButton: Button,
        BreadcrumbGroup: GroupBox,
        Breadcrumb1: ccl::breadcrumb::Breadcrumb,
        BreadcrumbLabel: Label,
        SkeletonGroup: GroupBox,
        ReloadButton: Button,
        SkeletonLabel: Label,
        SkeletonPanel1: ccl::skeleton::SkeletonPanel,
        Avatar3: ccl::avatar::Avatar,
        PostTitle: Label,
        PostDate: Label,
        PostText: Label,
        Skeleton1: ccl::skeleton::Skeleton,
        Skeleton2: ccl::skeleton::Skeleton,
        SkeletonTimer: Timer,
        CommandPalette1: ccl::cmdpalette::CommandPalette,
        EditorsPage: TabSheet,
        EditorsPageHeader: Panel,
        EditorsPageTitle: Label,
        EditorsPageInfo: Label,
        EditorsPageClasses: Label,
        EditorsRow: Panel,
        NumberGroup: GroupBox,
        SpinLabel: Label,
        SpinEdit1: ccl::spin::SpinEdit,
        FloatSpinLabel: Label,
        FloatSpinEdit1: ccl::spin::FloatSpinEdit,
        CalcEditLabel: Label,
        CalcEdit1: ccl::calcedit::CalcEdit,
        DateEditLabel: Label,
        DateEdit1: ccl::dateedit::DateEdit,
        TimeEditLabel: Label,
        TimeEdit1: ccl::dateedit::TimeEdit,
        ValidateEditLabel: Label,
        ValidateEdit1: ccl::numberbox::ValidateEdit,
        DomainUpDownLabel: Label,
        DomainUpDown1: ccl::domainupdown::DomainUpDown,
        ChoiceEditGroup: GroupBox,
        EditButtonLabel: Label,
        EditButton1: ccl::editbtn::EditButton,
        FileNameLabel: Label,
        FileNameEdit1: ccl::editbtn::FileNameEdit,
        DirectoryLabel: Label,
        DirectoryEdit1: ccl::editbtn::DirectoryEdit,
        HotKeyLabel: Label,
        HotKey1: ccl::hotkey::HotKey,
        ComboExLabel: Label,
        ComboBoxEx1: ccl::comboex::ComboBoxEx,
        CheckComboLabel: Label,
        CheckComboBox1: ccl::comboex::CheckComboBox,
        EditorNotes: GroupBox,
        EditorNotesLabel: Label,
        ListsPage: TabSheet,
        ListsPageHeader: Panel,
        ListsPageTitle: Label,
        ListsPageInfo: Label,
        ListsPageClasses: Label,
        ListsTopRow: Panel,
        CheckListGroup: GroupBox,
        CheckListBox1: ccl::checklst::CheckListBox,
        ColorListGroup: GroupBox,
        ColorBox1: ccl::colorbox::ColorBox,
        ColorPreview: ccl::extctrls::Shape,
        ColorListBox1: ccl::colorbox::ColorListBox,
        ImageListGroup: GroupBox,
        ImageListBox1: ccl::comboex::ImageListBox,
        ListsBottomRow: Panel,
        FilterListGroup: GroupBox,
        ListFilterEdit1: ccl::filteredit::ListFilterEdit,
        FilteredList: ListBox,
        FilterViewGroup: GroupBox,
        ListViewFilterEdit1: ccl::filteredit::ListViewFilterEdit,
        FilteredListView: ccl::comctrls::ListView,
        FilterTreeGroup: GroupBox,
        TreeFilterEdit1: ccl::filteredit::TreeFilterEdit,
        FilteredTree: TreeView,
        GridsPage: TabSheet,
        GridsPageHeader: Panel,
        GridsPageTitle: Label,
        GridsPageInfo: Label,
        GridsPageClasses: Label,
        GridsTopRow: Panel,
        StringGridGroup: GroupBox,
        StringGrid1: StringGrid,
        ValueListGroup: GroupBox,
        ValueListEditor1: ccl::valedit::ValueListEditor,
        GridExtrasGroup: GroupBox,
        StringGrid2: StringGrid,
        DrawGridGroup: GroupBox,
        DrawGrid1: ccl::grids::DrawGrid,
        CommonPage: TabSheet,
        CommonPageHeader: Panel,
        CommonPageTitle: Label,
        CommonPageInfo: Label,
        CommonPageClasses: Label,
        CommonLeft: Panel,
        CommonRight: Panel,
        SliderGroup: GroupBox,
        TrackLabel: Label,
        TrackBar1: ccl::comctrls::TrackBar,
        ProgressLabel: Label,
        ProgressBar1: ProgressBar,
        UpDownLabel: Label,
        UpDownEdit: Edit,
        UpDown1: ccl::comctrls::UpDown,
        TabControlGroup: GroupBox,
        TabControl1: ccl::comctrls::TabControl,
        TabLabel: Label,
        TreeGroup: GroupBox,
        TreeView1: TreeView,
        DateGroup: GroupBox,
        DatePickLabel: Label,
        DateTimePicker1: ccl::calendar::DateTimePicker,
        TimePickLabel: Label,
        TimePicker1: ccl::calendar::DateTimePicker,
        MonthCalendar1: ccl::calendar::MonthCalendar,
        ListViewGroup: GroupBox,
        HeaderControl1: ccl::headerctrl::HeaderControl,
        ListView1: ccl::comctrls::ListView,
        LayoutPage: TabSheet,
        LayoutPageHeader: Panel,
        LayoutPageTitle: Label,
        LayoutPageInfo: Label,
        LayoutPageClasses: Label,
        LayoutLeft: Panel,
        LayoutRight: Panel,
        FlowGroup: GroupBox,
        FlowPanel1: ccl::panels::FlowPanel,
        FlowButton1: Button,
        FlowButton2: Button,
        FlowButton3: Button,
        FlowButton4: Button,
        FlowButton5: Button,
        FlowButton6: Button,
        FlowButton7: Button,
        GridPanelGroup: GroupBox,
        GridPanel1: ccl::panels::GridPanel,
        CellLabel1: Label,
        CellLabel2: Label,
        CellLabel3: Label,
        CellLabel4: Label,
        CellLabel5: Label,
        CellLabel6: Label,
        UniformGridGroup: GroupBox,
        UniformGrid1: ccl::uniformgrid::UniformGrid,
        UniformButton1: Button,
        UniformButton2: Button,
        UniformButton3: Button,
        UniformButton4: Button,
        UniformButton5: Button,
        UniformButton6: Button,
        StackGroup: GroupBox,
        StackPanel1: ccl::pairsplitter::StackPanel,
        StackButton1: Button,
        StackButton2: Button,
        StackButton3: Button,
        PairGroup: GroupBox,
        PairSplitter1: ccl::pairsplitter::PairSplitter,
        PairSplitterSide1: ccl::pairsplitter::PairSplitterSide,
        PairSplitterSide2: ccl::pairsplitter::PairSplitterSide,
        PairLabel1: Label,
        PairLabel2: Label,
        SplitterGroup: GroupBox,
        SplitterHost: Panel,
        SplitLeft: Panel,
        Splitter1: Splitter,
        SplitClient: Panel,
        ViewboxGroup: GroupBox,
        Viewbox1: ccl::viewbox::Viewbox,
        ViewboxPanel: Panel,
        ViewboxLabel: Label,
        ViewboxButton: Button,
        ScrollBoxGroup: GroupBox,
        ScrollBox1: ScrollBox,
        ScrollItem1: Label,
        ScrollItem2: Label,
        ScrollItem3: Label,
        ScrollItem4: Label,
        ScrollItem5: Label,
        ScrollItem6: Label,
        ScrollItem7: Label,
        ScrollItem8: Label,
        ScrollItem9: Label,
        ScrollItem10: Label,
        ScrollItem11: Label,
        ScrollItem12: Label,
        ContainersPage: TabSheet,
        ContainersPageHeader: Panel,
        ContainersPageTitle: Label,
        ContainersPageInfo: Label,
        ContainersPageClasses: Label,
        ContainersTopRow: Panel,
        SplitViewGroup: GroupBox,
        SplitView1: ccl::splitview::SplitView,
        SplitLabel: Label,
        SplitViewButton: Button,
        CardGroup: GroupBox,
        CardPanel1: ccl::cardpanel::CardPanel,
        Card1: ccl::cardpanel::Card,
        CardLabel1: Label,
        Card2: ccl::cardpanel::Card,
        CardLabel2: Label,
        NextCardButton: Button,
        NotebookGroup: GroupBox,
        Notebook1: ccl::cardpanel::Notebook,
        NotebookPage1: ccl::cardpanel::Page,
        NotebookLabel1: Label,
        NotebookPage2: ccl::cardpanel::Page,
        NotebookLabel2: Label,
        NextPageButton: Button,
        ContainersBottomRow: Panel,
        CategoryGroup: GroupBox,
        CategoryPanelGroup1: ccl::categorypanel::CategoryPanelGroup,
        CategoryPanel1: ccl::categorypanel::CategoryPanel,
        CategoryCheck1: CheckBox,
        CategoryCheck2: CheckBox,
        CategoryPanel2: ccl::categorypanel::CategoryPanel,
        CategoryCheck3: CheckBox,
        CategoryCheck4: CheckBox,
        CaptionGroup: GroupBox,
        CaptionPanel1: ccl::captionpanel::CaptionPanel,
        CaptionLabel: Label,
        ShowCaptionPanelButton: Button,
        DividerBevel1: ccl::captionpanel::DividerBevel,
        DividerLabel: Label,
        ControlListGroup: GroupBox,
        ControlList1: ccl::controllist::ControlList,
        ItemLabel: Label,
        NavigationPage: TabSheet,
        NavigationPageHeader: Panel,
        NavigationPageTitle: Label,
        NavigationPageInfo: Label,
        NavigationPageClasses: Label,
        NavigationTopRow: Panel,
        TabBarGroup: GroupBox,
        TabBar1: ccl::tabbar::TabBar,
        TabBarLabel: Label,
        TabSetGroup: GroupBox,
        TabSet1: ccl::tabbar::TabSet,
        TabSetLabel: Label,
        NavigationBottomRow: Panel,
        NavPaneGroup: GroupBox,
        NavigationPane1: ccl::navpane::NavigationPane,
        NavPanePage1: ccl::navpane::NavPanePage,
        NavLabel1: Label,
        NavPanePage2: ccl::navpane::NavPanePage,
        NavLabel2: Label,
        NavPanePage3: ccl::navpane::NavPanePage,
        NavLabel3: Label,
        PageListGroup: GroupBox,
        PageListTreeView1: ccl::pagelist::PageListTreeView,
        PageList1: ccl::pagelist::PageList,
        SettingsPage1: ccl::cardpanel::Page,
        SettingsLabel1: Label,
        SettingsPage2: ccl::cardpanel::Page,
        SettingsLabel2: Label,
        SettingsPage3: ccl::cardpanel::Page,
        SettingsLabel3: Label,
        WizardGroup: GroupBox,
        Wizard1: ccl::wizard::Wizard,
        WizardPage1: ccl::wizard::WizardPage,
        WizardLabel1: Label,
        WizardPage2: ccl::wizard::WizardPage,
        WizardLabel2: Label,
        WizardPage3: ccl::wizard::WizardPage,
        WizardLabel3: Label,
        CommandPage: TabSheet,
        CommandPageHeader: Panel,
        CommandPageTitle: Label,
        CommandPageInfo: Label,
        CommandPageClasses: Label,
        CommandTopRow: Panel,
        ButtonGroupGroup: GroupBox,
        ButtonGroup1: ccl::buttongroup::ButtonGroup,
        ButtonPanelGroup: GroupBox,
        ButtonPanelLabel: Label,
        ButtonPanel1: ccl::buttonpanel::ButtonPanel,
        CommandBottomRow: Panel,
        CategoryButtonsGroup: GroupBox,
        CategoryButtons1: ccl::buttongroup::CategoryButtons,
        EmbeddedGroup: GroupBox,
        EmbeddedFormPanel1: ccl::embeddedform::EmbeddedFormPanel,
        TextPage: TabSheet,
        TextPageHeader: Panel,
        TextPageTitle: Label,
        TextPageInfo: Label,
        TextPageClasses: Label,
        RichEditGroup: GroupBox,
        RichEdit1: ccl::richedit::RichEdit,
        LogViewGroup: GroupBox,
        LogView1: ccl::logview::LogView,
        CodeEditGroup: GroupBox,
        CodeEdit1: ccl::extra::codeedit::CodeEdit,
        MarkdownPage: TabSheet,
        MarkdownPageHeader: Panel,
        MarkdownPageTitle: Label,
        MarkdownPageInfo: Label,
        MarkdownPageClasses: Label,
        MarkdownGroup: GroupBox,
        MarkdownEdit: ccl::extra::codeedit::CodeEdit,
        DiffGroup: GroupBox,
        DiffEdit: ccl::extra::codeedit::CodeEdit,
        DataPage: TabSheet,
        DataPageHeader: Panel,
        DataPageTitle: Label,
        DataPageInfo: Label,
        DataPageClasses: Label,
        People: ccl::db::csv::CSVDataSet,
        PeopleSource: ccl::db::DataSource,
        FieldList: ccl::db::memory::MemDataSet,
        FieldListSource: ccl::db::DataSource,
        DataSetExporter1: ccl::db::export::DataSetExporter,
        PeopleObjects: ccl::binding::source::BindingSource,
        PeopleObjectSet: ccl::db::objectset::ObjectDataSet,
        NameBinding: ccl::binding::binding::Binding,
        PeopleListBinding: ccl::binding::listbind::ListBinding,
        DataControlGroup: GroupBox,
        DataEditLabel: Label,
        DataEdit: Edit,
        LookupLabel: Label,
        DBLookupComboBox1: ccl::db::lookup::DBLookupComboBox,
        LookupListLabel: Label,
        DBLookupListBox1: ccl::db::lookup::DBLookupListBox,
        RadioFieldLabel: Label,
        DBRadioGroup1: ccl::db::controls::DBRadioGroup,
        GridGroup: GroupBox,
        NavigatorRow: Panel,
        DBNavigator1: ccl::db::navigator::DBNavigator,
        DBGrid1: ccl::db::grid::DBGrid,
        SqlPage: TabSheet,
        SqlPageHeader: Panel,
        SqlPageTitle: Label,
        SqlPageInfo: Label,
        SqlPageClasses: Label,
        GalleryDb: ccl::db::sqlite::SQLiteConnection,
        OrdersTable: ccl::db::sqlite::SQLiteTable,
        TotalsQuery: ccl::db::sqlite::SQLiteQuery,
        OrdersSource: ccl::db::DataSource,
        TotalsSource: ccl::db::DataSource,
        TotalsGroup: GroupBox,
        TotalsRow: Panel,
        AddOrderButton: Button,
        TotalsGrid: ccl::db::grid::DBGrid,
        OrdersGroup: GroupBox,
        OrdersRow: Panel,
        OrdersNavigator: ccl::db::navigator::DBNavigator,
        OrdersGrid: ccl::db::grid::DBGrid,
        BindingsPage: TabSheet,
        BindingsPageHeader: Panel,
        BindingsPageTitle: Label,
        BindingsPageInfo: Label,
        BindingsPageClasses: Label,
        Products: ccl::db::memory::MemDataSet,
        ProductsSource: ccl::db::DataSource,
        BindingsRow: Panel,
        AnyPropertyGroup: GroupBox,
        VolumeTrackLabel: Label,
        VolumeTrack: ccl::comctrls::TrackBar,
        VolumeLabel: Label,
        VolumeBar: ProgressBar,
        TrackEnabledCheck: CheckBox,
        AnyPropertyNote: Label,
        BindVolumeLabelCaption: ccl::binding::binding::Binding,
        BindVolumeBarPosition: ccl::binding::binding::Binding,
        BindVolumeTrackEnabled: ccl::binding::binding::Binding,
        FieldsGroup: GroupBox,
        ProductsNavigator: ccl::db::navigator::DBNavigator,
        ProductNameLabel: Label,
        ProductNameEdit: Edit,
        ProductQtyLabel: Label,
        ProductQtyEdit: ccl::spin::SpinEdit,
        ProductInStockCheck: CheckBox,
        ProductSummaryCaption: Label,
        ProductSummaryLabel: Label,
        FieldsNote: Label,
        BindProductNameEditText: ccl::binding::binding::Binding,
        BindProductQtyEditValue: ccl::binding::binding::Binding,
        BindProductInStockCheckChecked: ccl::binding::binding::Binding,
        BindProductSummaryLabelCaption: ccl::binding::binding::Binding,
        ProductListGroup: GroupBox,
        ProductList: ListBox,
        ProductViewGroup: GroupBox,
        ProductView: ccl::comctrls::ListView,
        ProductListBinding: ccl::binding::listbind::ListBinding,
        ProductViewBinding: ccl::binding::listbind::ListBinding,
        ChartPage: TabSheet,
        ChartPageHeader: Panel,
        ChartPageTitle: Label,
        ChartPageInfo: Label,
        ChartPageClasses: Label,
        ChartsPackageGroup: GroupBox,
        ChartsEmptyState: ccl::emptystate::EmptyState,
        DashboardPage: TabSheet,
        DashboardPageHeader: Panel,
        DashboardPageTitle: Label,
        DashboardPageInfo: Label,
        DashboardPageClasses: Label,
        KpiRow: Panel,
        RevenueCard: ccl::dashboard::kpicard::KpiCard,
        UsersCard: ccl::dashboard::kpicard::KpiCard,
        ConversionCard: ccl::dashboard::kpicard::KpiCard,
        LatencyCard: ccl::dashboard::kpicard::KpiCard,
        MiddleRow: Panel,
        HealthCard: Panel,
        HealthCardTitle: Label,
        CpuGauge: ccl::dashboard::gauge::RadialGauge,
        MemoryGauge: ccl::dashboard::gauge::LinearGauge,
        DiskGauge: ccl::dashboard::gauge::LinearGauge,
        QueueGauge: ccl::dashboard::gauge::LinearGauge,
        RegionsCard: Panel,
        RegionsCardTitle: Label,
        OrdersCard: Panel,
        OrdersCardTitle: Label,
        OrdersHeatMap: ccl::dashboard::heatmap::HeatMap,
        NorthAmericaLabel: Label,
        NorthAmericaTrend: ccl::dashboard::sparkline::Sparkline,
        NorthAmericaTotal: Label,
        EuropeLabel: Label,
        EuropeTrend: ccl::dashboard::sparkline::Sparkline,
        EuropeTotal: Label,
        AsiaPacificLabel: Label,
        AsiaPacificTrend: ccl::dashboard::sparkline::Sparkline,
        AsiaPacificTotal: Label,
        LatinAmericaLabel: Label,
        LatinAmericaTrend: ccl::dashboard::sparkline::Sparkline,
        LatinAmericaTotal: Label,
        PlanCard: Panel,
        PlanCardTitle: Label,
        ReleasePlan: ccl::dashboard::gantt::Gantt,
        DialogsPage: TabSheet,
        DialogsPageHeader: Panel,
        DialogsPageTitle: Label,
        DialogsPageInfo: Label,
        DialogsPageClasses: Label,
        DialogsColumn1: Panel,
        FileDialogGroup: GroupBox,
        OpenDialog1: OpenDialog,
        OpenDialogButton: Button,
        SaveDialog1: SaveDialog,
        SaveDialogButton: Button,
        SelectDirectoryDialog1: ccl::dialogs::SelectDirectoryDialog,
        SelectDirectoryDialogButton: Button,
        TextDialogGroup: GroupBox,
        ColorDialog1: ColorDialog,
        ColorDialogButton: Button,
        FontDialog1: ccl::extdlgs::FontDialog,
        FontDialogButton: Button,
        FindDialog1: ccl::extdlgs::FindDialog,
        FindDialogButton: Button,
        ReplaceDialog1: ccl::extdlgs::ReplaceDialog,
        ReplaceDialogButton: Button,
        PrintDialogGroup: GroupBox,
        PrintDialog1: ccl::extdlgs::PrintDialog,
        PrintDialogButton: Button,
        PrinterSetupDialog1: ccl::extdlgs::PrinterSetupDialog,
        PrinterSetupDialogButton: Button,
        PageSetupDialog1: ccl::extdlgs::PageSetupDialog,
        PageSetupDialogButton: Button,
        PreviewButton: Button,
        PrintDocument1: ccl::printdoc::PrintDocument,
        PrintDocumentButton: Button,
        DialogsColumn2: Panel,
        MessageDialogGroup: GroupBox,
        MessageButton: Button,
        TaskDialog1: ccl::extdlgs::TaskDialog,
        TaskDialogButton: Button,
        DSADialog1: ccl::extra::dsadialog::DSADialog,
        DSADialogButton: Button,
        LoginDialog1: ccl::extra::logindialog::LoginDialog,
        LoginDialogButton: Button,
        PickerDialogGroup: GroupBox,
        CalendarDialog1: ccl::dateedit::CalendarDialog,
        CalendarDialogButton: Button,
        CalculatorDialog1: ccl::calcedit::CalculatorDialog,
        CalculatorDialogButton: Button,
        DualListDialog1: ccl::extra::duallist::DualListDialog,
        DualListDialogButton: Button,
        ProgressDialog1: ccl::extra::progressdlg::ProgressDialog,
        ProgressDialogButton: Button,
        ResultGroup: GroupBox,
        DialogResult: Label,
        DialogMemo: Memo,
        ActionsPage: TabSheet,
        ActionsPageHeader: Panel,
        ActionsPageTitle: Label,
        ActionsPageInfo: Label,
        ActionsPageClasses: Label,
        StdActionList: ActionList,
        ActionsTopRow: Panel,
        EditActionsGroup: GroupBox,
        EditActionBar: ToolBar,
        EditCut1: Action,
        EditActionTool1: ToolButton,
        EditCopy1: Action,
        EditActionTool2: ToolButton,
        EditPaste1: Action,
        EditActionTool3: ToolButton,
        EditSelectAll1: Action,
        EditActionTool4: ToolButton,
        EditUndo1: Action,
        EditActionTool5: ToolButton,
        EditRedo1: Action,
        EditActionTool6: ToolButton,
        EditDelete1: Action,
        EditActionTool7: ToolButton,
        ActionMemo: Memo,
        ListActionsGroup: GroupBox,
        ListActionBar: ToolBar,
        ActionListBox: ListBox,
        ActionTabs: ccl::comctrls::TabControl,
        ListControlSelectAll1: Action,
        ListActionTool1: ToolButton,
        ListControlCopySelection1: Action,
        ListActionTool2: ToolButton,
        ListControlDeleteSelection1: Action,
        ListActionTool3: ToolButton,
        PreviousTab1: Action,
        ListActionTool4: ToolButton,
        NextTab1: Action,
        ListActionTool5: ToolButton,
        FileActionsGroup: GroupBox,
        FileActionBar: ToolBar,
        FileOpen1: Action,
        FileActionTool1: ToolButton,
        FileSaveAs1: Action,
        FileActionTool2: ToolButton,
        SearchFind1: Action,
        FileActionTool3: ToolButton,
        SearchFindNext1: Action,
        FileActionTool4: ToolButton,
        SearchReplace1: Action,
        FileActionTool5: ToolButton,
        ColorSelect1: Action,
        FileActionTool6: ToolButton,
        BrowseURL1: Action,
        FileActionTool7: ToolButton,
        FileExit1: Action,
        FileActionTool8: ToolButton,
        SayCommand: Action,
        SayButton: Button,
        SayLabel: Label,
        WindowActionsGroup: GroupBox,
        WindowActionsNote: Label,
        SystemPage: TabSheet,
        SystemPageHeader: Panel,
        SystemPageTitle: Label,
        SystemPageInfo: Label,
        SystemPageClasses: Label,
        Timer1: Timer,
        IdleTimer1: ccl::extra::idletimer::IdleTimer,
        SystemTopRow: Panel,
        TimerGroup: GroupBox,
        ClockLabel: Label,
        IdleLabel: Label,
        TrayIcon1: TrayIcon,
        BalloonHint1: ccl::balloonhint::BalloonHint,
        DesktopAlert1: ccl::notifier::DesktopAlert,
        PopupNotifier1: ccl::notifier::PopupNotifier,
        NotifyGroup: GroupBox,
        TrayCheck: CheckBox,
        Toast1: ccl::toast::Toast,
        BalloonButton: Button,
        AlertButton: Button,
        NotifierButton: Button,
        ToastButton: Button,
        ApplicationEvents1: ccl::appevents::components::ApplicationEvents,
        ApplicationProperties1: ccl::appevents::components::ApplicationProperties,
        ClipboardMonitor1: ccl::clipboard::monitor::ClipboardMonitor,
        Thread1: ccl::extra::thread::ThreadComponent,
        Process1: ccl::extra::process::Process,
        ChangeNotify1: ccl::extra::changenotify::ChangeNotify,
        AppInstances1: ccl::extra::instances::AppInstances,
        MRUManager1: ccl::extra::mru::MRUManager,
        SearchFiles1: ccl::extra::searchfiles::SearchFiles,
        StrHolder1: ccl::extra::strholder::StrHolder,
        MultiStringHolder1: ccl::extra::strholder::MultiStringHolder,
        UndoStack1: ccl::undo::UndoStack,
        AppSettings1: ccl::settings::AppSettings,
        AppLifecycle1: ccl::lifecycle::AppLifecycle,
        HelpProvider1: ccl::helpprovider::HelpProvider,
        ServicesGroup: GroupBox,
        AnimatedBar: ProgressBar,
        Animator1: ccl::animation::Animator,
        ServicesList: ccl::comctrls::ListView,
        ValidationPage: TabSheet,
        ValidationPageHeader: Panel,
        ValidationPageTitle: Label,
        ValidationPageInfo: Label,
        ValidationPageClasses: Label,
        ValidationRow: Panel,
        ValidatorGroup: GroupBox,
        AgeLabel: Label,
        AgeEdit: Edit,
        EmailLabel: Label,
        EmailEdit: Edit,
        RepeatLabel: Label,
        EmailAgainEdit: Edit,
        EvenLabel: Label,
        EvenEdit: Edit,
        ValidateButton: Button,
        ValidationLabel: Label,
        ValidationSummary1: ccl::extra::validators::ValidationSummary,
        ErrorIndicator1: ccl::extra::errorindicator::ErrorIndicator,
        Validators1: ccl::extra::validators::Validators,
        AgeRequired: ccl::extra::validators::RequiredFieldValidator,
        AgeRange: ccl::extra::validators::RangeValidator,
        EmailPattern: ccl::extra::validators::RegularExpressionValidator,
        EvenCheck: ccl::extra::validators::CustomValidator,
        EmailRepeated: ccl::extra::validators::ControlsCompareValidator,
        EvenNotZero: ccl::extra::validators::CompareValidator,
        IniFileStorage1: ccl::extra::appstorage::IniFileStorage,
        XMLStorage1: ccl::extra::xmlstorage::XmlStorage,
        JSONStorage1: ccl::extra::jsonstorage::JsonStorage,
        AppStorage1: ccl::extra::appstorage::AppStorage,
        FormStorage1: ccl::extra::formplacement::FormStorage,
        StorageGroup: GroupBox,
        StorageLabel: Label,
        ErrorListGroup: GroupBox,
        ValidationSummaryList1: ccl::validation::summary::ValidationSummaryList,
        PropertyGridGroup: GroupBox,
        PropertyGrid1: ccl::propgrid::PropertyGrid,
        GraphicsPage: TabSheet,
        GraphicsPageHeader: Panel,
        GraphicsPageTitle: Label,
        GraphicsPageInfo: Label,
        GraphicsPageClasses: Label,
        ShapeGroup: GroupBox,
        Shape1: ccl::extctrls::Shape,
        Shape1Label: Label,
        Shape2: ccl::extctrls::Shape,
        Shape2Label: Label,
        Shape3: ccl::extctrls::Shape,
        Shape3Label: Label,
        Shape4: ccl::extctrls::Shape,
        Shape4Label: Label,
        Shape5: ccl::extctrls::Shape,
        Shape5Label: Label,
        Shape6: ccl::extctrls::Shape,
        Shape6Label: Label,
        GraphicsRow: Panel,
        PaintBoxGroup: GroupBox,
        PaintBox1: ccl::extctrls::PaintBox,
        ImageGroup: GroupBox,
        ImageRow: Panel,
        Image1: ccl::extctrls::ImageControl,
        ImageLabel: Label,
        Bevel1: ccl::extctrls::Bevel,
        Bevel2: ccl::extctrls::Bevel,
        BevelLabel: Label,
        MediaPage: TabSheet,
        MediaPageHeader: Panel,
        MediaPageTitle: Label,
        MediaPageInfo: Label,
        MediaPageClasses: Label,
        MediaLeft: Panel,
        MediaRight: Panel,
        AnimGroup: GroupBox,
        ApngImage: ccl::extctrls::ImageControl,
        ApngImageLabel: Label,
        WebPImage: ccl::extctrls::ImageControl,
        WebPImageLabel: Label,
        AnimPauseButton: Button,
        AnimLabel: Label,
        LottieGroup: GroupBox,
        LottieView1: ccl::lottie::LottieView,
        LottiePauseButton: Button,
        LottieLabel: Label,
        VideoGroup: GroupBox,
        VideoLabel: Label,
        MediaPlayer1: ccl::media::MediaPlayer,
        WebPage: TabSheet,
        WebPageHeader: Panel,
        WebPageTitle: Label,
        WebPageInfo: Label,
        WebPageClasses: Label,
        WebViewGroup: GroupBox,
        WebView1: ccl::webview::WebView,
        PreviewGroup: GroupBox,
        PreviewRow: Panel,
        RedrawPreviewButton: Button,
        PreviewLabel: Label,
        PrintPreview1: ccl::printpreview::PrintPreview,
        ThemePage: TabSheet,
        ThemePageHeader: Panel,
        ThemePageTitle: Label,
        ThemePageInfo: Label,
        ThemePageClasses: Label,
        StyleGroupBox: GroupBox,
        ThemeStyleGroup: ccl::extctrls::RadioGroup,
        ThemeActive: Label,
        ThemeNote: Label,
        SampleGroupBox: GroupBox,
        SampleLeft: Panel,
        SampleRight: Panel,
        ThemeLabel: Label,
        ThemeEdit: Edit,
        ThemeButton: Button,
        ThemeCheck: CheckBox,
        ThemeCheckOff: CheckBox,
        ThemeRadio1: RadioButton,
        ThemeRadio2: RadioButton,
        ThemeCombo: ComboBox,
        ThemeProgress: ProgressBar,
        ThemeTrack: ccl::comctrls::TrackBar,
        ThemeSwitch: ccl::toggleswitch::ToggleSwitch,
        ThemeList: ListBox,
        LookPage: TabSheet,
        LookPageHeader: Panel,
        LookPageTitle: Label,
        LookPageInfo: Label,
        LookPageClasses: Label,
        LookTopRow: Panel,
        BackdropBox: GroupBox,
        BackdropGroup: ccl::extctrls::RadioGroup,
        BackdropNote: Label,
        TitleBarBox: GroupBox,
        TitleBarGroup: ccl::extctrls::RadioGroup,
        AccentCaptionCheck: CheckBox,
        CornersCombo: ComboBox,
        AccentBox: GroupBox,
        AccentSwatch: ccl::extctrls::Shape,
        AccentLabel: Label,
        AccentButton: Button,
        LookBottomRow: Panel,
        TransitionBox: GroupBox,
        TransitionLabel: Label,
        TransitionCombo: ComboBox,
        LookNextButton: Button,
        TransitionNote: Label,
        LookCards: ccl::cardpanel::CardPanel,
        LookCard1: ccl::cardpanel::Card,
        LookCardTitle1: Label,
        LookCardText1: Label,
        LookCard2: ccl::cardpanel::Card,
        LookCardTitle2: Label,
        LookCardText2: Label,
        LookCard3: ccl::cardpanel::Card,
        LookCardTitle3: Label,
        LookCardText3: Label,
        AccessPage: TabSheet,
        AccessPageHeader: Panel,
        AccessPageTitle: Label,
        AccessPageInfo: Label,
        AccessPageClasses: Label,
        AccessTopRow: Panel,
        AccessNamesGroup: GroupBox,
        AccessNameLabel: Label,
        AccessNameEdit: Edit,
        AccessSaveButton: Button,
        AccessSwitch: ccl::toggleswitch::ToggleSwitch,
        AccessCheck: CheckBox,
        AccessNote: Label,
        CultureGroup: GroupBox,
        CultureLabel: Label,
        CultureCombo: ComboBox,
        CultureNumberCaption: Label,
        CultureNumber: Label,
        CultureMoneyCaption: Label,
        CultureMoney: Label,
        CultureDateCaption: Label,
        CultureDate: Label,
        CultureGreetingCaption: Label,
        CultureGreeting: Label,
        AccessBottomRow: Panel,
        BidiGroup: GroupBox,
        BidiPanel: Panel,
        BidiLabel: Label,
        BidiEdit: Edit,
        BidiCheck: CheckBox,
        BidiList: ListBox,
        PackagesPage: TabSheet,
        PackagesPageHeader: Panel,
        PackagesPageTitle: Label,
        PackagesPageInfo: Label,
        PackagesPageClasses: Label,
        PackageHowGroup: GroupBox,
        PackageHowLabel: Label,
        PackageClassesGroup: GroupBox,
        PackageClassesList: ccl::comctrls::ListView,
    }
}

#[ccl::handlers]
impl GalleryForm {
    /// Handles `OnCreate`.
    fn form_create(&mut self, sender: &mut Form) {
        // The image list: the palette's own glyphs (a designer would load
        // a bitmap); the toolbar, the menus and the page tree show them.
        for name in [
            "open",
            "save",
            "FontDialog",
            "ColorDialog",
            "PrintDialog",
            "PrintPreview",
            "search",
            "TaskDialog",
            "folder",
            "ReplaceDialog",
            "PageSetupDialog",
            "copy",
        ] {
            // The first 12 are command glyphs, the rest dialog glyphs.
            if name.chars().next().is_some_and(char::is_lowercase) {
                self.ImageList1().add_command_glyph(name);
            } else {
                self.ImageList1().add_class_glyph(name);
            }
        }
        // The grid's cells, the paint box's drawing, the rich text, the print
        // preview and the CSV file are set up in code.
        let grid = self.StringGrid1();
        let days = ["", "Mon", "Tue", "Wed", "Thu", "Fri"];
        for (c, d) in days.iter().enumerate() {
            grid.set_cell(c, 0, *d);
        }
        for r in 1..6 {
            grid.set_cell(0, r, format!("Week {r}"));
            for c in 1..6 {
                grid.set_cell(c, r, (r * c * 3).to_string());
            }
        }
        self.PaintBox1().on_paint = Some(std::rc::Rc::new(
            |c: &mut dyn Canvas, info: &ccl::controls::PaintInfo| {
                let r = info.client;
                let bands = 6;
                for i in 0..bands {
                    let color = [
                        Color::Rgb(31, 119, 180),
                        Color::Rgb(255, 127, 14),
                        Color::Rgb(44, 160, 44),
                        Color::Rgb(214, 39, 40),
                        Color::Rgb(148, 103, 189),
                        Color::Rgb(140, 86, 75),
                    ][i as usize];
                    c.fill_rect(
                        Rect::new(
                            r.left + i * r.width() / bands,
                            r.top,
                            r.left + (i + 1) * r.width() / bands,
                            r.bottom,
                        ),
                        color,
                    );
                }
                let big = Font {
                    size: 18,
                    ..info.font.clone()
                }
                .with_style(FontStyle::Bold);
                c.text_rect(
                    r,
                    "Drawn by OnPaint",
                    &big,
                    Color::WHITE,
                    Alignment::Center,
                    TextLayout::Center,
                );
            },
        ));
        self.RichEdit1().load_rtf(SAMPLE_RTF);
        // A folder of this run's own: two galleries at once must not replace each other's files.
        let dir = std::env::temp_dir().join(format!("ccl-gallery-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let csv = dir.join("people.csv");
        let _ = std::fs::write(
            &csv,
            "Name,Born,Field\nAda Lovelace,1815,Mathematics\nAlan Turing,1912,Computing\nGrace Hopper,1906,Compilers\nNiklaus Wirth,1934,Pascal\nAnders Hejlsberg,1960,Delphi\n",
        );
        let people = self.controls().People;
        let _ = self
            .People()
            .set_prop("FileName", Value::Str(csv.display().to_string()));
        if let Err(e) = self.open_data_set(people) {
            self.status(&format!("The data page could not open its CSV file: {e}"));
        }
        // The SQL page: a SQLite file with some orders, a table and a query on it.
        let orders_db = dir.join("orders.db");
        let _ = std::fs::remove_file(&orders_db);
        let _ = self
            .GalleryDb()
            .set_prop("DatabaseName", Value::Str(orders_db.display().to_string()));
        let seed = "CREATE TABLE orders (id INTEGER PRIMARY KEY, customer TEXT, product TEXT, total REAL); INSERT INTO orders (customer, product, total) VALUES ('Harbor Foods', 'Tea', 42.5), ('Bluewater Traders', 'Coffee', 88.0), ('Harbor Foods', 'Sugar', 19.75), ('Cedar Ridge Co', 'Tea', 64.2), ('Juniper Supply', 'Cocoa', 31.0), ('Bluewater Traders', 'Tea', 27.4);";
        match self.GalleryDb().execute(seed) {
            Ok(_) => {
                let (table, query) = (self.controls().OrdersTable, self.controls().TotalsQuery);
                let _ = self.open_data_set(table);
                let _ = self.open_data_set(query);
            }
            Err(e) => self.status(&format!("The SQL page could not make its database: {e}")),
        }
        // The lookup list: a MemDataSet loaded from JSON.
        let json = dir.join("ccl-gallery-fields.json");
        let _ = std::fs::write(
            &json,
            r#"[{"Field":"Mathematics"},{"Field":"Computing"},{"Field":"Compilers"},{"Field":"Pascal"},{"Field":"Delphi"}]"#,
        );
        let fields = self.controls().FieldList;
        let _ = self
            .FieldList()
            .set_prop("FileName", Value::Str(json.display().to_string()));
        let _ = self.open_data_set(fields);
        // The bindings page: products in a MemDataSet loaded from JSON; the
        // bindings and list bindings show them in plain controls.
        let json = dir.join("ccl-gallery-products.json");
        let _ = std::fs::write(
            &json,
            r#"[{"Name":"Keyboard","Price":49.5,"Qty":12,"InStock":true},{"Name":"Mouse","Price":19.25,"Qty":40,"InStock":true},{"Name":"Monitor","Price":219.0,"Qty":0,"InStock":false},{"Name":"Docking station","Price":129.9,"Qty":5,"InStock":true},{"Name":"Webcam","Price":64.75,"Qty":0,"InStock":false}]"#,
        );
        let products = self.controls().Products;
        let _ = self
            .Products()
            .set_prop("FileName", Value::Str(json.display().to_string()));
        let _ = self.open_data_set(products);
        // The string grid extras: prices, links and progress.
        for (r, (price, site, done)) in [
            ("1234.5", "rust-lang.org", "10"),
            ("99", "lazarus-ide.org", "4"),
            ("15.25", "nim-lang.org", "7"),
            ("420", "ziglang.org", "2"),
        ]
        .iter()
        .enumerate()
        {
            let g = self.StringGrid2();
            g.set_cell(0, r + 1, &format!("Item {}", r + 1));
            g.set_cell(1, r + 1, *price);
            g.set_cell(2, r + 1, *site);
            g.set_cell(3, r + 1, *done);
        }
        // The log view: a few records.
        let log = self.controls().LogView1;
        self.with_taken_as::<ccl::logview::LogView, _>(log, |app, l| {
            use ccl::logview::LogLevel;
            l.add(app, LogLevel::Info, "gallery", "The gallery started");
            l.add(app, LogLevel::Debug, "gallery", "Pages built");
            l.add(
                app,
                LogLevel::Warning,
                "data",
                "The data page reads a CSV file from the temporary folder",
            );
            l.add(
                app,
                LogLevel::Error,
                "demo",
                "An error record, to show its color",
            );
        });
        // The page to start on: the first, or `--page N`; `--theme NAME` starts
        // in one of the theme switcher's styles.
        if let Some(theme) = std::env::args().skip_while(|a| a != "--theme").nth(1) {
            let sb = self.controls().StatusBar1;
            self.with_taken_as::<ccl::comctrls::StatusBar, _>(sb, |app, _| {
                set_gallery_style(app, &theme)
            });
        }
        let start = std::env::args()
            .skip_while(|a| a != "--page")
            .nth(1)
            .and_then(|n| n.parse::<usize>().ok())
            .unwrap_or(0);
        self.show_page(PAGES.get(start).unwrap_or(&PAGES[0]).1);
        self.show_culture(0);
        self.status("Welcome to the CCL component gallery.");
    }

    /// Handles `OnClick`.
    fn open_button_click(&mut self, sender: &mut dyn Component) {
        let d = self.controls().OpenDialog1;
        if self
            .with_taken_as::<OpenDialog, _>(d, |app, x| x.execute(app))
            .unwrap_or(false)
        {
            let f = self.OpenDialog1().file_name().to_string();
            self.result(&format!("Open: {f}"));
        }
    }

    /// Handles `OnClick`.
    fn save_button_click(&mut self, sender: &mut dyn Component) {
        let d = self.controls().SaveDialog1;
        if self
            .with_taken_as::<SaveDialog, _>(d, |app, x| x.execute(app))
            .unwrap_or(false)
        {
            let f = self.SaveDialog1().file_name().to_string();
            self.result(&format!("Save: {f}"));
        }
    }

    /// Handles `OnClick`.
    fn page_setup_button_click(&mut self, sender: &mut dyn Component) {
        let d = self.controls().PageSetupDialog1;
        if self
            .with_taken_as::<ccl::extdlgs::PageSetupDialog, _>(d, |app, x| x.execute(app))
            .unwrap_or(false)
        {
            let r = self.PageSetupDialog1().page_rect();
            self.result(&format!("The printable area: {r:?} (points)"));
        }
    }

    /// Handles `OnClick`.
    fn preview_button_click(&mut self, sender: &mut dyn Component) {
        self.print_page();
        match ccl::printers::preview_and_print(self) {
            Ok(choice) => self.result(&format!("Preview: {choice:?}")),
            Err(e) => self.result(&format!("Not printed: {e}")),
        }
    }

    /// Handles `OnClick`.
    fn print_button_click(&mut self, sender: &mut dyn Component) {
        let d = self.controls().PrintDialog1;
        if self
            .with_taken_as::<ccl::extdlgs::PrintDialog, _>(d, |app, x| x.execute(app))
            .unwrap_or(false)
        {
            self.print_page();
            match ccl::printers::printer(|p| p.end_doc()) {
                Ok(()) => self.result("Printed."),
                Err(e) => self.result(&format!("Not printed: {e}")),
            }
        }
    }

    /// Handles `OnClick`.
    fn exit_item_click(&mut self, sender: &mut MenuItem) {
        let form = self.controls().form;
        self.close_form(form);
    }

    /// Handles `OnClick`.
    fn find_button_click(&mut self, sender: &mut dyn Component) {
        let d = self.controls().FindDialog1;
        self.with_taken_as::<ccl::extdlgs::FindDialog, _>(d, |app, x| x.execute(app));
    }

    /// Handles `OnClick`.
    fn replace_button_click(&mut self, sender: &mut dyn Component) {
        let d = self.controls().ReplaceDialog1;
        self.with_taken_as::<ccl::extdlgs::ReplaceDialog, _>(d, |app, x| x.execute(app));
    }

    /// Handles `OnClick`.
    fn font_button_click(&mut self, sender: &mut dyn Component) {
        let font = self.DialogMemo().ctl().font().clone();
        self.FontDialog1().set_font(font);
        let d = self.controls().FontDialog1;
        if self
            .with_taken_as::<ccl::extdlgs::FontDialog, _>(d, |app, x| x.execute(app))
            .unwrap_or(false)
        {
            let f = self.FontDialog1().font().clone();
            self.result(&format!("Font: {} {}", f.name, f.size));
            self.DialogMemo().ctl_mut().set_font(f);
        }
    }

    /// Handles `OnClick`.
    fn color_button_click(&mut self, sender: &mut dyn Component) {
        let d = self.controls().ColorDialog1;
        if self
            .with_taken_as::<ColorDialog, _>(d, |app, x| x.execute(app))
            .unwrap_or(false)
        {
            let c = self.ColorDialog1().color();
            self.ColorBox1().set_selected(c);
            let _ = self.ColorPreview().set_prop("BrushColor", Value::Color(c));
            self.result(&format!("Color: {}", c.to_rfm()));
        }
    }

    /// Handles `OnClick`.
    fn about_item_click(&mut self, sender: &mut dyn Component) {
        self.show_message("The CCL Component Gallery\n\nEvery component of the Common Component Library on one form, made with Final Forge.");
    }

    /// Handles `OnExecute`.
    fn greet_action_execute(&mut self, sender: &mut Action) {
        let name = self.NameEdit().text().to_string();
        self.show_message(&format!("Hello, {name}! (An action, run by a button.)"));
    }

    /// Handles `OnClick`.
    fn clear_memo_item_click(&mut self, sender: &mut MenuItem) {
        self.Memo1().set_text("");
        self.status("Popup menu: the memo is cleared.");
    }

    /// Handles `OnClick`.
    fn reset_memo_item_click(&mut self, sender: &mut MenuItem) {
        self.Memo1().set_text(&MEMO_TEXT.join("\n"));
        self.status("Popup menu: the memo's text is back.");
    }

    /// Handles `OnInvokeSearch`.
    fn gallery_search_invoke_search(&mut self, sender: &mut ccl::searchbox::SearchBox) {
        let q = sender
            .get_prop("Text")
            .map(|v| v.to_text())
            .unwrap_or_default();
        let q = q.trim();
        if q.is_empty() {
            return;
        }
        if let Some(page) = find_in_gallery(q) {
            self.show_page(page);
            self.status(&format!("{q}: on the {page} page."));
        } else {
            self.status(&format!("Nothing in the gallery is called {q:?}."));
        }
    }

    /// Handles `OnChange`.
    fn pages_change(&mut self, sender: &mut PageControl) {
        self.page_changed();
    }

    /// Handles `OnChange`.
    fn sub_pages_change(&mut self, sender: &mut PageControl) {
        self.page_changed();
    }

    /// Handles `OnClick`.
    fn toggle_box1_click(&mut self, sender: &mut ccl::buttons::ToggleBox) {
        let down = matches!(sender.get_prop("Checked"), Some(Value::Bool(true)));
        self.status(if down {
            "Toggle box: down."
        } else {
            "Toggle box: up."
        });
    }

    /// Handles `OnClick`.
    fn check_box1_click(&mut self, sender: &mut CheckBox) {
        let on = sender.checked();
        let _ = self.Memo1().set_prop("WordWrap", Value::Bool(on));
        self.status(if on {
            "Check box: the memo wraps its lines."
        } else {
            "Check box: the memo scrolls sideways."
        });
    }

    /// Handles `OnClick`.
    fn radio_button_click(&mut self, sender: &mut RadioButton) {
        let t = match sender.get_prop("Caption") {
            Some(Value::Str(s)) => s.replace('&', ""),
            _ => String::new(),
        };
        self.status(&format!("Radio button: {t}"));
    }

    /// Handles `OnSelectionChanged`.
    fn radio_group1_selection_changed(&mut self, sender: &mut ccl::extctrls::RadioGroup) {
        let t = match sender.get_prop("ItemIndex") {
            Some(Value::Int(i)) => ["Red", "Green", "Blue"]
                .get(i as usize)
                .copied()
                .unwrap_or("none"),
            _ => "none",
        };
        self.status(&format!("Radio group: {t}"));
    }

    /// Handles `OnItemClick`.
    fn check_group1_item_click(
        &mut self,
        sender: &mut ccl::extctrls::CheckGroup,
        args: &mut ccl::extctrls::ItemClickArgs,
    ) {
        self.status(&format!("Check group: item {} changed.", args.index + 1));
    }

    /// Handles `OnChange`.
    fn name_edit_change(&mut self, sender: &mut Edit) {
        let t = sender.text().to_string();
        self.status(&format!("Edit: {t}"));
    }

    /// Handles `OnSelect`.
    fn combo_box1_select(&mut self, sender: &mut ComboBox) {
        let t = sender.selected_text().unwrap_or_default().to_string();
        self.status(&format!("Combo box: {t}"));
    }

    /// Handles `OnChange`.
    fn scroll_bar1_change(&mut self, sender: &mut ccl::stdctrls::ScrollBar) {
        let p = sender.position();
        self.ScrollLabel().set_caption(format!("Scroll bar: {p}"));
        self.status(&format!("Scroll bar: {p}"));
    }

    /// Handles `OnClick`.
    fn list_box1_click(&mut self, sender: &mut ListBox) {
        let t = sender.selected_text().unwrap_or_default().to_string();
        self.status(&format!("List box: {t}"));
    }

    /// Handles `OnClick`.
    fn bit_btn1_click(&mut self, sender: &mut ccl::buttons::BitBtn) {
        self.status("A bitmap button: Kind = bkOK gives the glyph and the caption.");
    }

    /// Handles `OnClick`.
    fn bit_btn2_click(&mut self, sender: &mut ccl::buttons::BitBtn) {
        self.status("A bitmap button: Kind = bkCancel.");
    }

    /// Handles `OnClick`.
    fn speed_button1_click(&mut self, sender: &mut ccl::buttons::SpeedButton) {
        self.status("A flat speed button: no focus, a frame when the mouse is over it.");
    }

    /// Handles `OnColorChanged`.
    fn color_button1_color_changed(&mut self, sender: &mut ccl::colorbutton::ColorButton) {
        let c = sender.get_prop("ButtonColor");
        self.status(&format!("Color button: {c:?}"));
    }

    /// Handles `OnChange`.
    fn phone_edit_change(&mut self, sender: &mut ccl::maskedit::MaskEdit) {
        let t = sender.edit_text();
        let done = if sender.is_complete() {
            " (complete)"
        } else {
            ""
        };
        self.status(&format!("Phone: {t}{done}"));
    }

    /// Handles `OnChangeValue`.
    fn number_box1_change_value(&mut self, sender: &mut ccl::numberbox::NumberBox) {
        let v = sender.get_prop("Value");
        self.status(&format!("Number box: {v:?}"));
    }

    /// Handles `OnInvokeSearch`.
    fn search_box1_invoke_search(&mut self, sender: &mut ccl::searchbox::SearchBox) {
        let t = sender.get_prop("Text");
        self.status(&format!("Search for {t:?}"));
    }

    /// Handles `OnLinkClick`.
    fn link_label1_link_click(
        &mut self,
        sender: &mut ccl::markuplabel::LinkLabel,
        args: &mut ccl::markuplabel::LinkClickArgs,
    ) {
        self.status("A link of the link label was clicked.");
    }

    /// Handles `OnClick`.
    fn kind_btn_click(&mut self, sender: &mut ccl::buttons::BitBtn) {
        let t = sender
            .get_prop("Caption")
            .map(|v| v.to_text().replace('&', ""))
            .unwrap_or_default();
        self.status(&format!("Button kind: {t}"));
    }

    /// Handles `OnChange`.
    fn toggle_switch1_change(&mut self, sender: &mut ccl::toggleswitch::ToggleSwitch) {
        let on = matches!(sender.get_prop("State"), Some(Value::Ident(s)) if s == "tssOn");
        let _ = self
            .ActivityIndicator1()
            .set_prop("Animate", Value::Bool(on));
        self.status(if on {
            "Toggle switch: on; the indicator spins."
        } else {
            "Toggle switch: off."
        });
    }

    /// Handles `OnClick`.
    fn state_control_click(&mut self, sender: &mut dyn Component) {
        let t = sender
            .get_prop("Caption")
            .map(|v| v.to_text().replace('&', ""))
            .unwrap_or_default();
        self.status(&format!("{t}: clicked"));
    }

    /// Handles `OnSelectionChange`.
    fn chip_group1_selection_change(&mut self, sender: &mut ccl::chip::ChipGroup) {
        self.status(&format!("Chips: {}", sender.checked_captions().join(", ")));
    }

    /// Handles `OnChange`.
    fn chip1_change(&mut self, sender: &mut ccl::chip::Chip) {
        let on = matches!(sender.get_prop("Checked"), Some(Value::Bool(true)));
        self.status(if on {
            "Filter chip: on."
        } else {
            "Filter chip: off."
        });
    }

    /// Handles `OnClose`.
    fn chip2_close(&mut self, sender: &mut ccl::chip::Chip, args: &mut ccl::chip::ChipCloseArgs) {
        let _ = (sender, args);
        self.status("The chip was closed.");
    }

    /// Handles `OnClick`.
    fn inbox_button_click(&mut self, sender: &mut Button) {
        let n = match self.Badge1().get_prop("Count") {
            Some(Value::Int(n)) => n,
            _ => 0,
        };
        let _ = self.Badge1().set_prop("Count", Value::Int(n + 1));
        self.status(&format!("Badge: {} unread messages", n + 1));
    }

    /// Handles `OnChange`.
    fn rating1_change(&mut self, sender: &mut ccl::rating::Rating) {
        self.status(&format!("Rating: {}", sender.value_text()));
    }

    /// Handles `OnAction`.
    fn empty_state1_action(&mut self, sender: &mut ccl::emptystate::EmptyState) {
        let _ = sender;
        self.status("Empty state: write a message.");
    }

    /// Handles `OnStepClick`.
    fn stepper1_step_click(
        &mut self,
        sender: &mut ccl::stepper::Stepper,
        args: &mut ccl::stepper::StepClickArgs,
    ) {
        let _ = sender;
        self.status(&format!("Stepper: step {}", args.index + 1));
    }

    /// Handles `OnClick`.
    fn step_back_button_click(&mut self, sender: &mut Button) {
        let i = match self.Stepper1().get_prop("CurrentStep") {
            Some(Value::Int(i)) => i,
            _ => 0,
        };
        let _ = self
            .Stepper1()
            .set_prop("CurrentStep", Value::Int((i - 1).max(0)));
    }

    /// Handles `OnClick`.
    fn step_next_button_click(&mut self, sender: &mut Button) {
        let i = match self.Stepper1().get_prop("CurrentStep") {
            Some(Value::Int(i)) => i,
            _ => 0,
        };
        let _ = self
            .Stepper1()
            .set_prop("CurrentStep", Value::Int((i + 1).min(4)));
    }

    /// Handles `OnItemClick`.
    fn breadcrumb1_item_click(
        &mut self,
        sender: &mut ccl::breadcrumb::Breadcrumb,
        args: &mut ccl::breadcrumb::BreadcrumbClickArgs,
    ) {
        let _ = sender;
        self.status(&format!("Breadcrumb: item {}", args.index + 1));
    }

    /// Handles `OnClick`.
    fn reload_button_click(&mut self, sender: &mut Button) {
        let _ = self.SkeletonPanel1().set_prop("Loading", Value::Bool(true));
        let _ = self.SkeletonTimer().set_prop("Enabled", Value::Bool(true));
        self.status("Loading...");
    }

    /// Handles `OnTimer`.
    fn skeleton_timer_timer(&mut self, sender: &mut Timer) {
        let _ = self.SkeletonTimer().set_prop("Enabled", Value::Bool(false));
        let _ = self
            .SkeletonPanel1()
            .set_prop("Loading", Value::Bool(false));
        self.status("Loaded.");
    }

    /// Handles `OnExecute`.
    fn command_palette1_execute(
        &mut self,
        sender: &mut ccl::cmdpalette::CommandPalette,
        args: &mut ccl::cmdpalette::PaletteExecuteArgs,
    ) {
        let _ = sender;
        match args.tag {
            2 => {
                let _ = self.SkeletonPanel1().set_prop("Loading", Value::Bool(true));
                let _ = self.SkeletonTimer().set_prop("Enabled", Value::Bool(true));
            }
            3 => self.show_message("The CCL Component Gallery\n\nEvery component of the Common Component Library on one form, made with Final Forge."),
            _ => self.status(&format!("Command palette: {}", args.caption)),
        }
    }

    /// Handles `OnAcceptValue`.
    fn calc_edit1_accept_value(
        &mut self,
        sender: &mut ccl::calcedit::CalcEdit,
        args: &mut ccl::calcedit::AcceptValueArgs,
    ) {
        self.status("Calc edit: a value was accepted.");
    }

    /// Handles `OnAcceptDate`.
    fn date_edit1_accept_date(
        &mut self,
        sender: &mut ccl::dateedit::DateEdit,
        args: &mut ccl::dateedit::AcceptDateArgs,
    ) {
        self.status("Date edit: a date was picked.");
    }

    /// Handles `OnSelectedItemChanged`.
    fn domain_up_down1_selected_item_changed(
        &mut self,
        sender: &mut ccl::domainupdown::DomainUpDown,
    ) {
        let t = sender.text().to_string();
        self.status(&format!("Domain up-down: {t}"));
    }

    /// Handles `OnButtonClick`.
    fn edit_button1_button_click(&mut self, sender: &mut ccl::editbtn::EditButton) {
        let t = sender.text().to_string();
        self.show_message(&format!("The edit button's text: {t}"));
    }

    /// Handles `OnItemChange`.
    fn check_combo_box1_item_change(
        &mut self,
        sender: &mut ccl::comboex::CheckComboBox,
        args: &mut ccl::comboex::CheckComboItemArgs,
    ) {
        self.status("Check combo box: an item was checked or cleared.");
    }

    /// Handles `OnClickCheck`.
    fn check_list_box1_click_check(
        &mut self,
        sender: &mut ccl::checklst::CheckListBox,
        args: &mut ccl::checklst::CheckItemArgs,
    ) {
        self.status("Check list box: an item was checked or cleared.");
    }

    /// Handles `OnChange`.
    fn color_box1_change(&mut self, sender: &mut ccl::colorbox::ColorBox) {
        let c = sender.selected();
        let _ = self.ColorPreview().set_prop("BrushColor", Value::Color(c));
        self.status(&format!("Color box: {}", c.to_rfm()));
    }

    /// Handles `OnChange`.
    fn color_list_box1_change(&mut self, sender: &mut ccl::colorbox::ColorListBox) {
        let c = sender.selected();
        let _ = self.ColorPreview().set_prop("BrushColor", Value::Color(c));
        self.status(&format!("Color list box: {}", c.to_rfm()));
    }

    /// Handles `OnGetCellText`.
    fn string_grid2_get_cell_text(
        &self,
        sender: &StringGrid,
        canvas: &mut dyn Canvas,
        args: &mut ccl::grids::CellTextArgs,
    ) {
        let _ = (sender, canvas);
        if args.col == 1
            && args.row > 0
            && let Ok(v) = args.value.parse::<f64>()
        {
            args.text = format!("${v:.2}");
        }
    }

    /// Handles `OnLinkClick`.
    fn string_grid2_link_click(
        &mut self,
        sender: &mut StringGrid,
        args: &mut ccl::grids::GridCellArgs,
    ) {
        let site = sender.cell(args.col, args.row).to_string();
        self.status(&format!("Link: {site}"));
    }

    /// Handles `OnDrawCell`.
    fn draw_grid1_draw_cell(
        &self,
        sender: &ccl::grids::DrawGrid,
        canvas: &mut dyn Canvas,
        args: &mut DrawCellArgs,
    ) {
        // A paint-time handler: it draws the cell on the grid's canvas.
        if args.row > 0 && args.col > 0 {
            let c = [
                Color::Rgb(31, 119, 180),
                Color::Rgb(255, 127, 14),
                Color::Rgb(44, 160, 44),
                Color::Rgb(214, 39, 40),
                Color::Rgb(148, 103, 189),
                Color::Rgb(140, 86, 75),
            ][((args.col + args.row) % 6) as usize];
            canvas.fill_rect(args.rect.inflate(-3, -3), c);
            args.handled = true;
        }
    }

    /// Handles `OnChange`.
    fn track_bar1_change(&mut self, sender: &mut ccl::comctrls::TrackBar) {
        let p = sender.position();
        self.ProgressBar1().set_position(p);
        self.ProgressLabel()
            .set_caption(format!("Progress bar: {p} %"));
        self.status(&format!("Track bar: {p}"));
    }

    /// Handles `OnChange`.
    fn tab_control1_change(&mut self, sender: &mut ccl::comctrls::TabControl) {
        let i = sender.tab_index();
        let name = ["General", "Layout", "Colors"]
            .get(i as usize)
            .copied()
            .unwrap_or("");
        self.TabLabel().set_caption(format!(
            "One control, several tabs: the program changes what it shows. This is {name}."
        ));
        self.status(&format!("Tab control: {name}"));
    }

    /// Handles `OnChange`.
    fn tree_view1_change(&mut self, sender: &mut TreeView, args: &mut ccl::comctrls::TreeNodeArgs) {
        let t = args
            .node
            .and_then(|n| sender.items().get(n).map(|n| n.text.clone()))
            .unwrap_or_default();
        self.status(&format!("Tree view: {t}"));
    }

    /// Handles `OnChange`.
    fn date_time_picker1_change(&mut self, sender: &mut ccl::calendar::DateTimePicker) {
        let d = sender.date();
        self.MonthCalendar1().set_date(d);
        self.status(&format!("Date: {d}"));
    }

    /// Handles `OnChange`.
    fn month_calendar1_change(&mut self, sender: &mut ccl::calendar::MonthCalendar) {
        let d = sender.date();
        self.DateTimePicker1().set_date(d);
        self.status(&format!("Month calendar: {d}"));
    }

    /// Handles `OnSectionClick`.
    fn header_control1_section_click(
        &mut self,
        sender: &mut ccl::headerctrl::HeaderControl,
        args: &mut ccl::headerctrl::HeaderSectionArgs,
    ) {
        let t = sender
            .sections()
            .get(args.section)
            .map(|s| s.text.clone())
            .unwrap_or_default();
        self.status(&format!("Header section: {t}"));
    }

    /// Handles `OnClick`.
    fn list_view1_click(&mut self, sender: &mut ccl::comctrls::ListView) {
        let t = sender
            .selected()
            .map(|i| format!("row {}", i + 1))
            .unwrap_or_default();
        self.status(&format!("List view: {t}"));
    }

    /// Handles `OnClick`.
    fn split_view_button_click(&mut self, sender: &mut Button) {
        let open = matches!(
            self.SplitView1().get_prop("Opened"),
            Some(Value::Bool(true))
        );
        let _ = self.SplitView1().set_prop("Opened", Value::Bool(!open));
        self.status(if open {
            "Split view: closed."
        } else {
            "Split view: opened."
        });
    }

    /// Handles `OnCardChange`.
    fn card_panel1_card_change(
        &mut self,
        sender: &mut ccl::cardpanel::CardPanel,
        args: &mut ccl::cardpanel::CardChangeArgs,
    ) {
        self.status("The card panel shows another card.");
    }

    /// Handles `OnClick`.
    fn next_card_button_click(&mut self, sender: &mut Button) {
        let c = self.controls().CardPanel1;
        self.with_taken_as::<ccl::cardpanel::CardPanel, _>(c, |app, x| x.next_card(app));
    }

    /// Handles `OnClick`.
    fn next_page_button_click(&mut self, sender: &mut Button) {
        let i = match self.Notebook1().get_prop("PageIndex") {
            Some(Value::Int(i)) => i,
            _ => 0,
        };
        let _ = self
            .Notebook1()
            .set_prop("PageIndex", Value::Int((i + 1) % 2));
        self.status(&format!("Notebook: page {}", (i + 1) % 2 + 1));
    }

    /// Handles `OnExpand`.
    fn category_panel_expand(&mut self, sender: &mut ccl::categorypanel::CategoryPanel) {
        self.status("A category panel opened.");
    }

    /// Handles `OnButtonClick`.
    fn caption_panel1_button_click(
        &mut self,
        sender: &mut ccl::captionpanel::CaptionPanel,
        args: &mut ccl::captionpanel::CaptionButtonArgs,
    ) {
        let _ = self.CaptionPanel1().set_prop("Visible", Value::Bool(false));
        self.status("The caption panel's close button hid it.");
    }

    /// Handles `OnClick`.
    fn show_caption_panel_button_click(&mut self, sender: &mut Button) {
        let _ = self.CaptionPanel1().set_prop("Visible", Value::Bool(true));
        self.status("The caption panel is back.");
    }

    /// Handles `OnBeforeDrawItem`.
    fn control_list1_before_draw_item(
        &mut self,
        sender: &mut ccl::controllist::ControlList,
        args: &mut ccl::controllist::ControlListItemArgs,
    ) {
        self.ItemLabel()
            .set_caption(format!("Row {} of the control list", args.index + 1));
    }

    /// Handles `OnChange`.
    fn tab_bar1_change(&mut self, sender: &mut ccl::tabbar::TabBar) {
        let i = sender.get_prop("TabIndex");
        let name = match i {
            Some(Value::Int(i)) => ["Home", "Insert", "View"]
                .get(i as usize)
                .copied()
                .unwrap_or(""),
            _ => "",
        };
        self.TabBarLabel()
            .set_caption(format!("The {name} tab is chosen."));
        self.status(&format!("Tab bar: {name}"));
    }

    /// Handles `OnChange`.
    fn tab_set1_change(
        &mut self,
        sender: &mut ccl::tabbar::TabSet,
        args: &mut ccl::comctrls::TabIndexChangingArgs,
    ) {
        let i = sender.get_prop("TabIndex");
        let n = match i {
            Some(Value::Int(i)) => i + 1,
            _ => 1,
        };
        self.TabSetLabel()
            .set_caption(format!("Sheet{n} is chosen."));
        self.status(&format!("Tab set: Sheet{n}"));
    }

    /// Handles `OnChange`.
    fn navigation_pane1_change(
        &mut self,
        sender: &mut ccl::navpane::NavigationPane,
        args: &mut ccl::cardpanel::CardChangeArgs,
    ) {
        self.status("The navigation pane shows another page.");
    }

    /// Handles `OnChange`.
    fn page_list1_change(
        &mut self,
        sender: &mut ccl::pagelist::PageList,
        args: &mut ccl::cardpanel::CardChangeArgs,
    ) {
        self.status("The page list shows another page.");
    }

    /// Handles `OnFinishButtonClick`.
    fn wizard1_finish_button_click(
        &mut self,
        sender: &mut ccl::wizard::Wizard,
        args: &mut ccl::wizard::WizardButtonArgs,
    ) {
        self.status("The wizard is finished.");
    }

    /// Handles `OnButtonClicked`.
    fn button_group1_button_clicked(
        &mut self,
        sender: &mut ccl::buttongroup::ButtonGroup,
        args: &mut ccl::buttongroup::ButtonClickedArgs,
    ) {
        self.status("A button of the button group was clicked.");
    }

    /// Handles `OnButtonClick`.
    fn button_panel1_button_click(
        &mut self,
        sender: &mut ccl::buttonpanel::ButtonPanel,
        args: &mut ccl::buttonpanel::ButtonPanelArgs,
    ) {
        self.status("A button of the button panel was clicked.");
    }

    /// Handles `OnButtonClicked`.
    fn category_buttons1_button_clicked(
        &mut self,
        sender: &mut ccl::buttongroup::CategoryButtons,
        args: &mut ccl::buttongroup::ButtonClickedArgs,
    ) {
        self.status("A category button was clicked.");
    }

    /// Handles `OnRecordDblClick`.
    fn log_view1_record_dbl_click(
        &mut self,
        sender: &mut ccl::logview::LogView,
        args: &mut ccl::logview::LogRecordArgs,
    ) {
        let _ = sender;
        self.status(&format!("Log view: {}", args.message));
    }

    /// Handles `OnClick`.
    fn add_order_button_click(&mut self, sender: &mut Button) {
        let customers = [
            "Harbor Foods",
            "Bluewater Traders",
            "Cedar Ridge Co",
            "Juniper Supply",
        ];
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let c = customers[(secs % 4) as usize];
        let sql = format!(
            "INSERT INTO orders (customer, product, total) VALUES ('{c}', 'Tea', 10 + abs(random()) % 90)"
        );
        match self.GalleryDb().execute(&sql) {
            Ok(_) => {
                let (table, query) = (self.controls().OrdersTable, self.controls().TotalsQuery);
                self.with_taken_as::<ccl::db::sqlite::SQLiteTable, _>(table, |_, t| {
                    t.set_active(false)
                });
                self.with_taken_as::<ccl::db::sqlite::SQLiteQuery, _>(query, |_, q| {
                    q.set_active(false)
                });
                let _ = self.open_data_set(table);
                let _ = self.open_data_set(query);
                self.status(&format!(
                    "An order for {c} was added: the table and the totals follow."
                ));
            }
            Err(e) => self.status(&format!("The order was not added: {e}")),
        }
    }

    /// Handles `OnClick`.
    fn kpi_card_click(&mut self, sender: &mut ccl::dashboard::kpicard::KpiCard) {
        let title = sender.title().to_string();
        self.status(&format!("KPI card: {title}"));
    }

    /// Handles `OnCellClick`.
    fn orders_heat_map_cell_click(
        &mut self,
        sender: &mut ccl::dashboard::heatmap::HeatMap,
        args: &mut ccl::dashboard::heatmap::HeatMapCellArgs,
    ) {
        let text = sender.cell_text(args.row.max(0) as usize, args.col.max(0) as usize);
        self.status(&format!("Heat map: {text}"));
    }

    /// Handles `OnTaskChange`.
    fn release_plan_task_change(
        &mut self,
        sender: &mut ccl::dashboard::gantt::Gantt,
        args: &mut ccl::dashboard::gantt::GanttTaskChangeArgs,
    ) {
        let name = sender.task_text(args.index.max(0) as usize);
        self.status(&format!(
            "Gantt: {name} now runs {} to {}",
            args.start, args.finish
        ));
    }

    /// Handles `OnClick`.
    fn folder_button_click(&mut self, sender: &mut Button) {
        let d = self.controls().SelectDirectoryDialog1;
        if self
            .with_taken_as::<ccl::dialogs::SelectDirectoryDialog, _>(d, |app, x| x.execute(app))
            .unwrap_or(false)
        {
            let f = self.SelectDirectoryDialog1().file_name().to_string();
            self.result(&format!("Folder: {f}"));
        }
    }

    /// Handles `OnFind`.
    fn find_dialog1_find(&mut self, sender: &mut ccl::extdlgs::FindDialog) {
        let (what, case) = (
            sender.find_text.clone(),
            sender.options.contains(ccl::extdlgs::FindOption::MatchCase),
        );
        let text = self.DialogMemo().text();
        let found = if case {
            text.find(&what)
        } else {
            text.to_lowercase().find(&what.to_lowercase())
        };
        match found {
            Some(at) => self.result(&format!("Found \"{what}\" at {at}.")),
            None => self.result(&format!("\"{what}\" is not there.")),
        }
    }

    /// Handles `OnReplace`.
    fn replace_dialog1_replace(&mut self, sender: &mut ccl::extdlgs::ReplaceDialog) {
        let (what, with) = (
            sender.dlg.find_text.clone(),
            sender.dlg.replace_text.clone(),
        );
        let all = sender
            .dlg
            .options
            .contains(ccl::extdlgs::FindOption::ReplaceAll);
        let text = self.DialogMemo().text();
        let n = text.matches(&what).count();
        let new = if all {
            text.replace(&what, &with)
        } else {
            text.replacen(&what, &with, 1)
        };
        self.DialogMemo().set_text(&new);
        self.result(&format!(
            "Replaced {} of {n}.",
            if all { n } else { n.min(1) }
        ));
    }

    /// Handles `OnClick`.
    fn printer_setup_button_click(&mut self, sender: &mut Button) {
        let d = self.controls().PrinterSetupDialog1;
        if self
            .with_taken_as::<ccl::extdlgs::PrinterSetupDialog, _>(d, |app, x| x.execute(app))
            .unwrap_or(false)
        {
            let (name, w, h) = ccl::printers::printer(|p| {
                (
                    p.printer_name().unwrap_or_default(),
                    p.page_width(),
                    p.page_height(),
                )
            });
            self.result(&format!("Printer: {name}, page {w} x {h} points"));
        }
    }

    /// Handles `OnClick`.
    fn print_doc_button_click(&mut self, sender: &mut Button) {
        let d = self.controls().PrintDocument1;
        match ccl::printdoc::preview(self, d) {
            Ok(choice) => self.result(&format!("PrintDocument preview: {choice:?}")),
            Err(e) => self.result(&format!("Not printed: {e}")),
        }
    }

    /// Handles `OnClick`.
    fn message_button_click(&mut self, sender: &mut Button) {
        let r = self.message_dlg(
            "CCL Gallery",
            "A message dialog. Ask for a name next?",
            MsgDlgType::Confirmation,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
        );
        if r == ModalResult::Yes {
            let mut name = String::from("Ada");
            if ccl::dialogs::input_query(self, "CCL Gallery", "Your name:", &mut name) {
                self.result(&format!("Input query: {name}"));
            }
        }
    }

    /// Handles `OnClick`.
    fn task_button_click(&mut self, sender: &mut Button) {
        {
            let t = self.TaskDialog1();
            t.title = "Save the changes to the gallery?".into();
            t.text = "A task dialog: a main instruction, text, choices and buttons.".into();
            t.expanded_text = "Show details reveals this text.".into();
            t.footer_text = "The footer, in gray.".into();
            t.verification_text = "Do not ask again".into();
            t.main_icon = ccl::extdlgs::TaskDialogIcon::Question;
            t.common_buttons = ccl::extdlgs::TaskDialogCommonButtons::of(&[
                ccl::extdlgs::TaskDialogCommonButton::Yes,
                ccl::extdlgs::TaskDialogCommonButton::No,
                ccl::extdlgs::TaskDialogCommonButton::Cancel,
            ]);
            if t.radio_buttons_mut().is_empty() {
                t.radio_buttons_mut().add().caption = "Keep a backup".into();
                t.radio_buttons_mut().add().caption = "No backup".into();
            }
        }
        let d = self.controls().TaskDialog1;
        self.with_taken_as::<ccl::extdlgs::TaskDialog, _>(d, |app, x| x.execute(app));
        let t = self.TaskDialog1();
        let (r, choice, again) = (t.modal_result, t.radio_button, t.verification_checked);
        self.result(&format!(
            "Task dialog: result {r}, choice {choice}, do not ask again: {again}"
        ));
    }

    /// Handles `OnClick`.
    fn dsa_button_click(&mut self, sender: &mut Button) {
        let d = self.controls().DSADialog1;
        let r = self.with_taken_as::<ccl::extra::DSADialog, _>(d, |app, x| x.execute(app));
        self.result(&format!("Don't show again: {r:?}"));
    }

    /// Handles `OnClick`.
    fn login_button_click(&mut self, sender: &mut Button) {
        let d = self.controls().LoginDialog1;
        if self
            .with_taken_as::<ccl::extra::LoginDialog, _>(d, |app, x| x.execute(app))
            .unwrap_or(false)
        {
            let u = self.LoginDialog1().get_prop("UserName");
            self.result(&format!("Logged in: {u:?}"));
        }
    }

    /// Handles `OnClick`.
    fn calendar_button_click(&mut self, sender: &mut Button) {
        let d = self.controls().CalendarDialog1;
        if self
            .with_taken_as::<ccl::dateedit::CalendarDialog, _>(d, |app, x| x.execute(app))
            .unwrap_or(false)
        {
            let v = self.CalendarDialog1().get_prop("Date");
            self.result(&format!("Calendar: {v:?}"));
        }
    }

    /// Handles `OnClick`.
    fn calculator_button_click(&mut self, sender: &mut Button) {
        let d = self.controls().CalculatorDialog1;
        if self
            .with_taken_as::<ccl::calcedit::CalculatorDialog, _>(d, |app, x| x.execute(app))
            .unwrap_or(false)
        {
            let v = self.CalculatorDialog1().get_prop("Value");
            self.result(&format!("Calculator: {v:?}"));
        }
    }

    /// Handles `OnClick`.
    fn dual_list_button_click(&mut self, sender: &mut Button) {
        let d = self.controls().DualListDialog1;
        if self
            .with_taken_as::<ccl::extra::DualListDialog, _>(d, |app, x| x.execute(app))
            .unwrap_or(false)
        {
            let v = self.DualListDialog1().get_prop("List2");
            self.result(&format!("Chosen: {v:?}"));
        }
    }

    /// Handles `OnProgress`.
    fn progress_dialog1_progress(
        &mut self,
        sender: &mut ccl::extra::progressdlg::ProgressDialog,
        args: &mut ccl::extra::progressdlg::ProgressArgs,
    ) {
        args.position += 2;
        args.continue_ = args.position < 100;
    }

    /// Handles `OnClick`.
    fn progress_button_click(&mut self, sender: &mut Button) {
        let d = self.controls().ProgressDialog1;
        let done = self
            .with_taken_as::<ccl::extra::ProgressDialog, _>(d, |app, x| x.execute(app))
            .unwrap_or(false);
        self.result(if done {
            "Progress: done."
        } else {
            "Progress: canceled."
        });
    }

    /// Handles `OnExecute`.
    fn say_command_execute(&mut self, sender: &mut Action) {
        let p = ccl::commands::parameter(sender).to_text();
        self.status(&format!("Command: {p}"));
    }

    /// Handles `OnTimer`.
    fn timer1_timer(&mut self, sender: &mut Timer) {
        let now = ccl::datetime::DateTime::now();
        self.ClockLabel()
            .set_caption(ccl::datetime::format("dddd, d mmmm yyyy  hh:nn:ss", now));
    }

    /// Handles `OnTimer`.
    fn idle_timer1_timer(&mut self, sender: &mut ccl::extra::idletimer::IdleTimer) {
        let now = ccl::datetime::format("hh:nn:ss", ccl::datetime::DateTime::now());
        self.IdleLabel().set_caption(format!(
            "The idle timer fired at {now}: nothing happened for 3 s."
        ));
    }

    /// Handles `OnChange`.
    fn tray_check_change(&mut self, sender: &mut CheckBox) {
        let on = sender.checked();
        let tray = self.controls().TrayIcon1;
        self.with_taken_as::<ccl::trayicon::TrayIcon, _>(tray, |app, t| {
            t.set_visible(on);
            if on {
                t.show_balloon_hint(app);
            }
        });
        self.status(if on {
            "Tray icon: shown."
        } else {
            "Tray icon: hidden."
        });
    }

    /// Handles `OnActivated`.
    fn toast1_activated(
        &mut self,
        sender: &mut ccl::toast::Toast,
        args: &mut ccl::toast::ToastActivatedArgs,
    ) {
        let _ = (sender, args);
        self.status("Toast: clicked.");
    }

    /// Handles `OnClick`.
    fn balloon_button_click(&mut self, sender: &mut Button) {
        let b = self.controls().BalloonHint1;
        let at = self.controls().BalloonButton.id();
        self.with_taken_as::<ccl::balloonhint::BalloonHint, _>(b, |app, x| x.show_hint(app, at));
    }

    /// Handles `OnClick`.
    fn alert_button_click(&mut self, sender: &mut Button) {
        let a = self.controls().DesktopAlert1;
        self.with_taken_as::<ccl::notifier::DesktopAlert, _>(a, |app, x| x.execute(app));
    }

    /// Handles `OnClick`.
    fn notifier_button_click(&mut self, sender: &mut Button) {
        let n = self.controls().PopupNotifier1;
        self.with_taken_as::<ccl::notifier::PopupNotifier, _>(n, |app, x| x.show(app));
    }

    /// Handles `OnClick`.
    fn toast_button_click(&mut self, sender: &mut Button) {
        let toast = self.controls().Toast1;
        let shown = self
            .with_taken_as::<ccl::toast::Toast, _>(toast, |app, t| t.show(app))
            .unwrap_or(false);
        self.status(if shown {
            "Toast: shown by the system."
        } else {
            "Toast: the system did not show it."
        });
    }

    /// Handles `OnActivate`.
    fn application_events1_activate(
        &mut self,
        sender: &mut ccl::appevents::components::ApplicationEvents,
    ) {
        self.status("The application is active again (ApplicationEvents.OnActivate).");
    }

    /// Handles `OnChange`.
    fn clipboard_monitor1_change(
        &mut self,
        sender: &mut ccl::clipboard::monitor::ClipboardMonitor,
    ) {
        self.status("The clipboard changed (ClipboardMonitor).");
    }

    /// Handles `OnClick`.
    fn validate_button_click(&mut self, sender: &mut Button) {
        let v = self.controls().Validators1;
        let ok = self
            .with_taken_as::<ccl::extra::Validators, _>(v, |app, x| x.validate(app, None))
            .unwrap_or(false);
        let text = if ok {
            "Valid.".to_string()
        } else {
            self.ValidationSummary1().summaries().as_slice().join(" ")
        };
        self.ValidationLabel().set_caption(text.clone());
        self.status(&format!("Validators: {text}"));
    }

    /// Handles `OnValidate`.
    fn even_check_validate(
        &mut self,
        sender: &mut ccl::extra::validators::CustomValidator,
        args: &mut ccl::extra::validators::CustomValidateArgs,
    ) {
        args.valid = args
            .value
            .to_string()
            .trim()
            .parse::<i64>()
            .is_ok_and(|n| n % 2 == 0);
    }

    /// Handles `OnClick`.
    fn anim_pause_button_click(&mut self, sender: &mut Button) {
        let on = matches!(
            self.ApngImage().get_prop("Animate"),
            Some(Value::Bool(true))
        );
        let _ = self.ApngImage().set_prop("Animate", Value::Bool(!on));
        let _ = self.WebPImage().set_prop("Animate", Value::Bool(!on));
        self.AnimPauseButton()
            .set_caption(if on { "Play" } else { "Pause" });
    }

    /// Handles `OnClick`.
    fn lottie_pause_button_click(&mut self, sender: &mut Button) {
        let lv = self.controls().LottieView1;
        let playing = self
            .with_taken_as::<ccl::lottie::LottieView, _>(lv, |_, v| {
                if v.playing() {
                    v.pause();
                } else {
                    v.play();
                }
                v.playing()
            })
            .unwrap_or(false);
        self.LottiePauseButton()
            .set_caption(if playing { "Pause" } else { "Play" });
    }

    /// Handles `OnError`.
    fn media_player1_error(
        &mut self,
        sender: &mut ccl::media::MediaPlayer,
        args: &mut ccl::media::MediaErrorArgs,
    ) {
        let _ = sender;
        self.status(&format!("Media player: {}", args.message));
    }

    /// Handles `OnStateChange`.
    fn media_player1_state_change(&mut self, sender: &mut ccl::media::MediaPlayer) {
        if let Some(Value::Ident(state)) = sender.get_prop("State") {
            let state = state.trim_start_matches("ms").to_lowercase();
            if state != "opening" {
                self.status(&format!("Media player: {state}"));
            }
        }
    }

    /// Handles `OnMessage`.
    fn web_view1_message(
        &mut self,
        sender: &mut ccl::webview::WebView,
        args: &mut ccl::webview::WebMessageArgs,
    ) {
        self.status(&format!("The page says: {}", args.message));
    }

    /// Handles `OnClick`.
    fn redraw_preview_button_click(&mut self, sender: &mut Button) {
        self.redraw_preview();
        self.status("Print preview: the page was drawn again.");
    }

    /// Handles `OnSelectionChanged`.
    fn theme_style_group_selection_changed(&mut self, sender: &mut ccl::extctrls::RadioGroup) {
        let i = match sender.get_prop("ItemIndex") {
            Some(Value::Int(i)) => i.max(0) as usize,
            _ => 0,
        };
        let name = STYLE_NAMES[i.min(STYLE_NAMES.len() - 1)];
        let sb = self.controls().StatusBar1;
        let ok = self
            .with_taken_as::<ccl::comctrls::StatusBar, _>(sb, |app, _| set_gallery_style(app, name))
            .unwrap_or(false);
        self.ThemeActive()
            .set_caption(format!("Style in effect: {name}"));
        self.status(&if ok {
            format!("Style: {name}.")
        } else {
            format!("Style {name} is not available.")
        });
    }

    /// Handles `OnClick`.
    fn theme_button_click(&mut self, sender: &mut Button) {
        self.status("Button: clicked, in the style you picked.");
    }

    /// Handles `OnSelectionChanged`.
    fn backdrop_group_selection_changed(&mut self, sender: &mut ccl::extctrls::RadioGroup) {
        let (b, name) = match sender.get_prop("ItemIndex") {
            Some(Value::Int(1)) => (ccl::forms::Backdrop::Mica, "Mica"),
            Some(Value::Int(2)) => (ccl::forms::Backdrop::MicaAlt, "Mica Alt"),
            Some(Value::Int(3)) => (ccl::forms::Backdrop::Acrylic, "Acrylic"),
            _ => (ccl::forms::Backdrop::None, "none"),
        };
        let f = self.controls().form;
        if let Some(form) = self.form_mut(f) {
            form.form_mut().set_backdrop(b);
        }
        self.status(&format!(
            "Backdrop: {name} (Windows 11; solid elsewhere and in high contrast)."
        ));
    }

    /// Handles `OnSelectionChanged`.
    fn title_bar_group_selection_changed(&mut self, sender: &mut ccl::extctrls::RadioGroup) {
        use ccl::forms::TitleBarTheme;
        let t = match sender.get_prop("ItemIndex") {
            Some(Value::Int(1)) => TitleBarTheme::System,
            Some(Value::Int(2)) => TitleBarTheme::Light,
            Some(Value::Int(3)) => TitleBarTheme::Dark,
            _ => TitleBarTheme::Default,
        };
        let f = self.controls().form;
        if let Some(form) = self.form_mut(f) {
            form.form_mut().set_title_bar_theme(t);
        }
        self.status("The title bar follows the choice.");
    }

    /// Handles `OnClick`.
    fn accent_caption_check_click(&mut self, sender: &mut CheckBox) {
        let c = if sender.checked() {
            Color::ACCENT
        } else {
            Color::DEFAULT
        };
        let f = self.controls().form;
        if let Some(form) = self.form_mut(f) {
            form.form_mut().set_border_color(c);
        }
        self.status("The window's border: the accent color, or the system's.");
    }

    /// Handles `OnSelect`.
    fn corners_combo_select(&mut self, sender: &mut ComboBox) {
        use ccl::forms::WindowCorners;
        let c = match sender.item_index() {
            1 => WindowCorners::Round,
            2 => WindowCorners::RoundSmall,
            3 => WindowCorners::Square,
            _ => WindowCorners::Default,
        };
        let f = self.controls().form;
        if let Some(form) = self.form_mut(f) {
            form.form_mut().set_corners(c);
        }
        self.status("The window's corners changed.");
    }

    /// Handles `OnClick`.
    fn accent_button_click(&mut self, sender: &mut Button) {
        let f = self.controls().form;
        let on = self
            .form(f)
            .is_some_and(|x| x.form().caption_color() == Color::ACCENT);
        if let Some(form) = self.form_mut(f) {
            form.form_mut()
                .set_caption_color(if on { Color::DEFAULT } else { Color::ACCENT });
        }
        self.status(if on {
            "The title bar has the system's color again."
        } else {
            "The title bar has the accent color."
        });
    }

    /// Handles `OnSelect`.
    fn transition_combo_select(&mut self, sender: &mut ComboBox) {
        use ccl::transition::Transition;
        let t = [
            Transition::None,
            Transition::Fade,
            Transition::SlideLeft,
            Transition::SlideRight,
            Transition::SlideUp,
            Transition::SlideDown,
            Transition::Zoom,
        ];
        let i = sender.item_index().clamp(0, 6) as usize;
        self.LookCards().set_transition(t[i]);
        self.status("Press Next card to see the transition.");
    }

    /// Handles `OnClick`.
    fn look_next_button_click(&mut self, sender: &mut Button) {
        let c = self.controls().LookCards;
        self.with_taken_as::<ccl::cardpanel::CardPanel, _>(c, |app, x| x.next_card(app));
    }

    /// Handles `OnEnter`.
    fn access_control_enter(&mut self, sender: &mut dyn Component) {
        let mut name = sender
            .get_prop("AccessibleName")
            .map(|v| v.to_text())
            .unwrap_or_default();
        if name.is_empty() {
            name = sender
                .get_prop("Caption")
                .map(|v| v.to_text().replace('&', ""))
                .unwrap_or_default();
        }
        self.status(&format!("Focus: a screen reader says {name:?}."));
    }

    /// Handles `OnSelect`.
    fn culture_combo_select(&mut self, sender: &mut ComboBox) {
        let i = sender.item_index().max(0) as usize;
        self.show_culture(i);
    }
}

/// The categories, the tabs of the page control.
const CATEGORIES: &[&str] = &[
    "Basics",
    "Inputs",
    "Lists and Grids",
    "Layout",
    "Rich Text and Code",
    "Data",
    "Charts",
    "Services",
    "Media and Web",
    "Themes",
    "Access and i18n",
    "Packages",
];

/// The pages: their category's index and their caption, in the order of
/// the tabs (and of `--page N`).
const PAGES: &[(usize, &str)] = &[
    (0, "Standard"),
    (0, "Buttons and Labels"),
    (0, "Modern Controls"),
    (1, "Editors and Pickers"),
    (2, "Lists"),
    (2, "Grids"),
    (2, "Common Controls"),
    (3, "Layout Panels"),
    (3, "Containers"),
    (3, "Navigation"),
    (3, "Command Panels"),
    (4, "Text and Code"),
    (4, "Markdown and Diff"),
    (5, "Data-aware Controls"),
    (5, "SQL Database"),
    (5, "Bindings"),
    (6, "Charts"),
    (6, "Dashboard"),
    (7, "Dialogs"),
    (7, "Actions"),
    (7, "System and Services"),
    (7, "Validation and Storage"),
    (8, "Shapes and Images"),
    (8, "Media"),
    (8, "Web and Print Preview"),
    (9, "Theme Switcher"),
    (9, "Window Look"),
    (10, "Accessibility and i18n"),
    (11, "Network and Python"),
];

/// The classes on the pages, for the search box: a class and the caption
/// of the first page that has one.
const INDEX: &[(&str, &str)] = &[
    ("Panel", "Standard"),
    ("Label", "Standard"),
    ("GroupBox", "Standard"),
    ("ToggleBox", "Standard"),
    ("CheckBox", "Standard"),
    ("RadioButton", "Standard"),
    ("RadioGroup", "Standard"),
    ("CheckGroup", "Standard"),
    ("Button", "Standard"),
    ("Edit", "Standard"),
    ("Memo", "Standard"),
    ("ComboBox", "Standard"),
    ("ScrollBar", "Standard"),
    ("ListBox", "Standard"),
    ("TabSheet", "Standard"),
    ("BitBtn", "Buttons and Labels"),
    ("SpeedButton", "Buttons and Labels"),
    ("ColorButton", "Buttons and Labels"),
    ("LabeledEdit", "Buttons and Labels"),
    ("MaskEdit", "Buttons and Labels"),
    ("NumberBox", "Buttons and Labels"),
    ("SearchBox", "Buttons and Labels"),
    ("StaticText", "Buttons and Labels"),
    ("LinkLabel", "Buttons and Labels"),
    ("MarkupLabel", "Buttons and Labels"),
    ("ToggleSwitch", "Buttons and Labels"),
    ("ActivityIndicator", "Buttons and Labels"),
    ("ChipGroup", "Modern Controls"),
    ("Chip", "Modern Controls"),
    ("Badge", "Modern Controls"),
    ("Avatar", "Modern Controls"),
    ("AvatarGroup", "Modern Controls"),
    ("Rating", "Modern Controls"),
    ("EmptyState", "Modern Controls"),
    ("Stepper", "Modern Controls"),
    ("Breadcrumb", "Modern Controls"),
    ("SkeletonPanel", "Modern Controls"),
    ("Skeleton", "Modern Controls"),
    ("Timer", "Modern Controls"),
    ("CommandPalette", "Modern Controls"),
    ("SpinEdit", "Editors and Pickers"),
    ("FloatSpinEdit", "Editors and Pickers"),
    ("CalcEdit", "Editors and Pickers"),
    ("DateEdit", "Editors and Pickers"),
    ("TimeEdit", "Editors and Pickers"),
    ("ValidateEdit", "Editors and Pickers"),
    ("DomainUpDown", "Editors and Pickers"),
    ("EditButton", "Editors and Pickers"),
    ("FileNameEdit", "Editors and Pickers"),
    ("DirectoryEdit", "Editors and Pickers"),
    ("HotKey", "Editors and Pickers"),
    ("ComboBoxEx", "Editors and Pickers"),
    ("CheckComboBox", "Editors and Pickers"),
    ("CheckListBox", "Lists"),
    ("ColorBox", "Lists"),
    ("Shape", "Lists"),
    ("ColorListBox", "Lists"),
    ("ImageListBox", "Lists"),
    ("ListFilterEdit", "Lists"),
    ("ListViewFilterEdit", "Lists"),
    ("ListView", "Lists"),
    ("TreeFilterEdit", "Lists"),
    ("TreeView", "Lists"),
    ("StringGrid", "Grids"),
    ("ValueListEditor", "Grids"),
    ("DrawGrid", "Grids"),
    ("TrackBar", "Common Controls"),
    ("ProgressBar", "Common Controls"),
    ("UpDown", "Common Controls"),
    ("TabControl", "Common Controls"),
    ("DateTimePicker", "Common Controls"),
    ("MonthCalendar", "Common Controls"),
    ("HeaderControl", "Common Controls"),
    ("FlowPanel", "Layout Panels"),
    ("GridPanel", "Layout Panels"),
    ("UniformGrid", "Layout Panels"),
    ("StackPanel", "Layout Panels"),
    ("PairSplitter", "Layout Panels"),
    ("Splitter", "Layout Panels"),
    ("Viewbox", "Layout Panels"),
    ("ScrollBox", "Layout Panels"),
    ("SplitView", "Containers"),
    ("CardPanel", "Containers"),
    ("Card", "Containers"),
    ("Notebook", "Containers"),
    ("Page", "Containers"),
    ("CategoryPanelGroup", "Containers"),
    ("CategoryPanel", "Containers"),
    ("CaptionPanel", "Containers"),
    ("DividerBevel", "Containers"),
    ("ControlList", "Containers"),
    ("TabBar", "Navigation"),
    ("TabSet", "Navigation"),
    ("NavigationPane", "Navigation"),
    ("NavPanePage", "Navigation"),
    ("PageListTreeView", "Navigation"),
    ("PageList", "Navigation"),
    ("Wizard", "Navigation"),
    ("WizardPage", "Navigation"),
    ("ButtonGroup", "Command Panels"),
    ("ButtonPanel", "Command Panels"),
    ("CategoryButtons", "Command Panels"),
    ("EmbeddedFormPanel", "Command Panels"),
    ("RichEdit", "Text and Code"),
    ("LogView", "Text and Code"),
    ("CodeEdit", "Text and Code"),
    ("CSVDataSet", "Data-aware Controls"),
    ("DataSource", "Data-aware Controls"),
    ("MemDataSet", "Data-aware Controls"),
    ("DataSetExporter", "Data-aware Controls"),
    ("BindingSource", "Data-aware Controls"),
    ("ObjectDataSet", "Data-aware Controls"),
    ("Binding", "Data-aware Controls"),
    ("ListBinding", "Data-aware Controls"),
    ("DBLookupComboBox", "Data-aware Controls"),
    ("DBLookupListBox", "Data-aware Controls"),
    ("DBRadioGroup", "Data-aware Controls"),
    ("DBNavigator", "Data-aware Controls"),
    ("DBGrid", "Data-aware Controls"),
    ("SQLiteConnection", "SQL Database"),
    ("SQLiteTable", "SQL Database"),
    ("SQLiteQuery", "SQL Database"),
    ("KpiCard", "Dashboard"),
    ("RadialGauge", "Dashboard"),
    ("LinearGauge", "Dashboard"),
    ("HeatMap", "Dashboard"),
    ("Sparkline", "Dashboard"),
    ("Gantt", "Dashboard"),
    ("OpenDialog", "Dialogs"),
    ("SaveDialog", "Dialogs"),
    ("SelectDirectoryDialog", "Dialogs"),
    ("ColorDialog", "Dialogs"),
    ("FontDialog", "Dialogs"),
    ("FindDialog", "Dialogs"),
    ("ReplaceDialog", "Dialogs"),
    ("PrintDialog", "Dialogs"),
    ("PrinterSetupDialog", "Dialogs"),
    ("PageSetupDialog", "Dialogs"),
    ("PrintDocument", "Dialogs"),
    ("TaskDialog", "Dialogs"),
    ("DSADialog", "Dialogs"),
    ("LoginDialog", "Dialogs"),
    ("CalendarDialog", "Dialogs"),
    ("CalculatorDialog", "Dialogs"),
    ("DualListDialog", "Dialogs"),
    ("ProgressDialog", "Dialogs"),
    ("ActionList", "Actions"),
    ("ToolBar", "Actions"),
    ("EditCut", "Actions"),
    ("ToolButton", "Actions"),
    ("EditCopy", "Actions"),
    ("EditPaste", "Actions"),
    ("EditSelectAll", "Actions"),
    ("EditUndo", "Actions"),
    ("EditRedo", "Actions"),
    ("EditDelete", "Actions"),
    ("ListControlSelectAll", "Actions"),
    ("ListControlCopySelection", "Actions"),
    ("ListControlDeleteSelection", "Actions"),
    ("PreviousTab", "Actions"),
    ("NextTab", "Actions"),
    ("FileOpen", "Actions"),
    ("FileSaveAs", "Actions"),
    ("SearchFind", "Actions"),
    ("SearchFindNext", "Actions"),
    ("SearchReplace", "Actions"),
    ("ColorSelect", "Actions"),
    ("BrowseURL", "Actions"),
    ("FileExit", "Actions"),
    ("CommandAction", "Actions"),
    ("IdleTimer", "System and Services"),
    ("TrayIcon", "System and Services"),
    ("BalloonHint", "System and Services"),
    ("DesktopAlert", "System and Services"),
    ("PopupNotifier", "System and Services"),
    ("Toast", "System and Services"),
    ("ApplicationEvents", "System and Services"),
    ("ApplicationProperties", "System and Services"),
    ("ClipboardMonitor", "System and Services"),
    ("Thread", "System and Services"),
    ("Process", "System and Services"),
    ("ChangeNotify", "System and Services"),
    ("AppInstances", "System and Services"),
    ("MRUManager", "System and Services"),
    ("SearchFiles", "System and Services"),
    ("StrHolder", "System and Services"),
    ("MultiStringHolder", "System and Services"),
    ("UndoStack", "System and Services"),
    ("AppSettings", "System and Services"),
    ("AppLifecycle", "System and Services"),
    ("HelpProvider", "System and Services"),
    ("Animator", "System and Services"),
    ("ValidationSummary", "Validation and Storage"),
    ("ErrorIndicator", "Validation and Storage"),
    ("Validators", "Validation and Storage"),
    ("RequiredFieldValidator", "Validation and Storage"),
    ("RangeValidator", "Validation and Storage"),
    ("RegularExpressionValidator", "Validation and Storage"),
    ("CustomValidator", "Validation and Storage"),
    ("ControlsCompareValidator", "Validation and Storage"),
    ("CompareValidator", "Validation and Storage"),
    ("IniFileStorage", "Validation and Storage"),
    ("XMLStorage", "Validation and Storage"),
    ("JSONStorage", "Validation and Storage"),
    ("AppStorage", "Validation and Storage"),
    ("FormStorage", "Validation and Storage"),
    ("ValidationSummaryList", "Validation and Storage"),
    ("PropertyGrid", "Validation and Storage"),
    ("PaintBox", "Shapes and Images"),
    ("Image", "Shapes and Images"),
    ("Bevel", "Shapes and Images"),
    ("LottieView", "Media"),
    ("MediaPlayer", "Media"),
    ("WebView", "Web and Print Preview"),
    ("PrintPreview", "Web and Print Preview"),
];

/// The cultures of the culture preview.
const CULTURES: &[&str] = &["en-US", "de-DE", "fr-FR", "es-ES", "ja-JP", "ar-SA"];

/// The memo's text, for its popup menu's "Put the text back".
const MEMO_TEXT: &[&str] = &[
    "A memo holds several lines of plain text.",
    "Right-click it for its popup menu. The check box below turns word wrapping on and off: a long line like this one then wraps at the edge of the memo, or runs on past it.",
];

impl GalleryForm {
    /// The page control of category `category`.
    fn sub_pages(&self, category: usize) -> ComponentId {
        let c = self.controls();
        match category {
            0 => c.SubPages0.into(),
            1 => c.SubPages1.into(),
            2 => c.SubPages2.into(),
            3 => c.SubPages3.into(),
            4 => c.SubPages4.into(),
            5 => c.SubPages5.into(),
            6 => c.SubPages6.into(),
            7 => c.SubPages7.into(),
            8 => c.SubPages8.into(),
            9 => c.SubPages9.into(),
            10 => c.SubPages10.into(),
            11 => c.SubPages11.into(),
            _ => c.SubPages0.into(),
        }
    }
}

/// The rich edit's text (RTF).
const SAMPLE_RTF: &str = r"{\rtf1\ansi{\fonttbl{\f0 Segoe UI;}{\f1 Consolas;}}{\colortbl ;\red200\green0\blue0;\red0\green100\blue200;}\pard\qc{\fs28\b A rich edit}\par\pard{\fs20 Text with }{\fs20\b bold}{\fs20 , }{\fs20\i italic}{\fs20 , }{\fs20\ul underlined}{\fs20  and }{\fs20\cf1 colored}{\fs20  runs,}\par{\fs20 in }{\f1\fs20 other fonts}{\fs20 , and paragraphs:}\par{\pntext\'95\tab}{\*\pn\pnlvlblt{\pntxtb\'95}}{\fs20 bulleted,}\par\pard\qr{\fs20\cf2 or aligned to the right.}}";

/// The colors of the sample charts drawn by hand.
const GALLERY_PALETTE: [Color; 10] = [
    Color::Rgb(31, 119, 180),
    Color::Rgb(255, 127, 14),
    Color::Rgb(44, 160, 44),
    Color::Rgb(214, 39, 40),
    Color::Rgb(148, 103, 189),
    Color::Rgb(140, 86, 75),
    Color::Rgb(227, 119, 194),
    Color::Rgb(127, 127, 127),
    Color::Rgb(188, 189, 34),
    Color::Rgb(23, 190, 207),
];

/// The styles of the theme switcher, as `set_gallery_style` takes them.
const STYLE_NAMES: &[&str] = &[
    "Native",
    "System",
    "Windows11 Light",
    "Windows11 Dark",
    "Adwaita Light",
    "Adwaita Dark",
    "High contrast (black)",
];

/// What a culture says for "Hello".
const GREETINGS: &[&str] = &["Hello", "Hallo", "Bonjour", "Hola", "こんにちは", "مرحبا"];

/// Switches the application to a style of the theme switcher; the last
/// is a high contrast one made here (white on black, like the system's).
fn set_gallery_style(app: &mut App, name: &str) -> bool {
    ccl::styles::bundled::register_all();
    if name.starts_with("High contrast") {
        use ccl::types::SystemColor as S;
        let mut st = ccl::styles::Style::new("Gallery High Contrast", true);
        for s in S::ALL {
            let v: u32 = match s {
                S::Highlight | S::MenuHighlight | S::Accent => 0x1AEBFF,
                S::HighlightText => 0x000000,
                S::GrayText => 0x3FF23F,
                S::HotLight => 0xFFFF00,
                S::BtnText
                | S::WindowText
                | S::MenuText
                | S::InfoText
                | S::CaptionText
                | S::InactiveCaptionText => 0xFFFFFF,
                S::BtnShadow
                | S::BtnHighlight
                | S::WindowFrame
                | S::ActiveBorder
                | S::InactiveBorder
                | S::DkShadow3D
                | S::Light3D => 0xFFFFFF,
                _ => 0x000000,
            };
            st.set_color(
                *s,
                Some(Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)),
            );
        }
        app.register_style(st);
        let ok = app.set_style("Gallery High Contrast");
        ccl::visuals::set_high_contrast_override(Some(true));
        ok
    } else {
        ccl::visuals::set_high_contrast_override(None);
        app.set_style(name)
    }
}

/// The page that has a component named (or starting with, or containing)
/// `query`, else a page whose caption does.
fn find_in_gallery(query: &str) -> Option<&'static str> {
    let q = query.to_lowercase();
    let by = |test: &dyn Fn(&str) -> bool| {
        INDEX
            .iter()
            .find(|(class, _)| test(&class.to_lowercase()))
            .map(|(_, page)| *page)
    };
    by(&|c| c == q)
        .or_else(|| by(&|c| c.starts_with(&q)))
        .or_else(|| by(&|c| c.contains(&q)))
        .or_else(|| {
            PAGES
                .iter()
                .find(|(_, page)| page.to_lowercase().contains(&q))
                .map(|(_, page)| *page)
        })
}

// Not handlers: the form's own methods.
impl GalleryForm {
    /// Shows the page whose caption is `caption`: its category's tab, then
    /// the page in that tab.
    fn show_page(&mut self, caption: &str) -> bool {
        let Some(&(category, _)) = PAGES.iter().find(|p| p.1 == caption) else {
            return false;
        };
        let top = self.controls().Pages;
        self.with_taken_as::<PageControl, _>(top, |app, p| p.select_page_index(app, category));
        let sub = self.sub_pages(category);
        self.with_taken_as::<PageControl, _>(sub, |app, p| {
            let i = p.pages(app).iter().position(|id| {
                app.get::<TabSheet>(*id)
                    .is_some_and(|s| s.ctl.caption() == caption)
            });
            if let Some(i) = i {
                p.select_page_index(app, i);
            }
        });
        self.page_changed();
        true
    }
    /// Names the category and the page shown in the status bar.
    fn page_changed(&mut self) {
        let top = self.controls().Pages;
        let Some(category) = self
            .with_taken_as::<PageControl, _>(top, |app, p| p.active_page_index(app))
            .flatten()
        else {
            return;
        };
        let sub = self.sub_pages(category);
        let page = self
            .with_taken_as::<PageControl, _>(sub, |app, p| {
                p.active_page_index(app)
                    .and_then(|i| p.pages(app).get(i).copied())
                    .and_then(|id| app.get::<TabSheet>(id).map(|s| s.ctl.caption().to_string()))
            })
            .flatten()
            .unwrap_or_default();
        let name = CATEGORIES[category.min(CATEGORIES.len() - 1)];
        self.StatusBar1().set_panel_text(
            0,
            &if name == page {
                page.clone()
            } else {
                format!("{name} > {page}")
            },
        );
        // The preview draws the page for the printer, laid out by now.
        if page == "Web and Print Preview" {
            self.redraw_preview();
        }
    }
    /// The culture preview: a culture's number, money, date and greeting.
    fn show_culture(&mut self, i: usize) {
        let i = i.min(CULTURES.len() - 1);
        let Some(fs) = ccl::i18n::FormatSettings::for_culture(CULTURES[i]) else {
            return;
        };
        let now = ccl::datetime::DateTime::now();
        self.CultureNumber()
            .set_caption(fs.format_float("#,##0.00", 1234567.891));
        self.CultureMoney().set_caption(fs.format_currency(1234.5));
        self.CultureDate()
            .set_caption(fs.format_date_time("dddd, d mmmm yyyy", now));
        self.CultureGreeting().set_caption(GREETINGS[i]);
        self.status(&format!(
            "Culture {}: numbers, money and dates follow its settings.",
            CULTURES[i]
        ));
    }
    /// What was done last, in the status bar.
    fn status(&mut self, text: &str) {
        self.StatusBar1().set_panel_text(1, text);
    }
    /// A dialog's answer, on the dialogs page and in the status bar.
    fn result(&mut self, text: &str) {
        self.DialogResult().set_caption(text);
        self.status(text);
    }
    /// The page for the printer, in the print preview.
    fn redraw_preview(&mut self) {
        self.print_page();
        self.PrintPreview1().load_from_printer();
        ccl::printers::printer(|p| p.abort());
    }
    /// A page for the printer: a heading, text and the chart's data.
    fn print_page(&mut self) {
        ccl::printers::printer(|p| {
            p.title = "CCL Gallery".into();
            p.begin_doc();
            let c = p.canvas();
            let heading = Font {
                name: "Arial".into(),
                size: 20,
                ..Font::default()
            }
            .with_style(FontStyle::Bold);
            c.text_out(
                Point::new(72, 72),
                "The CCL Component Gallery",
                &heading,
                Color::BLACK,
            );
            let body = Font {
                name: "Arial".into(),
                size: 11,
                ..Font::default()
            };
            c.text_out(
                Point::new(72, 110),
                "Printed with ccl::printers: the same canvas as the screen.",
                &body,
                Color::Rgb(60, 60, 60),
            );
            c.line(
                Point::new(72, 130),
                Point::new(523, 130),
                Color::Rgb(0, 102, 204),
                ccl::graphics::PenStyle::Solid,
            );
        });
        // The chart's data, drawn as bars.
        let quarters = ["Q1", "Q2", "Q3", "Q4"];
        let years = [("2025", [12, 18, 15, 22]), ("2026", [14, 21, 19, 27])];
        ccl::printers::printer(|p| {
            let c = p.canvas();
            let font = Font {
                name: "Arial".into(),
                size: 10,
                ..Font::default()
            };
            let base = 420;
            c.text_out(
                Point::new(72, 160),
                "Sales by quarter (units)",
                &Font {
                    size: 13,
                    ..font.clone()
                }
                .with_style(FontStyle::Bold),
                Color::BLACK,
            );
            for (q, name) in quarters.iter().enumerate() {
                let x = 90 + q as i32 * 110;
                for (k, (_, values)) in years.iter().enumerate() {
                    let h = values[q] * 8;
                    c.fill_rect(
                        Rect::new(x + k as i32 * 40, base - h, x + k as i32 * 40 + 34, base),
                        GALLERY_PALETTE[k],
                    );
                }
                c.text_out(Point::new(x + 26, base + 8), name, &font, Color::BLACK);
            }
            c.line(
                Point::new(80, base),
                Point::new(523, base),
                Color::Rgb(90, 90, 90),
                ccl::graphics::PenStyle::Solid,
            );
            for (k, (year, _)) in years.iter().enumerate() {
                let y = base + 36 + k as i32 * 18;
                c.fill_rect(Rect::new(90, y, 102, y + 12), GALLERY_PALETTE[k]);
                c.text_out(Point::new(110, y), year, &font, Color::BLACK);
            }
        });
    }
}
