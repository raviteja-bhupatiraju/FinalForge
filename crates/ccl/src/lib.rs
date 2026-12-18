//! # CCL – the Common Component Library
//!
//! A component framework in the spirit of Lazarus' LCL and the JEDI VCL,
//! re-thought for Rust.  The familiar vocabulary is kept – components with
//! owners, controls with parents, forms, published properties, events,
//! `.rfm` streaming, widgetsets, actions, timers, app storage, validators –
//! but the object model is adapted:
//!
//! | Delphi / Lazarus                      | CCL                                                        |
//! |---------------------------------------|------------------------------------------------------------|
//! | class inheritance                     | base structs + traits with default methods (`Control`)     |
//! | `TComponent` owner tree of pointers   | [`component::Registry`] arena with generational ids        |
//! | `FreeNotification` + dangling pointers| stale ids resolve to `None`; `notification` still fires    |
//! | `published` + RTTI                    | [`reflect::Reflect`] via the [`crate::published!`] macro          |
//! | `procedure ... of object` events      | [`event::Event`] of closures (multicast for free)          |
//! | `TControl` vs `TWinControl`           | one `Control` trait; `native_kind` decides per widgetset   |
//! | global `Application` / `Screen`       | an explicit [`App`] passed to every handler                |
//! | LCL Win32-emulation + `TWSxxx` classes| one push-based [`widgetset::Widgetset`] trait              |
//! | `JvExControls` copy-paste layer       | default trait methods                                      |
//! | `TJvAppStorage` RTTI persistence      | [`extra::appstorage`] over `Reflect`                          |
//! | `TJvValidators`                       | [`extra::validators`] reading properties through `Reflect`    |
//! | LCL `win32` interface                 | `widgetsets::win32` (Windows only), hand-declared FFI    |
//! | the Lazarus IDE's floating windows    | [`designer::ide::Ide`], one window, docked panes           |
//!
//! See the `examples/` directory for a form built in code, one loaded from
//! an `.rfm` file, and the text widgetset rendering both.

// The macros name the crate `::ccl`, inside it too.
extern crate self as ccl;

/// `#[derive(ccl::Component)]`: a component from one struct.
pub use ccl_macros::Component;
/// `#[ccl::handlers]`: a form's methods are its event handlers.
pub use ccl_macros::handlers;

pub mod access;
#[cfg(feature = "activityindicator")]
pub mod activityindicator;
pub mod actnlist;
#[cfg(feature = "animation")]
pub mod animation;
pub mod app;
pub mod appevents;
#[cfg(feature = "async-ui")]
pub mod asyncui;
#[cfg(feature = "avatar")]
pub mod avatar;
#[cfg(feature = "badge")]
pub mod badge;
#[cfg(feature = "notifications")]
pub mod balloonhint;
#[cfg(feature = "binding")]
pub mod binding;
pub mod bitmap;
#[cfg(feature = "breadcrumb")]
pub mod breadcrumb;
#[cfg(feature = "buttongroup")]
pub mod buttongroup;
#[cfg(feature = "buttonpanel")]
pub mod buttonpanel;
pub mod buttons;
#[cfg(feature = "calcedit")]
pub mod calcedit;
pub mod calendar;
#[cfg(feature = "captionpanel")]
pub mod captionpanel;
#[cfg(feature = "cardpanel")]
pub mod cardpanel;
#[cfg(feature = "categorypanel")]
pub mod categorypanel;
pub mod cellfit;
pub mod checklst;
#[cfg(feature = "chip")]
pub mod chip;
pub mod clipboard;
#[cfg(feature = "command-palette")]
pub mod cmdpalette;
pub mod codecs;
pub mod collection;
pub mod colorbox;
#[cfg(feature = "colorbutton")]
pub mod colorbutton;
#[cfg(feature = "comboex")]
pub mod comboex;
pub mod comctrls;
#[cfg(feature = "commands")]
pub mod commands;
pub mod component;
pub mod containers;
#[cfg(feature = "controllist")]
pub mod controllist;
pub mod controls;
pub mod ctlext;
#[cfg(any(
    feature = "sparkline",
    feature = "gauge",
    feature = "kpi-card",
    feature = "heatmap",
    feature = "gantt",
    feature = "flame-graph"
))]
pub mod dashboard;
pub mod datalink;
#[cfg(feature = "dateedit")]
pub mod dateedit;
pub mod datetime;
#[cfg(feature = "db")]
pub mod db;
pub mod dialogs;
#[cfg(feature = "dock-host")]
pub mod dockhost;
#[cfg(feature = "domainupdown")]
pub mod domainupdown;
pub mod dpi;
pub mod dragdrop;
pub mod editbtn;
#[cfg(feature = "embeddedform")]
pub mod embeddedform;
#[cfg(feature = "empty-state")]
pub mod emptystate;
pub mod event;
pub mod extctrls;
pub mod extdlgs;
pub mod extra;
pub mod fault;
pub mod filekind;
pub mod fileuri;
#[cfg(feature = "filteredit")]
pub mod filteredit;
pub mod folder_picker;
pub mod forms;
pub mod frames;
pub mod fsutil;
pub mod glyphs;
mod graphemes;
pub mod graphics;
#[cfg(feature = "graph-view")]
pub mod graphview;
pub mod grids;
pub mod headerctrl;
#[cfg(feature = "help-provider")]
pub mod helpprovider;
pub mod hintplace;
#[cfg(feature = "hotkey")]
pub mod hotkey;
#[cfg(feature = "i18n")]
pub mod i18n;
pub mod iconhook;
#[cfg(feature = "icons")]
pub mod icons;
pub mod imglist;
pub mod layout;
#[cfg(feature = "app-lifecycle")]
pub mod lifecycle;
pub mod lineedit;
pub mod livedata;
#[cfg(feature = "log-view")]
pub mod logview;
#[cfg(feature = "lottie")]
pub mod lottie;
#[cfg(feature = "markuplabel")]
pub mod markuplabel;
pub mod maskedit;
pub mod masks;
pub mod mdi;
#[cfg(feature = "media-player")]
pub mod media;
pub mod motion;
#[cfg(feature = "navpane")]
pub mod navpane;
#[cfg(feature = "pagelist")]
pub mod pagelist;
#[cfg(feature = "pairsplitter")]
pub mod pairsplitter;
pub mod par;
pub mod rfm;
pub mod ribbon;
pub mod richhint;
#[cfg(feature = "splitview")]
pub mod splitview;
#[cfg(feature = "tabbar")]
pub mod tabbar;
pub mod taskbar;
#[cfg(feature = "native-notifications")]
pub mod toast;
pub mod transition;
pub mod trayicon;
/// The old name of [`rfm`]: projects made before `.lfm` became `.rfm` call
/// `ccl::lfm::load_into`.
#[doc(hidden)]
pub use rfm as lfm;
#[cfg(feature = "material")]
pub mod material;
pub mod menus;
pub mod messages;
#[cfg(feature = "notifications")]
pub mod notifier;
#[cfg(feature = "numberbox")]
pub mod numberbox;
pub mod ownerdraw;
pub mod package;
pub mod panels;
pub mod picture;
#[cfg(feature = "print-document")]
pub mod printdoc;
pub mod printers;
#[cfg(feature = "print-preview")]
pub mod printpreview;
#[cfg(feature = "property-grid")]
pub mod propgrid;
#[cfg(feature = "rating")]
pub mod rating;
pub mod reflect;
pub mod resstr;
pub mod richedit;
pub mod screen;
#[cfg(feature = "searchbox")]
pub mod searchbox;
#[cfg(feature = "settings")]
pub mod settings;
#[cfg(feature = "skeleton")]
pub mod skeleton;
pub mod spin;
pub mod splash;
pub mod startup;
#[cfg(feature = "std-actions")]
pub mod stdactns;
pub mod stdctrls;
#[cfg(feature = "stepper")]
pub mod stepper;
pub mod strings;
pub mod styles;
#[cfg(feature = "toggleswitch")]
pub mod toggleswitch;
pub mod types;
#[cfg(feature = "undo")]
pub mod undo;
#[cfg(feature = "uniform-grid")]
pub mod uniformgrid;
pub mod utils;
pub mod valedit;
#[cfg(feature = "validation")]
pub mod validation;
#[cfg(feature = "viewbox")]
pub mod viewbox;
pub mod visuals;
pub mod webview;
pub mod widgetset;
pub mod widgetsets;
#[cfg(feature = "wizard")]
pub mod wizard;

pub use app::{App, AppSender, Screen};
pub use component::{Component, ComponentId, Handle, Operation, Registry};
pub use controls::{Control, ControlBase};
pub use event::{Event, MethodTable};
pub use forms::{Form, FormBase, FormControl};
pub use reflect::{Reflect, Value};

/// The root of this copy of CCL's source (the folder holding `crates/`, `samples/`,
/// `packages/` and `docs/`): Final Forge makes its samples and the path
/// dependency of the projects it writes from here (`crates/ccl` is the crate).
#[doc(hidden)]
pub const SOURCE_DIR: &str = env!("CCL_SOURCE_DIR");

/// CCL's version (the `ccl` crate's), for About boxes and issue reports.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Registers every built-in component class with a class registry
/// (`RegisterClasses`).  Called by [`App::new`].  Any `.rfm` loads then,
/// a design made at another PPI too ([`dpi::scale_loaded_designs`]).
pub fn register_standard_classes(classes: &mut component::ClassRegistry) {
    dpi::scale_loaded_designs();
    classes.register::<forms::Form>();
    classes.register::<forms::DataModule>();
    frames::register_classes(classes);
    classes.register::<forms::ScrollBox>();
    classes.register::<buttons::SpeedButton>();
    classes.register::<buttons::BitBtn>();
    classes.register::<buttons::ToggleBox>();
    classes.register::<stdctrls::StaticText>();
    classes.register::<stdctrls::ScrollBar>();
    classes.register::<checklst::CheckListBox>();
    classes.register::<spin::SpinEdit>();
    classes.register::<spin::FloatSpinEdit>();
    classes.register::<editbtn::EditButton>();
    classes.register::<editbtn::FileNameEdit>();
    classes.register::<editbtn::DirectoryEdit>();
    classes.register::<stdctrls::Label>();
    classes.register::<stdctrls::Button>();
    classes.register::<stdctrls::Edit>();
    classes.register::<maskedit::MaskEdit>();
    classes.register::<calendar::MonthCalendar>();
    classes.register::<calendar::DateTimePicker>();
    classes.register::<richedit::RichEdit>();
    classes.register::<stdctrls::Memo>();
    classes.register::<stdctrls::CheckBox>();
    classes.register::<stdctrls::RadioButton>();
    classes.register::<stdctrls::ListBox>();
    classes.register::<stdctrls::ComboBox>();
    classes.register::<grids::StringGrid>();
    classes.register::<valedit::ValueListEditor>();
    classes.register::<colorbox::ColorBox>();
    classes.register::<colorbox::ColorListBox>();
    classes.register::<webview::WebView>();
    classes.register::<headerctrl::HeaderControl>();
    dialogs::register_classes(classes);
    extdlgs::register_classes(classes);
    classes.register::<extctrls::Panel>();
    classes.register::<panels::FlowPanel>();
    classes.register::<panels::GridPanel>();
    classes.register::<extctrls::GroupBox>();
    classes.register::<extctrls::ProgressBar>();
    classes.register::<extctrls::Timer>();
    classes.register::<extctrls::Splitter>();
    classes.register::<extctrls::RadioGroup>();
    classes.register::<extctrls::CheckGroup>();
    classes.register::<extctrls::Bevel>();
    classes.register::<extctrls::Shape>();
    classes.register::<extctrls::ImageControl>();
    classes.register::<extctrls::PaintBox>();
    classes.register::<extctrls::LabeledEdit>();
    classes.register::<comctrls::PageControl>();
    classes.register::<comctrls::TabSheet>();
    classes.register::<comctrls::TreeView>();
    classes.register::<comctrls::ToolBar>();
    classes.register::<comctrls::ToolButton>();
    classes.register::<comctrls::StatusBar>();
    classes.register::<comctrls::TrackBar>();
    classes.register::<comctrls::UpDown>();
    classes.register::<comctrls::TabControl>();
    classes.register::<comctrls::ListView>();
    classes.register::<imglist::ImageList>();
    classes.register::<actnlist::Action>();
    classes.register::<actnlist::ActionList>();
    classes.register::<menus::MainMenu>();
    classes.register::<menus::PopupMenu>();
    classes.register::<trayicon::TrayIcon>();
    classes.register::<menus::MenuItem>();
    // Wave 1: each new module's `x::register_classes(classes);` goes
    // under its package's line (cfg-gated modules gate the call too).
    // ---- package A (graphics) ----
    picture::register_classes(classes);
    extctrls::shape::register_shape_classes(classes);
    // ---- package B (edits) ----
    richedit::register_classes(classes);
    #[cfg(feature = "numberbox")]
    numberbox::register_classes(classes);
    #[cfg(feature = "searchbox")]
    searchbox::register_classes(classes);
    #[cfg(feature = "dateedit")]
    dateedit::register_classes(classes);
    #[cfg(feature = "calcedit")]
    calcedit::register_classes(classes);
    #[cfg(feature = "hotkey")]
    hotkey::register_classes(classes);
    // ---- package C (lists) ----
    stdctrls::listbox::register_listbox_classes(classes);
    stdctrls::combobox::register_combobox_classes(classes);
    checklst::register_classes(classes);
    colorbox::register_classes(classes);
    grids::register_classes(classes);
    valedit::register_classes(classes);
    comctrls::treeview::register_treeview_classes(classes);
    comctrls::listview::register_listview_classes(classes);
    headerctrl::register_classes(classes);
    #[cfg(feature = "comboex")]
    comboex::register_classes(classes);
    #[cfg(feature = "filteredit")]
    filteredit::register_classes(classes);
    // ---- package D (containers) ----
    containers::register_classes(classes);
    ribbon::register_classes(classes);
    #[cfg(feature = "cardpanel")]
    cardpanel::register_classes(classes);
    #[cfg(feature = "pagelist")]
    pagelist::register_classes(classes);
    #[cfg(feature = "categorypanel")]
    categorypanel::register_classes(classes);
    #[cfg(feature = "tabbar")]
    tabbar::register_classes(classes);
    #[cfg(feature = "navpane")]
    navpane::register_classes(classes);
    #[cfg(feature = "buttonpanel")]
    buttonpanel::register_classes(classes);
    #[cfg(feature = "wizard")]
    wizard::register_classes(classes);
    #[cfg(feature = "splitview")]
    splitview::register_classes(classes);
    #[cfg(feature = "captionpanel")]
    captionpanel::register_classes(classes);
    #[cfg(feature = "buttongroup")]
    buttongroup::register_classes(classes);
    #[cfg(feature = "pairsplitter")]
    pairsplitter::register_classes(classes);
    #[cfg(feature = "dock-host")]
    dockhost::register_classes(classes);
    #[cfg(feature = "embeddedform")]
    embeddedform::register_classes(classes);
    #[cfg(feature = "controllist")]
    controllist::register_classes(classes);
    // ---- package E (buttons, indicators) ----
    #[cfg(feature = "toggleswitch")]
    toggleswitch::register_classes(classes);
    #[cfg(feature = "material")]
    material::register_classes(classes);
    #[cfg(feature = "markuplabel")]
    markuplabel::register_classes(classes);
    #[cfg(feature = "notifications")]
    balloonhint::register_classes(classes);
    #[cfg(feature = "notifications")]
    notifier::register_classes(classes);
    #[cfg(feature = "activityindicator")]
    activityindicator::register_classes(classes);
    #[cfg(feature = "colorbutton")]
    colorbutton::register_classes(classes);
    comctrls::statusbar::register_statusbar_args();
    // ---- package F (framework) ----
    appevents::register_classes(classes);
    clipboard::register_classes(classes);
    #[cfg(feature = "std-actions")]
    stdactns::register_classes(classes);
    // ---- package G (data) ----
    // ---- package H (dialogs, services) ----
    #[cfg(feature = "print-preview")]
    printpreview::register_classes(classes);
    extra::register_classes(classes);
    #[cfg(feature = "db")]
    db::register_classes(classes);
    // ---- .NET gap packages (N1..) ----
    #[cfg(feature = "binding")]
    binding::register_classes(classes);
    #[cfg(feature = "validation")]
    validation::register_classes(classes);
    #[cfg(feature = "property-grid")]
    propgrid::register_classes(classes);
    // N2, N6, N8, N11-N14 (commands, notifications, settings, lifecycle,
    // small controls, log view).
    #[cfg(feature = "commands")]
    commands::register_classes(classes);
    #[cfg(feature = "undo")]
    undo::register_classes(classes);
    #[cfg(feature = "native-notifications")]
    toast::register_classes(classes);
    #[cfg(feature = "settings")]
    settings::register_classes(classes);
    #[cfg(feature = "app-lifecycle")]
    lifecycle::register_classes(classes);
    #[cfg(feature = "viewbox")]
    viewbox::register_classes(classes);
    #[cfg(feature = "uniform-grid")]
    uniformgrid::register_classes(classes);
    #[cfg(feature = "domainupdown")]
    domainupdown::register_classes(classes);
    #[cfg(feature = "animation")]
    animation::register_classes(classes);
    #[cfg(feature = "help-provider")]
    helpprovider::register_classes(classes);
    #[cfg(feature = "log-view")]
    logview::register_classes(classes);
    // N10 (printing).
    #[cfg(feature = "print-document")]
    printdoc::register_classes(classes);
    #[cfg(feature = "chip")]
    chip::register_classes(classes);
    #[cfg(feature = "badge")]
    badge::register_classes(classes);
    #[cfg(feature = "avatar")]
    avatar::register_classes(classes);
    #[cfg(feature = "rating")]
    rating::register_classes(classes);
    #[cfg(feature = "stepper")]
    stepper::register_classes(classes);
    #[cfg(feature = "breadcrumb")]
    breadcrumb::register_classes(classes);
    #[cfg(feature = "skeleton")]
    skeleton::register_classes(classes);
    #[cfg(feature = "empty-state")]
    emptystate::register_classes(classes);
    #[cfg(feature = "command-palette")]
    cmdpalette::register_classes(classes);
    #[cfg(feature = "lottie")]
    lottie::register_classes(classes);
    #[cfg(feature = "media-player")]
    media::register_classes(classes);
    // W4: icons (their decoder and DPI hooks, before any form loads) and
    // the dashboard components.
    #[cfg(feature = "icons")]
    icons::install();
    #[cfg(any(
        feature = "sparkline",
        feature = "gauge",
        feature = "kpi-card",
        feature = "heatmap",
        feature = "gantt",
        feature = "flame-graph"
    ))]
    dashboard::register_classes(classes);
    #[cfg(feature = "graph-view")]
    graphview::register_classes(classes);
}

/// Everything most programs need.
pub mod prelude {
    pub use crate::actnlist::{Action, ActionList};
    pub use crate::app::{App, AppSender};
    pub use crate::comctrls::{
        NodeId, PageControl, StatusBar, StatusPanel, TabSheet, ToolBar, ToolButton,
        ToolButtonStyle, TreeNodes, TreeView,
    };
    pub use crate::component::{Component, ComponentAccess, ComponentId, Handle, Operation};
    pub use crate::controls::{
        BorderSpacing, ChildSizing, Control, ControlAccess, ControlBase, SizeConstraints,
    };
    pub use crate::dialogs::{ColorDialog, OpenDialog, SaveDialog, input_box, input_query};
    pub use crate::event::Event;
    pub use crate::event::{FormView, Sender};
    pub use crate::extctrls::{GroupBox, Panel, ProgressBar, Splitter, Timer};
    pub use crate::forms::{DataModule, Form, FormAccess, FormBase, FormControl, ScrollBox};
    pub use crate::frames::UserComponent;
    pub use crate::graphics::{Canvas, Image};
    pub use crate::grids::StringGrid;
    pub use crate::imglist::ImageList;
    pub use crate::mdi::TileMode;
    pub use crate::menus::{MainMenu, MenuItem, PopupMenu};
    pub use crate::messages::*;
    pub use crate::ownerdraw::{
        DrawCellArgs, DrawItemArgs, MeasureItemArgs, OwnerDrawState, PaintArgs, PaintEvent,
    };
    pub use crate::reflect::{Reflect, Value};
    pub use crate::ribbon::{
        Ribbon, RibbonCommandArgs, RibbonGroup, RibbonItem, RibbonItemKind, RibbonItemSize,
        RibbonMenuEntry, RibbonTab,
    };
    pub use crate::stdctrls::{
        Button, CheckBox, ComboBox, Edit, Label, ListBox, Memo, RadioButton,
    };
    pub use crate::strings::Strings;
    pub use crate::trayicon::{BalloonFlags, TrayIcon};
    pub use crate::types::*;
    pub use crate::{find, fire, form, impl_component, on, published};
    pub use ccl_macros::{Component, handlers};
}

/// Method and event-argument reflection (feature `reflect-methods`).
#[cfg(feature = "reflect-methods")]
pub mod methods;

// Without `reflect-methods` the reflection macros expand to nothing, so
// that classes (here and in packages) can declare their tables
// unconditionally.
#[cfg(not(feature = "reflect-methods"))]
#[doc(hidden)]
#[macro_export]
macro_rules! reflect_methods {
    ($($t:tt)*) => {};
}
#[cfg(not(feature = "reflect-methods"))]
#[doc(hidden)]
#[macro_export]
macro_rules! reflect_args {
    ($($t:tt)*) => {};
}
#[cfg(not(feature = "reflect-methods"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __ccl_event_binding {
    ($($t:tt)*) => {};
}
#[cfg(not(feature = "reflect-methods"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __ccl_method_table {
    ($($t:tt)*) => {};
}

// Property metadata (`#[meta(..)]` rows of `published!`): read through
// `Reflect::prop_meta` with feature `prop-meta`, nothing without it.
#[cfg(not(feature = "prop-meta"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __ccl_prop_meta {
    ($($t:tt)*) => {};
}
#[cfg(feature = "prop-meta")]
#[doc(hidden)]
#[macro_export]
macro_rules! __ccl_prop_meta {
    ([$($base:ident).*] [$($ext:ident)?] $( $name:ident [ $($attr:tt)* ] ; )*) => {
        #[allow(unused_variables, unreachable_code)]
        fn prop_meta(&self, name: &str) -> ::std::option::Option<$crate::reflect::PropMeta> {
            const __N: &[&str] = &[$(stringify!($name)),*];
            const __M: &[::std::option::Option<$crate::reflect::PropMeta>] = &[$( $crate::__ccl_prop_meta!(@one $($attr)*) ),*];
            let __i = $crate::reflect::conv::find(__N, name);
            if __i < __M.len() {
                return __M[__i];
            }
            $( if let ::std::option::Option::Some(m) = self.$ext.__prop_meta(name) { return ::std::option::Option::Some(m); } )?
            $crate::__ccl_prop_meta!(@base self, name, $($base).*)
        }
    };
    (@one) => { ::std::option::Option::None };
    (@one meta ( $($k:ident = $v:expr),* $(,)? ) $($rest:tt)*) => {
        ::std::option::Option::Some($crate::reflect::PropMeta::EMPTY $(.$k($v))*)
    };
    (@one $other:ident ( $($a:tt)* ) $($rest:tt)*) => { $crate::__ccl_prop_meta!(@one $($rest)*) };
    (@base $s:ident, $name:ident, ) => { ::std::option::Option::None };
    (@base $s:ident, $name:ident, $($base:ident).+) => {
        $crate::reflect::Reflect::prop_meta(&$s.$($base).+, $name)
    };
}
