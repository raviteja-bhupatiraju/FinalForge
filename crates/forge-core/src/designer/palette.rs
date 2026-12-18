//! The tool palette: component classes in collapsible categories with
//! their icons, a filter, and drag & drop onto the designed form (Delphi's
//! Tool Palette).

use ccl::app::App;
use ccl::component::Component;
use ccl::controls::*;
use ccl::event::Event;
use ccl::graphics::{Canvas, Image, TextMetrics, fit_text};
use ccl::messages::*;
use ccl::types::*;

include!(concat!(env!("OUT_DIR"), "/class_purposes.rs"));

/// What `class` is, in one sentence (from the component reference's first line for it), without
/// markup: `None` for a class with none (a package's own).
pub fn class_purpose(class: &str) -> Option<String> {
    let class = ccl::component::modern_class_name(class);
    let at = CLASS_PURPOSES
        .binary_search_by(|(n, _)| (*n).cmp(class))
        .ok()?;
    let text = CLASS_PURPOSES[at].1.replace('`', "");
    // One sentence: up to the first full stop that ends a word.
    let end = text
        .match_indices(". ")
        .next()
        .map_or(text.len(), |(i, _)| i + 1);
    let one = text[..end].trim();
    Some(if one.chars().count() > 140 {
        format!(
            "{}...",
            one.chars().take(137).collect::<String>().trim_end()
        )
    } else {
        one.to_string()
    })
}

/// The tip of a palette item: `Button: A push button that runs code when clicked.`  A class with no
/// sentence (a package's) says which page it is on instead.
pub fn class_tip(class: &str, page: &str) -> String {
    match class_purpose(class) {
        Some(p) => format!("{class}: {p}"),
        None => format!("{class}: a component of the {page} page."),
    }
}

/// A palette page (`Standard`, `Additional`, ...).
#[derive(Clone, Debug)]
pub struct PaletteCategory {
    pub name: String,
    pub classes: Vec<String>,
    pub expanded: bool,
}

/// The categories of the built-in components.
pub fn standard_categories() -> Vec<PaletteCategory> {
    let cat = |name: &str, classes: &[&str]| PaletteCategory {
        name: name.to_string(),
        classes: classes
            .iter()
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .collect(),
        expanded: true,
    };
    // The pages and order of the Lazarus palette, for the classes CCL has
    // (with Delphi's Navigation page and pages of CCL's own for layout and
    // services).
    let pages = vec![
        cat(
            "Standard",
            &[
                "MainMenu",
                "PopupMenu",
                "Button",
                "Label",
                "Edit",
                "Memo",
                "ToggleBox",
                "CheckBox",
                "RadioButton",
                "ListBox",
                "ComboBox",
                "ScrollBar",
                "GroupBox",
                "RadioGroup",
                "CheckGroup",
                "Panel",
                "ActionList",
                "Action",
            ],
        ),
        cat(
            "Additional",
            &[
                "BitBtn",
                "SpeedButton",
                "ColorButton",
                "ToggleSwitch",
                "StaticText",
                "LinkLabel",
                "MarkupLabel",
                "Image",
                "Shape",
                "Bevel",
                "PaintBox",
                "LabeledEdit",
                "MaskEdit",
                "NumberBox",
                "SearchBox",
                "Splitter",
                "CheckListBox",
                "ScrollBox",
                "FlowPanel",
                "GridPanel",
                "StringGrid",
                "DrawGrid",
                "ValueListEditor",
                "PropertyGrid",
                "ColorBox",
                "ColorListBox",
                "ActivityIndicator",
                "ImageList",
            ],
        ),
        cat(
            "Common Controls",
            &[
                "TrackBar",
                "ProgressBar",
                "TreeView",
                "ListView",
                "StatusBar",
                "ToolBar",
                "ToolButton",
                "UpDown",
                "PageControl",
                "TabSheet",
                "TabControl",
                "HeaderControl",
                "RichEdit",
                "RichView",
                "MarkdownView",
                "CodeEdit",
                "DateTimePicker",
                "MonthCalendar",
                "WebView",
                "LogView",
            ],
        ),
        cat(
            "Layout",
            &[
                "StackPanel",
                "PairSplitter",
                "SplitView",
                "CardPanel",
                "Card",
                "Notebook",
                "Page",
                "CategoryPanelGroup",
                "CategoryPanel",
                "CaptionPanel",
                "DividerBevel",
                "ControlList",
                "Viewbox",
                "UniformGrid",
                "DockHost",
            ],
        ),
        cat(
            "Dashboard",
            &[
                "KpiCard",
                "Sparkline",
                "RadialGauge",
                "LinearGauge",
                "HeatMap",
                "Gantt",
                "FlameGraph",
                "GraphView",
            ],
        ),
        cat(
            "Modern",
            &[
                "Chip",
                "ChipGroup",
                "Badge",
                "Avatar",
                "AvatarGroup",
                "Rating",
                "Stepper",
                "Breadcrumb",
                "Skeleton",
                "SkeletonPanel",
                "EmptyState",
                "CommandPalette",
            ],
        ),
        cat(
            "Material",
            &[
                "MdButton",
                "MdFab",
                "MdSwitch",
                "MdCheck",
                "MdRadio",
                "MdSlider",
                "MdProgress",
                "MdTextField",
                "MdCard",
                "MdListTile",
                "MdAppBar",
                "MdNavBar",
                "MdSegmented",
                "MdText",
                "MdDivider",
            ],
        ),
        cat("Media", &["LottieView", "MediaPlayer"]),
        cat(
            "Navigation",
            &[
                "TabBar",
                "TabSet",
                "ButtonGroup",
                "CategoryButtons",
                "NavigationPane",
                "PageList",
                "PageListTreeView",
                "Wizard",
                "ButtonPanel",
                "EmbeddedFormPanel",
            ],
        ),
        cat(
            "Dialogs and Printing",
            &[
                "OpenDialog",
                "SaveDialog",
                "SelectDirectoryDialog",
                "ColorDialog",
                "FontDialog",
                "FindDialog",
                "ReplaceDialog",
                "PrintDialog",
                "PrinterSetupDialog",
                "PageSetupDialog",
                "PrintDocument",
                "PrintPreview",
                "TaskDialog",
                "CalendarDialog",
                "CalculatorDialog",
                "ProgressDialog",
                "DSADialog",
                "LoginDialog",
                "DualListDialog",
            ],
        ),
        cat(
            "System",
            &[
                "Timer",
                "IdleTimer",
                "TrayIcon",
                "BalloonHint",
                "DesktopAlert",
                "PopupNotifier",
                "ApplicationEvents",
                "ApplicationProperties",
                "ClipboardMonitor",
                "Thread",
                "Process",
                "ChangeNotify",
                "Toast",
                "AppLifecycle",
                "Animator",
            ],
        ),
        cat(
            "Services",
            &[
                "AppInstances",
                "MRUManager",
                "SearchFiles",
                "StrHolder",
                "MultiStringHolder",
                "UndoStack",
                "AppSettings",
                "HelpProvider",
            ],
        ),
        cat(
            "Data Access",
            &data_classes(&[
                "DataSource",
                "BindingSource",
                "Binding",
                "ListBinding",
                "ObjectDataSet",
                "MemDataSet",
                "CSVDataSet",
                "ParquetDataSet",
                "SQLiteConnection",
                "SQLiteTable",
                "SQLiteQuery",
                "PostgreSQLConnection",
                "PostgreSQLTable",
                "PostgreSQLQuery",
                "MySQLConnection",
                "MySQLTable",
                "MySQLQuery",
                "ODBCConnection",
                "ODBCTable",
                "ODBCQuery",
                "SQLTransaction",
                "SQLScript",
                "StoredProc",
                "MetaInfoQuery",
                "EventAlerter",
                "TraceFile",
                "UpdateSQL",
                "SchemaAdapter",
                "BatchMove",
                "DataSetExporter",
            ]),
        ),
        cat(
            "Data Controls",
            &data_classes(&[
                "DBGrid",
                "DBNavigator",
                "DBLookupComboBox",
                "DBLookupListBox",
                "DBRadioGroup",
            ]),
        ),
        cat(
            "Extended Edits",
            &[
                "SpinEdit",
                "FloatSpinEdit",
                "EditButton",
                "FileNameEdit",
                "DirectoryEdit",
                "DateEdit",
                "TimeEdit",
                "CalcEdit",
                "HotKey",
                "ValidateEdit",
                "DomainUpDown",
            ],
        ),
        cat(
            "Extended Lists",
            &[
                "ComboBoxEx",
                "CheckComboBox",
                "ImageListBox",
                "ListFilterEdit",
                "ListViewFilterEdit",
                "TreeFilterEdit",
            ],
        ),
        cat(
            "Storage",
            &[
                "AppStorage",
                "IniFileStorage",
                "XMLStorage",
                "JSONStorage",
                "FormStorage",
            ],
        ),
        cat(
            "Validation",
            &[
                "Validators",
                "RequiredFieldValidator",
                "RangeValidator",
                "CompareValidator",
                "ControlsCompareValidator",
                "RegularExpressionValidator",
                "CustomValidator",
                "ValidationSummary",
                "ValidationSummaryList",
                "ErrorIndicator",
            ],
        ),
    ];
    pages
        .into_iter()
        .filter(|c| !c.classes.is_empty())
        .collect()
}

/// Of the data component classes, those that can open: a dataset when
/// its engine is there (Final Forge's come from the data package), the SQL
/// components when an SQL engine is, the others always (a `MemDataSet`
/// needs no engine).
fn data_classes(classes: &[&'static str]) -> Vec<&'static str> {
    use ccl::db::engine;
    let sql = ["sqlite", "duckdb", "postgres", "mysql", "odbc"]
        .into_iter()
        .any(engine::available);
    classes
        .iter()
        .copied()
        .filter(|c| match ccl::db::engine_of(c) {
            Some(e) => engine::available(e),
            // The components of any SQL connection need one there.
            None => {
                !(c.starts_with("SQL")
                    || matches!(
                        *c,
                        "StoredProc" | "MetaInfoQuery" | "EventAlerter" | "UpdateSQL"
                    ))
                    || sql
            }
        })
        .collect()
}

/// The event a double click on a component of `class` creates a handler
/// for, when it is not `OnClick` (Delphi's default events; a class with
/// neither gets its first event).
pub fn default_event(class: &str) -> Option<&'static str> {
    Some(match ccl::component::modern_class_name(class) {
        "PaintBox" | "Image" => "OnPaint",
        "Shape" => "OnShapeClick",
        "ColorButton" => "OnColorChanged",
        "LinkLabel" | "MarkupLabel" => "OnLinkClick",
        "NumberBox" => "OnChangeValue",
        "MdSwitch" | "MdCheck" | "MdRadio" | "MdSlider" => "OnChange",
        "MdNavBar" | "MdSegmented" => "OnSelect",
        "MdAppBar" => "OnAction",
        "SearchBox" => "OnInvokeSearch",
        "DrawGrid" => "OnDrawCell",
        "PairSplitter" => "OnMoved",
        "SplitView" => "OnOpened",
        "CardPanel" => "OnCardChange",
        "Notebook" => "OnPageChanged",
        "CategoryPanel" | "RollOut" => "OnExpand",
        "CaptionPanel" | "ButtonPanel" => "OnButtonClick",
        "ControlList" => "OnBeforeDrawItem",
        "TabBar" | "TabSet" | "NavigationPane" | "PageList" | "ClipboardMonitor" | "StrHolder"
        | "HotKey" | "ComboBoxEx" | "DBLookupComboBox" | "DBLookupListBox" | "DBRadioGroup" => {
            "OnChange"
        }
        "ButtonGroup" | "CategoryButtons" => "OnButtonClicked",
        "Wizard" => "OnActivePageChanged",
        "EmbeddedFormPanel" => "OnFormEmbedded",
        "CalendarDialog" | "CalculatorDialog" | "DSADialog" | "DualListDialog" | "BalloonHint"
        | "PopupNotifier" => "OnClose",
        "ProgressDialog" => "OnProgress",
        "LoginDialog" => "OnCheck",
        "IdleTimer" => "OnTimer",
        "DesktopAlert" => "OnMessageClick",
        "ApplicationEvents" | "ApplicationProperties" => "OnException",
        "Thread" => "OnBegin",
        "Process" => "OnReadData",
        "ChangeNotify" => "OnChangeNotify",
        "AppInstances" => "OnCmdLineReceived",
        "MRUManager" => "OnRecentFile",
        "SearchFiles" => "OnFindFile",
        "DateEdit" => "OnAcceptDate",
        "TimeEdit" => "OnAcceptTime",
        "CalcEdit" => "OnAcceptValue",
        "ValidateEdit" => "OnValueChanged",
        "CheckComboBox" => "OnItemChange",
        "ListFilterEdit" | "ListViewFilterEdit" | "TreeFilterEdit" => "OnFilterItem",
        "PrintPreview" => "OnPageChange",
        "CustomValidator" => "OnValidate",
        "BindingSource" => "OnCurrentChanged",
        "Binding" => "OnBindingComplete",
        "PropertyGrid" => "OnPropertyValueChanged",
        "ValidationSummaryList" => "OnErrorClick",
        "CommandAction" => "OnExecute",
        "UndoStack" => "OnChange",
        "Toast" => "OnActivated",
        "AppSettings" => "OnSettingChanged",
        "AppLifecycle" => "OnRestarting",
        "LogView" => "OnRecordDblClick",
        "DomainUpDown" => "OnSelectedItemChanged",
        "Animator" => "OnFinished",
        "HelpProvider" => "OnHelpRequested",
        "PrintDocument" => "OnPrintPage",
        _ => return None,
    })
}

/// The class a palette event is about.
#[derive(Clone, Debug, PartialEq)]
pub struct PaletteArgs {
    pub class: Option<String>,
}

/// A class dragged from the palette was dropped at `pos` (the palette's
/// client coordinates; `App::client_to_form` maps them once it is back).
#[derive(Clone, Debug, PartialEq)]
pub struct PaletteDropArgs {
    pub class: String,
    pub pos: Point,
}

/// A class is being dragged from the palette: the pointer is at `pos`
/// (the palette's client coordinates), or the drag ended (`None`).
#[derive(Clone, Debug, PartialEq)]
pub struct PaletteDragArgs {
    pub class: String,
    pub pos: Option<Point>,
}

/// The image that follows the pointer while `class` is dragged from the
/// palette: its icon on a translucent card.
pub fn drag_image(class: &str) -> Image {
    const SIZE: i32 = 28;
    let mut img = Image::new(SIZE, SIZE);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let edge = x == 0 || y == 0 || x == SIZE - 1 || y == SIZE - 1;
            let corner = (x == 0 || x == SIZE - 1) && (y == 0 || y == SIZE - 1);
            if !corner {
                img.set_pixel(x, y, if edge { 0xFF00_78D7 } else { 0xD8FF_FFFF });
            }
        }
    }
    let g = ccl::glyphs::class_glyph(class);
    let (ox, oy) = ((SIZE - g.width) / 2, (SIZE - g.height) / 2);
    for y in 0..g.height {
        for x in 0..g.width {
            let px = g.pixel(x, y);
            if px >> 24 >= 128 {
                img.set_pixel(ox + x, oy + y, px | 0xFF00_0000);
            }
        }
    }
    img
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Header(usize),
    Item(usize, usize),
}

/// The tool palette control.
#[derive(Debug)]
pub struct ComponentPalette {
    pub ctl: ControlBase,
    pub(crate) categories: Vec<PaletteCategory>,
    filter: String,
    /// Classes not offered now (visual controls while a data module is
    /// designed).
    hidden: std::collections::HashSet<String>,
    selected: Option<String>,
    hot: Option<Row>,
    top: usize,
    pub(crate) item_height: i32,
    /// `(class, press point, dragging)` between press and release.
    press: Option<(String, Point, bool)>,
    thumb_grab: Option<i32>,
    /// Fired when the pointer moves onto an item (its class) or off the items (`None`).
    pub on_hover: Event<PaletteArgs>,
    /// Fired when a class is picked (click) or the pick is cleared.
    pub on_select: Event<PaletteArgs>,
    /// Fired on double click / Enter: add the class at a default place.
    pub on_activate: Event<PaletteArgs>,
    pub on_drop: Event<PaletteDropArgs>,
    /// Fired on every move of a drag, and with `pos: None` when it ends.
    pub on_drag_over: Event<PaletteDragArgs>,
}

impl Default for ComponentPalette {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(200, 300);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        let mut p = ComponentPalette {
            ctl,
            categories: standard_categories(),
            filter: String::new(),
            hidden: std::collections::HashSet::new(),
            selected: None,
            hot: None,
            top: 0,
            item_height: 22,
            press: None,
            thumb_grab: None,
            on_hover: Event::new(),
            on_select: Event::new(),
            on_activate: Event::new(),
            on_drop: Event::new(),
            on_drag_over: Event::new(),
        };
        p.ctl.set_hint(p.summary());
        p
    }
}

impl ComponentPalette {
    ccl::property! {
        /// `ItemHeight`: minimum row height in pixels.
        item_height, set_item_height: i32 => Dirty::PAINT;
    }
    /// `Categories`: the palette pages and their classes.
    pub fn categories(&self) -> &[PaletteCategory] {
        &self.categories
    }
    /// `Categories`: mutable access to the palette pages; repaints.
    pub fn categories_mut(&mut self) -> &mut Vec<PaletteCategory> {
        self.ctl.invalidate();
        &mut self.categories
    }
    /// `Categories`: replaces the palette pages.
    pub fn set_categories(&mut self, categories: Vec<PaletteCategory>) {
        self.categories = categories;
        self.top = 0;
        self.ctl.set_hint(self.summary());
        self.ctl.invalidate();
    }
    pub fn filter(&self) -> &str {
        &self.filter
    }
    /// Opens (or closes) every category: the Expand All / Collapse All
    /// buttons.
    pub fn set_all_expanded(&mut self, m: &dyn TextMetrics, open: bool) {
        for c in &mut self.categories {
            c.expanded = open;
        }
        self.clamp_top(m);
        self.ctl.invalidate();
    }
    /// Shows only classes containing `text` (case-insensitive).
    pub fn set_filter(&mut self, text: impl Into<String>) {
        self.filter = text.into();
        self.top = 0;
        self.ctl.invalidate();
    }
    /// Hides `classes` (a data module offers non-visual components only);
    /// empty shows every class again.
    pub fn set_hidden(&mut self, classes: std::collections::HashSet<String>) {
        if classes != self.hidden {
            if self.selected.as_ref().is_some_and(|s| classes.contains(s)) {
                self.selected = None;
            }
            self.hidden = classes;
            self.top = 0;
            self.ctl.set_hint(self.summary());
            self.ctl.invalidate();
        }
    }
    /// Whether `class` is offered now (on the palette and not hidden).
    pub fn offers(&self, class: &str) -> bool {
        !self.hidden.contains(class)
            && self
                .categories
                .iter()
                .any(|c| c.classes.iter().any(|k| k == class))
    }
    /// The picked class (what a click on the form creates).
    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }
    /// Sets the picked class without events.
    pub fn set_selected(&mut self, class: Option<String>) {
        if class != self.selected {
            self.selected = class;
            self.ctl.invalidate();
        }
    }
    /// Every class on the palette, in order.
    pub fn classes(&self) -> Vec<String> {
        self.categories
            .iter()
            .flat_map(|c| c.classes.iter().cloned())
            .collect()
    }
    fn rows(&self) -> Vec<Row> {
        // Lowered once, not per class (rows are recomputed on every move).
        let filter = self.filter.to_ascii_lowercase();
        let matches = |class: &str| {
            !self.hidden.contains(class)
                && (filter.is_empty() || class.to_ascii_lowercase().contains(&filter))
        };
        let mut out = Vec::new();
        for (ci, c) in self.categories.iter().enumerate() {
            let items: Vec<usize> = c
                .classes
                .iter()
                .enumerate()
                .filter(|(_, k)| matches(k.as_str()))
                .map(|(i, _)| i)
                .collect();
            if items.is_empty() {
                continue;
            }
            out.push(Row::Header(ci));
            if c.expanded || !self.filter.is_empty() {
                out.extend(items.into_iter().map(|i| Row::Item(ci, i)));
            }
        }
        out
    }
    /// `(shown, total)`: how many components the filter shows now, and how many the palette offers
    /// (hidden ones not counted either way).  Counted from the categories every time.
    pub fn component_counts(&self) -> (usize, usize) {
        let filter = self.filter.to_ascii_lowercase();
        let mut shown = 0;
        let mut total = 0;
        for k in self.categories.iter().flat_map(|c| c.classes.iter()) {
            if self.hidden.contains(k.as_str()) {
                continue;
            }
            total += 1;
            if filter.is_empty() || k.to_ascii_lowercase().contains(&filter) {
                shown += 1;
            }
        }
        (shown, total)
    }
    /// The footer line (and the screen readers' count): `24 components`, while filtering
    /// `3 of 24 components`, or `No components match`.
    pub fn count_caption(&self) -> String {
        use crate::l10n::tr_args;
        let (shown, total) = self.component_counts();
        if self.filter.is_empty() {
            if total == 1 {
                tr_args("{n} component", &[("n", total.to_string())])
            } else {
                tr_args("{n} components", &[("n", total.to_string())])
            }
        } else if shown == 0 {
            crate::l10n::tr("No components match")
        } else {
            tr_args(
                "{m} of {n} components",
                &[("m", shown.to_string()), ("n", total.to_string())],
            )
        }
    }
    /// How many components category `ci` shows now (the filter and hidden ones applied).
    fn count_in(&self, ci: usize) -> usize {
        let filter = self.filter.to_ascii_lowercase();
        self.categories.get(ci).map_or(0, |c| {
            c.classes
                .iter()
                .filter(|k| {
                    !self.hidden.contains(k.as_str())
                        && (filter.is_empty() || k.to_ascii_lowercase().contains(&filter))
                })
                .count()
        })
    }
    fn page_of(&self, row: Row) -> Option<&str> {
        match row {
            Row::Header(ci) | Row::Item(ci, _) => self.categories.get(ci).map(|c| c.name.as_str()),
        }
    }

    fn class_of(&self, row: Row) -> Option<&str> {
        match row {
            Row::Item(c, i) => self
                .categories
                .get(c)
                .and_then(|c| c.classes.get(i))
                .map(|s| s.as_str()),
            Row::Header(_) => None,
        }
    }
    /// Row height in pixels: one character cell on a grid device.
    pub fn row_height(&self, m: &dyn TextMetrics) -> i32 {
        match m.character_cell() {
            Some(c) => c.cy,
            None => self
                .item_height
                .min(ccl::styles::tokens::current().metrics.row_height)
                .max(m.text_height(&self.ctl.font) + 4),
        }
    }
    fn page_rows(&self, m: &dyn TextMetrics) -> usize {
        (self.list_height(m) / self.row_height(m).max(1)).max(1) as usize
    }
    /// The height of the component list: the client area less the count footer's row.
    fn list_height(&self, m: &dyn TextMetrics) -> i32 {
        let rh = self.row_height(m);
        (self.client_height() - rh).max(rh)
    }
    fn clamp_top(&mut self, m: &dyn TextMetrics) {
        let total = self.rows().len();
        self.top = self.top.min(total.saturating_sub(self.page_rows(m)));
    }
    fn scrollbar(&self, m: &dyn TextMetrics) -> Option<(Rect, Rect)> {
        let total = self.rows().len() as i32;
        let page = self.page_rows(m) as i32;
        if total <= page {
            return None;
        }
        let cr = self.client_rect();
        let w = m.character_cell().map_or(14, |c| c.cx);
        let track = Rect::new(cr.right - w, 0, cr.right, self.list_height(m));
        let th = (track.height() * page / total).max(w.min(track.height()));
        let ty = (track.height() - th) * self.top as i32 / (total - page).max(1);
        Some((track, Rect::new(track.left, ty, track.right, ty + th)))
    }
    fn row_at(&self, m: &dyn TextMetrics, y: i32) -> Option<Row> {
        if y < 0 || y >= self.list_height(m) {
            return None;
        }
        self.rows()
            .get(self.top + (y / self.row_height(m).max(1)) as usize)
            .copied()
    }
    fn pick(&mut self, app: &mut App, class: Option<String>) {
        self.set_selected(class.clone());
        let mut a = PaletteArgs { class };
        ccl::fire!(self.on_select, app, self, &mut a);
    }
    /// Ends a drag without dropping (Escape, or released over the palette).
    fn cancel_drag(&mut self, app: &mut App) {
        if let Some((class, _, true)) = self.press.take() {
            self.ctl.set_cursor(Cursor::Default);
            app.show_drag_image(None);
            let mut a = PaletteDragArgs { class, pos: None };
            ccl::fire!(self.on_drag_over, app, self, &mut a);
        }
    }
    /// The palette's own hint (away from an item): how many components it offers, on how many pages
    /// (hidden ones and the filter not counted: the whole palette).
    pub fn summary(&self) -> String {
        let per_page = self.categories.iter().map(|c| {
            c.classes
                .iter()
                .filter(|k| !self.hidden.contains(k.as_str()))
                .count()
        });
        let (total, pages) = per_page.fold((0, 0), |(t, p), n| (t + n, p + usize::from(n > 0)));
        format!(
            "Tool Palette: {total} components on {pages} pages. Hover one to see what it does; drag it onto the form or double-click it."
        )
    }

    /// The tip of `class` (what it is), as the item shows it.
    pub fn tip_of(&self, class: &str) -> String {
        let page = self
            .categories
            .iter()
            .find(|c| c.classes.iter().any(|k| k == class))
            .map_or("", |c| c.name.as_str());
        class_tip(class, page)
    }

    /// The item under the pointer changed: its tip is the control's hint, and `on_hover` tells the
    /// IDE (the status bar says what the component is).
    fn hover_changed(&mut self, app: &mut App) {
        let (class, tip) = match self.hot {
            Some(row @ Row::Item(c, _)) => match self.class_of(row) {
                Some(class) => {
                    let tip = class_tip(
                        class,
                        self.categories.get(c).map_or("", |p| p.name.as_str()),
                    );
                    (Some(class.to_string()), tip)
                }
                None => (None, self.summary()),
            },
            _ => (None, self.summary()),
        };
        self.ctl.set_hint(tip);
        let mut a = PaletteArgs { class };
        ccl::fire!(self.on_hover, app, self, &mut a);
    }

    fn scroll_by(&mut self, m: &dyn TextMetrics, rows: i32) {
        let t = (self.top as i32 + rows).max(0) as usize;
        self.top = t;
        self.clamp_top(m);
        self.ctl.invalidate();
    }
}

ccl::impl_component!(ComponentPalette, class = "ComponentPalette", control = ctl);

impl Component for ComponentPalette {}

impl Control for ComponentPalette {
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::RETURN
                | VirtualKey::ESCAPE
                | VirtualKey::LEFT
                | VirtualKey::RIGHT
        )
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        ccl::fire!(self.ctl.on_mouse_down, app, self, args);
        let p = Point::new(args.x, args.y);
        let m = app.metrics();
        if let Some((track, thumb)) = self.scrollbar(m)
            && track.contains(p)
        {
            if thumb.contains(p) {
                self.thumb_grab = Some(p.y - thumb.top);
            } else {
                let page = self.page_rows(m) as i32;
                self.scroll_by(app.metrics(), if p.y < thumb.top { -page } else { page });
            }
            return;
        }
        if args.button != MouseButton::Left {
            return;
        }
        match self.row_at(app.metrics(), p.y) {
            Some(Row::Header(c)) => {
                if self.filter.is_empty() {
                    self.categories[c].expanded = !self.categories[c].expanded;
                    self.clamp_top(app.metrics());
                    self.ctl.invalidate();
                }
            }
            Some(row @ Row::Item(..)) => {
                let class = self.class_of(row).map(|s| s.to_string());
                if let Some(cl) = &class {
                    self.press = Some((cl.clone(), p, false));
                }
                // A second click on the picked class clears the pick.
                if class.is_some() && class == self.selected {
                    self.pick(app, None);
                } else {
                    self.pick(app, class);
                }
            }
            None => {}
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        ccl::fire!(self.ctl.on_mouse_move, app, self, args);
        let p = Point::new(args.x, args.y);
        if let Some(grab) = self.thumb_grab {
            let m = app.metrics();
            if let Some((track, thumb)) = self.scrollbar(m) {
                let total = self.rows().len() as i32;
                let page = self.page_rows(m) as i32;
                let span = (track.height() - thumb.height()).max(1);
                let y = (p.y - grab).clamp(0, span);
                self.top = ((y * (total - page).max(0) + span / 2) / span).max(0) as usize;
                self.clamp_top(app.metrics());
                self.ctl.invalidate();
            }
            return;
        }
        if let Some((class, start, dragging)) = &mut self.press {
            if !*dragging && (p.x - start.x).abs() + (p.y - start.y).abs() > 6 {
                *dragging = true;
                self.ctl.set_cursor(Cursor::Drag);
            }
            if *dragging {
                let class = class.clone();
                app.show_drag_image(Some(&drag_image(&class)));
                let mut a = PaletteDragArgs {
                    class,
                    pos: Some(p),
                };
                ccl::fire!(self.on_drag_over, app, self, &mut a);
            }
            return;
        }
        let hot = self
            .row_at(app.metrics(), p.y)
            .filter(|_| p.x >= 0 && p.x < self.client_width());
        if hot != self.hot {
            self.hot = hot;
            self.ctl.invalidate();
            self.hover_changed(app);
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        ccl::fire!(self.ctl.on_mouse_up, app, self, args);
        self.thumb_grab = None;
        if let Some((class, _, dragging)) = self.press.take()
            && dragging
        {
            self.ctl.set_cursor(Cursor::Default);
            app.show_drag_image(None);
            let mut a = PaletteDragArgs {
                class: class.clone(),
                pos: None,
            };
            ccl::fire!(self.on_drag_over, app, self, &mut a);
            // In the palette's client coordinates: the palette is taken
            // out of the app during this call, so it cannot be mapped
            // to the form here.
            let pos = Point::new(args.x, args.y);
            let inside = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height())
                .contains(Point::new(args.x, args.y));
            if !inside {
                self.set_selected(Some(class.clone()));
                let mut a = PaletteDropArgs { class, pos };
                ccl::fire!(self.on_drop, app, self, &mut a);
            }
        }
    }
    fn mouse_leave(&mut self, app: &mut App) {
        ccl::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        if self.hot.take().is_some() {
            self.ctl.invalidate();
            self.hover_changed(app);
        }
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        ccl::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if !args.handled {
            self.scroll_by(app.metrics(), if args.delta > 0 { -3 } else { 3 });
            args.handled = true;
        }
    }
    fn dbl_click(&mut self, app: &mut App) {
        ccl::fire!(self.ctl.on_dbl_click, app, self, &mut ());
        if let Some(class) = self.selected.clone() {
            let mut a = PaletteArgs { class: Some(class) };
            ccl::fire!(self.on_activate, app, self, &mut a);
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        ccl::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        if key == VirtualKey::ESCAPE && self.press.as_ref().is_some_and(|p| p.2) {
            self.cancel_drag(app);
            args.key = None;
            return;
        }
        let items: Vec<String> = self
            .rows()
            .into_iter()
            .filter_map(|r| self.class_of(r).map(|s| s.to_string()))
            .collect();
        let cur = self
            .selected
            .as_ref()
            .and_then(|s| items.iter().position(|i| i == s));
        match key {
            VirtualKey::DOWN | VirtualKey::UP if !items.is_empty() => {
                let next = match (cur, key == VirtualKey::DOWN) {
                    (None, _) => 0,
                    (Some(i), true) => (i + 1).min(items.len() - 1),
                    (Some(i), false) => i.saturating_sub(1),
                };
                let class = items[next].clone();
                // Keep it in view.
                let rows = self.rows();
                if let Some(ri) = rows
                    .iter()
                    .position(|r| self.class_of(*r) == Some(class.as_str()))
                {
                    let page = self.page_rows(app.metrics());
                    if ri < self.top {
                        self.top = ri;
                    } else if ri >= self.top + page {
                        self.top = ri + 1 - page;
                    }
                }
                self.pick(app, Some(class));
            }
            VirtualKey::RETURN => {
                if let Some(class) = self.selected.clone() {
                    let mut a = PaletteArgs { class: Some(class) };
                    ccl::fire!(self.on_activate, app, self, &mut a);
                }
            }
            VirtualKey::ESCAPE => self.pick(app, None),
            _ => return,
        }
        args.key = None;
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let bounds = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(bounds, info.color);
        let coarse = c.character_cell().is_some();
        let rh = self.row_height(c);
        let sb = self.scrollbar(c);
        let right = sb.map_or_else(|| self.client_width(), |(t, _)| t.left);
        let text = if info.enabled {
            Color::WINDOW_TEXT
        } else {
            Color::GRAY_TEXT
        };
        let cell = c.character_cell().map_or(0, |cc| cc.cx);
        let list_h = self.list_height(c);
        for (i, row) in self.rows().into_iter().enumerate().skip(self.top) {
            let y = (i - self.top) as i32 * rh;
            if y >= list_h {
                break;
            }
            let r = Rect::new(0, y, right, y + rh);
            match row {
                Row::Header(ci) => {
                    let cat = &self.categories[ci];
                    let open = cat.expanded || !self.filter.is_empty();
                    if coarse {
                        let t = format!(
                            "{} {}",
                            if open { "-" } else { "+" },
                            crate::l10n::tr(&cat.name)
                        );
                        c.text_rect(
                            r,
                            &t,
                            &info.font,
                            text,
                            Alignment::LeftJustify,
                            TextLayout::Center,
                        );
                    } else {
                        // A light header: the face tint, a hairline under it, a quiet
                        // chevron, the name in semibold and the item count at the right.
                        let t = ccl::styles::tokens::current();
                        c.fill_rect(r, t.face);
                        c.line(
                            Point::new(0, r.bottom - 1),
                            Point::new(right - 1, r.bottom - 1),
                            t.border,
                            ccl::graphics::PenStyle::Solid,
                        );
                        let (tx, ty) = (8, y + rh / 2);
                        for k in 0..4 {
                            if open {
                                c.line(
                                    Point::new(tx - 3 + k, ty - 2 + k),
                                    Point::new(tx + 3 - k, ty - 2 + k),
                                    t.text_muted,
                                    ccl::graphics::PenStyle::Solid,
                                );
                            } else {
                                c.line(
                                    Point::new(tx - 2 + k, ty - 3 + k),
                                    Point::new(tx - 2 + k, ty + 3 - k),
                                    t.text_muted,
                                    ccl::graphics::PenStyle::Solid,
                                );
                            }
                        }
                        let font = info.font.clone().with_style(FontStyle::Bold);
                        let count = self.count_in(ci).to_string();
                        let cw = c.text_width(&count, &info.font) + 8;
                        c.text_rect(
                            Rect::new(18, y, (right - cw).max(18), y + rh),
                            &crate::l10n::tr(&cat.name),
                            &font,
                            text,
                            Alignment::LeftJustify,
                            TextLayout::Center,
                        );
                        c.text_rect(
                            Rect::new((right - cw).max(18), y, right, y + rh),
                            &count,
                            &info.font,
                            t.text_muted,
                            Alignment::LeftJustify,
                            TextLayout::Center,
                        );
                    }
                }
                Row::Item(..) => {
                    let class = self.class_of(row).unwrap_or("");
                    let selected = self.selected.as_deref() == Some(class);
                    if selected {
                        if coarse {
                            c.fill_rect(r, Color::HIGHLIGHT);
                        } else {
                            c.fill_rect(r, ccl::comctrls::down_fill());
                            c.frame_rect(r, ccl::comctrls::down_frame());
                        }
                    } else if self.hot == Some(row) && !coarse {
                        c.fill_rect(r, ccl::comctrls::hot_fill());
                    }
                    let fg = if selected && coarse {
                        Color::HIGHLIGHT_TEXT
                    } else {
                        text
                    };
                    let tx = if coarse {
                        let page = self.page_of(row).unwrap_or("");
                        let symbol = super::class_icons::cell_symbol(class, page).to_string();
                        c.text_rect(
                            Rect::new(cell, y, 2 * cell, y + rh),
                            &symbol,
                            &info.font,
                            fg,
                            Alignment::Center,
                            TextLayout::Center,
                        );
                        3 * cell
                    } else {
                        if let Some(g) = super::class_icons::lucide_glyph(
                            class,
                            16,
                            if selected { Color::WINDOW_TEXT } else { fg },
                        ) {
                            // One family: a Lucide outline icon in the text color.
                            c.draw_image(Point::new(20, y + (rh - g.height) / 2), &g);
                        } else {
                            let g = ccl::glyphs::class_glyph(class);
                            c.draw_image(
                                Point::new(20, y + (rh - g.height) / 2),
                                ccl::styles::adapt_image(&g).as_deref().unwrap_or(&g),
                            );
                        }
                        42
                    };
                    let t = fit_text(c, &crate::l10n::tr(class), (right - tx).max(0), &info.font);
                    c.text_rect(
                        Rect::new(tx, y, right, y + rh),
                        &t,
                        &info.font,
                        fg,
                        Alignment::LeftJustify,
                        TextLayout::Center,
                    );
                }
            }
        }
        // The footer: how many components the palette offers (and how many match the filter).
        let foot = Rect::new(0, list_h, self.client_width(), list_h + rh);
        c.fill_rect(foot, info.color);
        if !coarse {
            let t = ccl::styles::tokens::current();
            c.line(
                Point::new(0, foot.top),
                Point::new(foot.right - 1, foot.top),
                t.border,
                ccl::graphics::PenStyle::Solid,
            );
        }
        c.text_rect(
            Rect::new(
                if coarse { cell } else { 8 },
                foot.top,
                foot.right,
                foot.bottom,
            ),
            &self.count_caption(),
            &info.font,
            if coarse {
                text
            } else {
                ccl::styles::tokens::current().text_muted
            },
            Alignment::LeftJustify,
            TextLayout::Center,
        );
        if let Some((track, thumb)) = sb {
            if coarse {
                c.text_rect(
                    thumb,
                    "#",
                    &info.font,
                    text,
                    Alignment::Center,
                    TextLayout::Top,
                );
            } else {
                c.fill_rect(track, ccl::styles::adapt(Color::Rgb(240, 240, 240)));
                c.fill_rect(
                    thumb.inflate(-3, -1),
                    ccl::styles::adapt(Color::Rgb(192, 192, 192)),
                );
            }
        }
    }
}

ccl::published! { impl ComponentPalette { @base ctl; } }

/// Screen readers get `Tool Palette, 24 components` (or the filtered count), read live.
pub fn register_accessibility() {
    ccl::access::set_class_accessible_info::<ComponentPalette>(|p, _app, info| {
        info.name = format!("{}, {}", crate::l10n::tr("Tool Palette"), p.count_caption());
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Registered classes that are not on the palette on purpose: forms,
    /// frames, the children their parents (or editors) make, other names
    /// of palette classes, and the standard actions (the action list
    /// editor makes them).
    const NOT_ON_THE_PALETTE: &[&str] = &[
        "Form",
        "DataModule",
        "Frame",
        "MenuItem",
        "NavPanePage",
        "WizardPage",
        "PairSplitterSide",
        "RollOut",
        "GroupHeader",
        "ErrorControl",
        "OverlayPanel",
        "Ribbon",
    ];

    #[test]
    fn no_page_has_a_vague_name() {
        for c in standard_categories() {
            assert!(
                !matches!(
                    c.name.as_str(),
                    "Misc" | "Extra" | "Other" | "Others" | "Various"
                ),
                "{}",
                c.name
            );
        }
    }

    #[test]
    fn every_palette_class_says_what_it_is() {
        let none: Vec<String> = standard_categories()
            .into_iter()
            .flat_map(|c| c.classes)
            .filter(|c| class_purpose(c).is_none())
            .collect();
        assert!(
            none.is_empty(),
            "no line in docs/src/components.toml for: {none:?}"
        );
        assert_eq!(
            class_tip("Button", "Standard"),
            "Button: A push button that runs code when clicked."
        );
        // One sentence, no markup; a class of a package says its page.
        assert!(!class_tip("DBNavigator", "Data Controls").contains('`'));
        assert!(
            class_purpose("CodeEdit")
                .unwrap()
                .starts_with("A code editor: syntax highlighting")
                && class_purpose("CodeEdit").unwrap().chars().count() <= 140
        );
        assert_eq!(
            class_tip("PackageThing", "Extras"),
            "PackageThing: a component of the Extras page."
        );
    }

    #[test]
    fn the_palette_hint_says_how_many_components_it_offers() {
        let mut p = super::ComponentPalette::default();
        let total: usize = standard_categories().iter().map(|c| c.classes.len()).sum();
        assert!(
            p.ctl
                .hint()
                .starts_with(&format!("Tool Palette: {total} components on ")),
            "{}",
            p.ctl.hint()
        );
        p.set_hidden(["Button".to_string()].into_iter().collect());
        assert!(
            p.ctl
                .hint()
                .starts_with(&format!("Tool Palette: {} components on ", total - 1)),
            "{}",
            p.ctl.hint()
        );
    }

    #[test]
    fn every_class_is_on_the_palette() {
        let app = App::headless();
        let on: Vec<String> = standard_categories()
            .into_iter()
            .flat_map(|c| c.classes)
            .collect();
        let actions: Vec<&str> = ccl::actnlist::standard_actions()
            .iter()
            .map(|a| a.class_name())
            .collect();
        // The engines' classes show with their engine (the data package).
        let engine = |c: &str| ccl::db::engine_of(c).is_some() || c.starts_with("SQL");
        let missing: Vec<&String> = app
            .classes
            .names()
            .iter()
            .filter(|n| {
                !on.contains(n)
                    && !NOT_ON_THE_PALETTE.contains(&n.as_str())
                    && !actions.contains(&n.as_str())
                    && !engine(n)
            })
            .collect();
        assert!(
            missing.is_empty(),
            "registered but not on the palette: {missing:?}"
        );
        let unknown: Vec<&String> = on.iter().filter(|c| !app.classes.contains(c)).collect();
        assert!(
            unknown.is_empty(),
            "on the palette but not registered: {unknown:?}"
        );
        let mut seen = std::collections::HashSet::new();
        assert!(on.iter().all(|c| seen.insert(c)), "a class on two pages");
    }

    #[test]
    fn default_events_exist() {
        let app = App::headless();
        for class in app.classes.names() {
            if let Some(event) = default_event(class) {
                let c = app.classes.construct(class).unwrap();
                assert!(
                    c.prop_list()
                        .iter()
                        .any(|p| p.name == event && p.kind == ccl::reflect::PropKind::Event),
                    "{class}.{event}"
                );
            }
        }
    }

    #[test]
    fn every_palette_class_has_a_glyph_of_its_own() {
        let generic = ccl::glyphs::class_glyph("NoSuchClass");
        let same =
            |a: &Image, b: &Image| (0..16).all(|y| (0..16).all(|x| a.pixel(x, y) == b.pixel(x, y)));
        let missing: Vec<String> = standard_categories()
            .into_iter()
            .flat_map(|c| c.classes)
            .filter(|c| same(&ccl::glyphs::class_glyph(c), &generic))
            .collect();
        assert!(missing.is_empty(), "no glyph: {missing:?}");
    }

    /// The inspector shows what reflection gives: every sub-object
    /// (`EditLabel`, `Pen`, `LeftAxis`, ...) expands, and every enumeration
    /// and set lists its values.
    #[test]
    fn every_sub_object_expands_and_every_enum_lists_its_values() {
        fn check(obj: &dyn ccl::reflect::Reflect, path: &str, bad: &mut Vec<String>) {
            for p in obj.prop_list() {
                let full = format!("{path}.{}", p.name);
                match p.kind {
                    ccl::reflect::PropKind::Object => match obj.sub_object(p.name) {
                        Some(sub) => check(sub, &full, bad),
                        None => bad.push(format!("{full}: no sub-object")),
                    },
                    ccl::reflect::PropKind::Ident | ccl::reflect::PropKind::Set
                        if obj.enum_values(p.name).is_none_or(|v| v.is_empty()) =>
                    {
                        bad.push(format!("{full}: no values"));
                    }
                    _ => {}
                }
            }
        }
        let app = App::headless();
        let mut bad = Vec::new();
        for class in standard_categories().into_iter().flat_map(|c| c.classes) {
            let c = app.classes.construct(&class).unwrap();
            check(
                c.as_component() as &dyn ccl::reflect::Reflect,
                &class,
                &mut bad,
            );
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }
}

/// DESIGN-19: the palette knows what a button is (the table was not left empty).
#[cfg(test)]
mod purposes_tests {
    #[test]
    fn the_palette_knows_what_a_button_is() {
        assert!(super::class_purpose("Button").is_some());
    }

    #[test]
    fn the_filter_matches_captions_not_symbols() {
        let mut p = super::ComponentPalette::default();
        let shown = |p: &super::ComponentPalette| {
            p.rows()
                .into_iter()
                .filter(|r| p.class_of(*r).is_some())
                .count()
        };
        p.set_filter("\u{2593}");
        assert_eq!(shown(&p), 0);
        p.set_filter("button");
        assert!(shown(&p) > 3);
    }
}
