//! Accessibility: what a screen reader is told about a control (WinForms'
//! `AccessibleRole`, `AccessibleName`, `AccessibleDescription`,
//! `AccessibleObject`; MSAA / UI Automation / AT-SPI).
//!
//! The N0 hook pass put the shared parts here:
//!
//! * [`AccessibleRole`]: the role enumeration (`AccessibleRole` property of
//!   every control once `ccl::ctlext` is installed; feature
//!   `accessibility` installs it in `App::new`).
//! * [`AccessibleInfo`] and [`accessible_info`]: a control's role, name,
//!   description, value, states and bounds, with defaults derived from its
//!   class, caption, hint and the `Label` that names it (`FocusControl`),
//!   then adjusted by the control's class ([`set_class_accessible_info`],
//!   registered per class so no class carries a hook it does not use).
//! * [`AccessibilityEvent`] and [`App::notify_accessibility`]: the
//!   per-widgetset hook ([`Widgetset::notify_accessibility`](crate::widgetset::Widgetset::notify_accessibility),
//!   a no-op by default) that tells the platform about focus, name, value
//!   and structure changes.
//!
//! Package N7 built the accessibility tree on these ([`tree`], feature
//! `accessibility`: AccessKit nodes for the controls CCL paints, their
//! items and actions; the Win32 widgetset serves them through UI
//! Automation, the GTK one sets ATK names and roles).  Nothing here is
//! linked into a program that does not call it.

#[cfg(feature = "accessibility")]
mod classes;
#[cfg(feature = "accessibility")]
pub mod tree;

use std::any::TypeId;
use std::cell::RefCell;
use std::rc::Rc;

use crate::app::App;
use crate::component::{Component, ComponentId};
use crate::controls::Control;
use crate::controls::NativeKind;
use crate::types::Rect;

crate::ccl_enum! {
    /// `TAccessibleRole` (WinForms `AccessibleRole`, the MSAA roles).
    /// `arDefault`: the control's own (by class, see [`default_role`]).
    #[derive(Default)]
    pub enum AccessibleRole {
        #[default]
        Default => "arDefault",
        None => "arNone",
        TitleBar => "arTitleBar",
        MenuBar => "arMenuBar",
        ScrollBar => "arScrollBar",
        Grip => "arGrip",
        Sound => "arSound",
        Cursor => "arCursor",
        Caret => "arCaret",
        Alert => "arAlert",
        Window => "arWindow",
        Client => "arClient",
        MenuPopup => "arMenuPopup",
        MenuItem => "arMenuItem",
        ToolTip => "arToolTip",
        Application => "arApplication",
        Document => "arDocument",
        Pane => "arPane",
        Chart => "arChart",
        Dialog => "arDialog",
        Border => "arBorder",
        Grouping => "arGrouping",
        Separator => "arSeparator",
        ToolBar => "arToolBar",
        StatusBar => "arStatusBar",
        Table => "arTable",
        ColumnHeader => "arColumnHeader",
        RowHeader => "arRowHeader",
        Column => "arColumn",
        Row => "arRow",
        Cell => "arCell",
        Link => "arLink",
        HelpBalloon => "arHelpBalloon",
        Character => "arCharacter",
        List => "arList",
        ListItem => "arListItem",
        Outline => "arOutline",
        OutlineItem => "arOutlineItem",
        PageTab => "arPageTab",
        PropertyPage => "arPropertyPage",
        Indicator => "arIndicator",
        Graphic => "arGraphic",
        StaticText => "arStaticText",
        Text => "arText",
        PushButton => "arPushButton",
        CheckButton => "arCheckButton",
        RadioButton => "arRadioButton",
        ComboBox => "arComboBox",
        DropList => "arDropList",
        ProgressBar => "arProgressBar",
        Dial => "arDial",
        HotkeyField => "arHotkeyField",
        Slider => "arSlider",
        SpinButton => "arSpinButton",
        Diagram => "arDiagram",
        Animation => "arAnimation",
        Equation => "arEquation",
        ButtonDropDown => "arButtonDropDown",
        ButtonMenu => "arButtonMenu",
        ButtonDropDownGrid => "arButtonDropDownGrid",
        WhiteSpace => "arWhiteSpace",
        PageTabList => "arPageTabList",
        Clock => "arClock",
        SplitButton => "arSplitButton",
        IpAddress => "arIpAddress",
        OutlineButton => "arOutlineButton",
    }
}

/// `AccessibleStates`: the states a screen reader announces.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AccessibleStates {
    pub focused: bool,
    pub focusable: bool,
    /// Disabled (`STATE_SYSTEM_UNAVAILABLE`).
    pub unavailable: bool,
    pub invisible: bool,
    pub read_only: bool,
    /// A check box, toggle or radio button: whether it is checked.
    pub checked: Option<bool>,
    /// A tree node, combo box, expander: whether it is expanded.
    pub expanded: Option<bool>,
    pub selected: bool,
    pub multi_line: bool,
    /// A password field.
    pub protected: bool,
}

/// What a screen reader is told about one control.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AccessibleInfo {
    pub id: Option<ComponentId>,
    pub role: AccessibleRole,
    /// `AccessibleName`: what the control is called ("OK", "First name").
    pub name: String,
    /// `AccessibleDescription`: more about it (the hint by default).
    pub description: String,
    /// The value of a field, slider or progress bar.
    pub value: Option<String>,
    pub states: AccessibleStates,
    /// The bounds: in the parent's client coordinates from
    /// [`accessible_info`]; on the screen (logical pixels) in the nodes of
    /// an `access::tree::AccessTree` (feature `accessibility`).
    pub bounds: Rect,
    /// `AccessibleDefaultActionDescription` ("Press", "Toggle").
    pub default_action: String,
    /// The access key (`Alt+O` from `&OK`).
    pub keyboard_shortcut: String,
}

/// Something a platform's assistive technology should hear about
/// ([`App::notify_accessibility`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccessibilityEvent {
    Focus,
    NameChange,
    ValueChange,
    StateChange,
    SelectionChange,
    /// Children were added, removed or reordered.
    StructureChange,
    /// Text to announce now (a live region, a status message).
    Announce(String),
}

/// The role a control of class `class` has unless it says otherwise.
pub fn default_role(class: &str, kind: NativeKind) -> AccessibleRole {
    use AccessibleRole as R;
    let by_class = match class {
        "Form" | "Frame" => R::Window,
        "Button" | "BitBtn" | "SpeedButton" | "ToolButton" | "ColorButton" => R::PushButton,
        "CheckBox" | "ToggleBox" | "ToggleSwitch" | "DBCheckBox" => R::CheckButton,
        "RadioButton" => R::RadioButton,
        "Edit" | "MaskEdit" | "Memo" | "RichEdit" | "LabeledEdit" | "DBEdit" | "DBMemo"
        | "NumberBox" | "SearchBox" | "EditButton" | "FileNameEdit" | "DirectoryEdit"
        | "CalcEdit" | "DateEdit" | "TimeEdit" | "SpinEdit" | "FloatSpinEdit" | "CodeEdit" => {
            R::Text
        }
        "Label" | "StaticText" | "DBText" => R::StaticText,
        "MarkupLabel" | "LinkLabel" => R::Link,
        "ListBox" | "CheckListBox" | "ColorListBox" | "ImageListBox" | "DBListBox"
        | "DBLookupListBox" => R::List,
        "ComboBox" | "ColorBox" | "ComboBoxEx" | "CheckComboBox" | "DBComboBox"
        | "DBLookupComboBox" => R::ComboBox,
        "DateTimePicker" => R::DropList,
        "TreeView" | "PageListTreeView" => R::Outline,
        "ListView" | "StringGrid" | "DrawGrid" | "DBGrid" | "ValueListEditor" | "MonthCalendar" => {
            R::Table
        }
        "PageControl" | "TabControl" | "TabBar" | "TabSet" => R::PageTabList,
        "TabSheet" | "Page" | "Card" => R::PropertyPage,
        "ProgressBar" | "ActivityIndicator" => R::ProgressBar,
        "TrackBar" => R::Slider,
        "UpDown" => R::SpinButton,
        "StatusBar" => R::StatusBar,
        "ToolBar" => R::ToolBar,
        "GroupBox" | "RadioGroup" | "CheckGroup" | "DBRadioGroup" | "CategoryPanel"
        | "CaptionPanel" => R::Grouping,
        "Panel" | "ScrollBox" | "FlowPanel" | "GridPanel" | "CardPanel" | "SplitView" => R::Pane,
        "Splitter" | "Bevel" | "DividerBevel" => R::Separator,
        "ImageControl" | "Image" | "PaintBox" | "Shape" => R::Graphic,
        "Chart" => R::Chart,
        "ScrollBar" => R::ScrollBar,
        "HeaderControl" => R::ColumnHeader,
        "WebView" => R::Document,
        "Chip" | "Breadcrumb" => R::PushButton,
        "ChipGroup" | "AvatarGroup" | "EmptyState" => R::Grouping,
        "Badge" => R::StaticText,
        "Avatar" => R::Graphic,
        "Rating" => R::Slider,
        "Stepper" => R::List,
        "Skeleton" | "LottieView" => R::Animation,
        "SkeletonPanel" | "MediaPlayer" => R::Pane,
        _ => R::Default,
    };
    if by_class != R::Default {
        return by_class;
    }
    match kind {
        NativeKind::Form => R::Window,
        NativeKind::Button => R::PushButton,
        NativeKind::Edit | NativeKind::Memo => R::Text,
        NativeKind::Label => R::StaticText,
        NativeKind::CheckBox => R::CheckButton,
        NativeKind::RadioButton => R::RadioButton,
        NativeKind::ListBox => R::List,
        NativeKind::ComboBox => R::ComboBox,
        NativeKind::ProgressBar => R::ProgressBar,
        NativeKind::GroupBox => R::Grouping,
        NativeKind::Panel | NativeKind::ScrollBox => R::Pane,
        _ => R::Client,
    }
}

/// `&Open` -> (`Open`, `Alt+O`).
fn strip_accelerator(caption: &str) -> (String, String) {
    let mut out = String::with_capacity(caption.len());
    let mut key = String::new();
    let mut chars = caption.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&' {
            match chars.next() {
                Some('&') => out.push('&'),
                Some(k) => {
                    if key.is_empty() {
                        key = format!("Alt+{}", k.to_uppercase());
                    }
                    out.push(k);
                }
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    (out, key)
}

/// Whether a control of `role` is named by its own caption (a button, a
/// check box) rather than shows a value (an edit).
fn named_by_caption(role: AccessibleRole) -> bool {
    use AccessibleRole as R;
    matches!(
        role,
        R::Window
            | R::Dialog
            | R::PushButton
            | R::CheckButton
            | R::RadioButton
            | R::StaticText
            | R::Link
            | R::Grouping
            | R::PageTab
            | R::PropertyPage
            | R::MenuItem
            | R::ButtonDropDown
            | R::SplitButton
    )
}

/// The caption of the `Label` (or any control with a `FocusControl`)
/// that names `id`, if there is one on its parent.
fn labelled_by(app: &App, id: ComponentId) -> Option<String> {
    let parent = app.control(id)?.ctl().parent()?;
    for sib in app.control(parent)?.ctl().children() {
        if *sib == id {
            continue;
        }
        let Some(c) = app.control(*sib) else { continue };
        if c.get_prop("FocusControl")
            .and_then(|v| v.as_ref())
            .flatten()
            == Some(id)
        {
            return Some(strip_accelerator(c.ctl().caption()).0);
        }
    }
    None
}

/// A class's say on what screen readers are told, type-erased.
type ClassInfo = Rc<dyn Fn(&dyn Component, &App, &mut AccessibleInfo)>;

thread_local! {
    static CLASS_INFO: RefCell<Vec<(TypeId, ClassInfo)>> = const { RefCell::new(Vec::new()) };
}

/// A class's say on what screen readers are told about its controls
/// (WinForms' `CreateAccessibilityInstance` override): `f` gets the
/// defaults [`accessible_info`] made and sets the value, states (checked,
/// expanded, selected), or a role or name of its own.  Registered per
/// class (the class module's `register_classes`, under feature
/// `accessibility`).
pub fn set_class_accessible_info<T: Control>(f: fn(&T, &App, &mut AccessibleInfo)) {
    let erased: ClassInfo = Rc::new(
        move |c: &dyn Component, app: &App, info: &mut AccessibleInfo| {
            if let Some(t) = c.as_any().downcast_ref::<T>() {
                f(t, app, info);
            }
        },
    );
    CLASS_INFO.with(|v| {
        let mut v = v.borrow_mut();
        v.retain(|(t, _)| *t != TypeId::of::<T>());
        v.push((TypeId::of::<T>(), erased));
    });
}

/// What a screen reader is told about control `id`: its extension
/// properties (`AccessibleRole`/`Name`/`Description`, when set), else
/// defaults from its class, caption, naming label and hint; then what its
/// class adds ([`set_class_accessible_info`]).
pub fn accessible_info(app: &App, id: ComponentId) -> Option<AccessibleInfo> {
    let c = app.control(id)?;
    let ctl = c.ctl();
    let ext = ctl.ext.get::<crate::ctlext::ControlExt>();
    let mut info = AccessibleInfo {
        id: Some(id),
        bounds: ctl.bounds(),
        ..Default::default()
    };
    info.role = match ext.map(|e| e.accessible_role) {
        Some(r) if r != AccessibleRole::Default => r,
        _ => default_role(c.class_name(), c.native_kind()),
    };
    let (caption, key) = strip_accelerator(ctl.caption());
    info.keyboard_shortcut = key;
    info.name = match ext
        .map(|e| e.accessible_name.as_str())
        .filter(|n| !n.is_empty())
    {
        Some(n) => n.to_string(),
        None if named_by_caption(info.role) => caption,
        None => labelled_by(app, id).unwrap_or_default(),
    };
    info.description = match ext
        .map(|e| e.accessible_description.as_str())
        .filter(|n| !n.is_empty())
    {
        Some(d) => d.to_string(),
        None => crate::appevents::get_short_hint(ctl.hint()).to_string(),
    };
    if !named_by_caption(info.role)
        && matches!(
            info.role,
            AccessibleRole::Text | AccessibleRole::ComboBox | AccessibleRole::DropList
        )
    {
        info.value = Some(ctl.text().to_string());
    } else if let Some(v) = c.get_prop("Position").filter(|_| {
        matches!(
            info.role,
            AccessibleRole::ProgressBar
                | AccessibleRole::Slider
                | AccessibleRole::SpinButton
                | AccessibleRole::ScrollBar
        )
    }) {
        info.value = Some(v.to_text());
    }
    info.states = AccessibleStates {
        focused: app.focused() == Some(id),
        focusable: c.can_focus(),
        unavailable: !ctl.enabled(),
        invisible: !ctl.visible(),
        read_only: c
            .get_prop("ReadOnly")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        checked: c.get_prop("Checked").and_then(|v| v.as_bool()),
        multi_line: info.role == AccessibleRole::Text && c.native_kind() == NativeKind::Memo,
        protected: c
            .get_prop("PasswordChar")
            .is_some_and(|v| !v.to_text().is_empty() && v.to_text() != "#0"),
        ..Default::default()
    };
    info.default_action = match info.role {
        AccessibleRole::PushButton | AccessibleRole::Link => "Press",
        AccessibleRole::CheckButton => "Toggle",
        AccessibleRole::RadioButton => "Select",
        AccessibleRole::ComboBox | AccessibleRole::DropList => "Open",
        _ => "",
    }
    .to_string();
    let t = c.as_any().type_id();
    if let Some(f) = CLASS_INFO.with(|v| {
        v.borrow()
            .iter()
            .find(|(x, _)| *x == t)
            .map(|(_, f)| f.clone())
    }) {
        f(c.as_component(), app, &mut info);
    }
    Some(info)
}

impl App {
    /// Tells the platform's assistive technology about `event` on `id`
    /// ([`Widgetset::notify_accessibility`](crate::widgetset::Widgetset::notify_accessibility);
    /// widgetsets without accessibility ignore it).
    pub fn notify_accessibility(&mut self, id: impl Into<ComponentId>, event: AccessibilityEvent) {
        let id = id.into();
        self.with_ws(|app, ws| ws.notify_accessibility(app, id, &event));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accelerators_are_stripped() {
        assert_eq!(
            strip_accelerator("&Open && Save"),
            ("Open & Save".to_string(), "Alt+O".to_string())
        );
        assert_eq!(default_role("Edit", NativeKind::Edit), AccessibleRole::Text);
        assert_eq!(
            default_role("Gauge", NativeKind::Custom),
            AccessibleRole::Client
        );
    }
}
