//! A gallery of CCL's controls on the terminal widgetset (or any other: `--widgetset=skia`, `win32`...).
//!
//! A navigation list on the left, a page on the right: curated pages (Basic, Lists and trees, Containers,
//! Dialogs, Material, Code editor) and **All controls**, one labeled sample of every visible class the
//! registry has.  The menu has File, View (theme, look, frame style, color depth) and Help; the status bar shows
//! the cell under the pointer and the last input.
//!
//!   cargo run --example tui_gallery --features tui                    in the terminal you are in
//!   cargo run --example tui_gallery --features tui -- --dump 120x34   each page as text (no terminal needed)
//!   cargo run --example tui_gallery --features tui -- --dump 120x34 --page 3
//!   ... --dump 120x34 --page 2 --light --colors   the background colors as letters after each page
//!   ... --dump 120x34 --page 1 --hover 30,6       the pointer on that cell (--press: the left button down)
//!   ... --dump 120x34 --page 5 --look material    the Material look (features `material`)
//!
//! Mouse and keyboard: Tab / Shift+Tab, arrows in the list, F10 for the menu, Ctrl+Q closes.

use ccl::prelude::*;
use ccl::reflect::Value;
use ccl::widgetset::InputEvent;
use ccl::widgetsets::tui::{ColorDepth, FrameStyle, Theme, TuiWidgetset};

type Pages = Vec<(String, ComponentId)>;

/// A dark or a light palette for every control and for the terminal widgetset's own chrome.
pub(crate) fn widget_set_dark(app: &mut App, dark: bool) {
    use ccl::styles::{StyleManager, builtin_dark};
    if dark {
        if !StyleManager::is_registered("System Dark") {
            StyleManager::register_style(builtin_dark());
        }
        StyleManager::set_style(app, "System Dark");
    } else {
        StyleManager::set_style(app, ccl::styles::SYSTEM);
    }
    app.request_paint();
}

pub(crate) fn add<T: Component + Control + Default + 'static>(
    app: &mut App,
    parent: ComponentId,
    name: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> Handle<T> {
    let handle = app.create_named::<T>(Some(parent), name);
    app.set_parent(handle.id(), Some(parent));
    app.control_mut(handle)
        .unwrap()
        .ctl_mut()
        .set_bounds_rect(Rect::bounds(x, y, w, h));
    // (A label would size itself to its caption, a character short.)
    if let Some(c) = app.get_dyn_mut(handle.id()) {
        let _ = c.set_path("AutoSize", Value::Bool(false));
    }
    handle
}

/// A control of a registered class, by name; its properties by name too.
pub(crate) fn dynamic(
    app: &mut App,
    parent: ComponentId,
    class: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    props: &[(&str, Value)],
) -> Option<ComponentId> {
    let mut comp = app.classes.construct(class)?;
    comp.as_control()?;
    comp.base_mut().name = format!("{class}{}", app.registry.iter().count());
    let id = app.insert_boxed(comp, Some(parent));
    app.set_parent(id, Some(parent));
    app.control_mut(id)?.ctl_mut().set_align(Align::None);
    app.control_mut(id)?
        .ctl_mut()
        .set_bounds_rect(Rect::bounds(x, y, w, h));
    for (name, value) in props {
        if let Some(c) = app.get_dyn_mut(id) {
            let _ = c.set_path(name, value.clone());
        }
    }
    Some(id)
}

pub(crate) fn text(s: &str) -> Value {
    Value::Str(s.to_string())
}

pub(crate) fn label(app: &mut App, parent: ComponentId, caption: &str, x: i32, y: i32, w: i32) {
    let l = add::<Label>(app, parent, "", x, y, w, 24);
    if let Some(c) = app.get_dyn_mut(l.id()) {
        let _ = c.set_path("AutoSize", Value::Bool(false));
    }
    app.get_mut::<Label>(l).unwrap().set_caption(caption);
    app.control_mut(l).unwrap().ctl_mut().set_font(Font {
        style: EnumSet::empty().with(FontStyle::Bold),
        ..Font::default()
    });
}

fn page(app: &mut App, host: ComponentId, name: &str) -> ComponentId {
    let p = add::<ScrollBox>(app, host, name, 0, 0, 100, 100);
    app.control_mut(p)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Client);
    app.control_mut(p).unwrap().ctl_mut().set_visible(false);
    if let Some(c) = app.get_dyn_mut(p.id()) {
        let _ = c.set_path("BorderStyle", Value::Ident("bsNone".into()));
    }
    p.id()
}

fn basic(app: &mut App, p: ComponentId) {
    label(app, p, "Button, BitBtn", 16, 8, 300);
    let b = add::<Button>(app, p, "", 16, 32, 112, 24);
    app.get_mut::<Button>(b).unwrap().set_caption("&Button");
    dynamic(
        app,
        p,
        "BitBtn",
        144,
        32,
        112,
        24,
        &[("Kind", Value::Ident("bkOK".into()))],
    );
    let d = add::<Button>(app, p, "", 272, 32, 112, 24);
    app.get_mut::<Button>(d).unwrap().set_caption("Disabled");
    app.control_mut(d).unwrap().ctl_mut().set_enabled(false);
    label(app, p, "Edit, ComboBox, SpinEdit", 16, 80, 300);
    let e = add::<Edit>(app, p, "", 16, 104, 200, 24);
    app.get_mut::<Edit>(e).unwrap().set_text("Edit me");
    let c = add::<ComboBox>(app, p, "", 232, 104, 152, 24);
    for s in ["Alpha", "Beta", "Gamma"] {
        app.get_mut::<ComboBox>(c).unwrap().items_mut().add(s);
    }
    app.get_mut::<ComboBox>(c).unwrap().set_item_index(1);
    dynamic(
        app,
        p,
        "SpinEdit",
        400,
        104,
        96,
        24,
        &[("Value", Value::Int(42))],
    );
    label(app, p, "CheckBox, RadioButton", 16, 152, 300);
    let k = add::<CheckBox>(app, p, "", 16, 176, 160, 24);
    app.get_mut::<CheckBox>(k).unwrap().set_caption("Check me");
    app.get_mut::<CheckBox>(k).unwrap().set_checked(true);
    let k2 = add::<CheckBox>(app, p, "", 16, 200, 160, 24);
    app.get_mut::<CheckBox>(k2)
        .unwrap()
        .set_caption("Unchecked");
    for (i, s) in ["One", "Two", "Three"].iter().enumerate() {
        let r = add::<RadioButton>(app, p, "", 200 + 0, 176 + i as i32 * 24, 140, 24);
        app.get_mut::<RadioButton>(r).unwrap().set_caption(*s);
        app.get_mut::<RadioButton>(r).unwrap().set_checked(i == 1);
    }
    label(app, p, "Memo, ListBox", 16, 272, 300);
    let m = add::<Memo>(app, p, "", 16, 296, 240, 120);
    app.get_mut::<Memo>(m)
        .unwrap()
        .set_text("A memo.\nSelect with the mouse,\ncopy with Ctrl+C.");
    let l = add::<ListBox>(app, p, "", 272, 296, 224, 120);
    for i in 1..=12 {
        app.get_mut::<ListBox>(l)
            .unwrap()
            .items_mut()
            .add(format!("List item {i}"));
    }
    label(app, p, "TrackBar, ProgressBar, Label", 16, 432, 300);
    dynamic(
        app,
        p,
        "TrackBar",
        16,
        456,
        240,
        24,
        &[("Max", Value::Int(100)), ("Position", Value::Int(35))],
    );
    let pb = add::<ProgressBar>(app, p, "", 272, 456, 224, 24);
    app.get_mut::<ProgressBar>(pb).unwrap().set_position(60);
    let lb = add::<Label>(app, p, "", 16, 504, 300, 24);
    app.get_mut::<Label>(lb)
        .unwrap()
        .set_caption("A plain Label.");
}

fn lists(app: &mut App, p: ComponentId) {
    label(app, p, "ListView", 16, 8, 300);
    if let Some(lv) = dynamic(
        app,
        p,
        "ListView",
        16,
        32,
        384,
        120,
        &[("ViewStyle", Value::Ident("vsReport".into()))],
    ) {
        if let Some(v) = app.get_mut::<ccl::comctrls::ListView>(lv) {
            v.add_column("Name", 160);
            v.add_column("Kind", 96);
            for (n, k) in [
                ("Ada", "Person"),
                ("Rust", "Language"),
                ("CCL", "Library"),
                ("Final Forge", "IDE"),
            ] {
                v.add_item(ccl::comctrls::ListItem::new(n, &[k]));
            }
        }
    }
    label(app, p, "TreeView", 416, 8, 300);
    let t = add::<TreeView>(app, p, "", 416, 32, 288, 240);
    if let Some(tv) = app.get_mut::<TreeView>(t) {
        let root = tv.items_mut().add(None, "Controls");
        let _ = root;
        for (n, kids) in [
            ("Standard", vec!["Button", "Edit", "ListBox"]),
            ("Containers", vec!["Panel", "GroupBox"]),
        ] {
            let g = tv.items_mut().add(Some(root), n);
            for k in kids {
                tv.items_mut().add(Some(g), k);
            }
        }
        // The first levels start open.
        tv.full_expand();
    }
    label(app, p, "StringGrid", 16, 192, 300);
    let g = add::<StringGrid>(app, p, "", 16, 216, 384, 168);
    if let Some(c) = app.get_dyn_mut(g.id()) {
        let _ = c.set_path("DefaultRowHeight", Value::Int(24));
        let _ = c.set_path("DefaultColWidth", Value::Int(96));
    }
    if let Some(sg) = app.get_mut::<StringGrid>(g) {
        sg.set_col_count(4);
        sg.set_row_count(6);
        for r in 0..6 {
            for c in 0..4 {
                sg.set_cell(
                    c,
                    r,
                    if r == 0 {
                        format!("Col {c}")
                    } else {
                        format!("{}", r * 10 + c)
                    },
                );
            }
        }
    }
    label(app, p, "CheckListBox", 416, 288, 300);
    if let Some(c) = dynamic(
        app,
        p,
        "CheckListBox",
        416,
        312,
        192,
        96,
        &[(
            "Items",
            Value::List(vec!["Alpha".into(), "Beta".into(), "Gamma".into()]),
        )],
    ) {
        let _ = c;
    }
}

fn containers(app: &mut App, p: ComponentId) {
    label(app, p, "PageControl", 16, 8, 300);
    let pc = add::<PageControl>(app, p, "", 16, 32, 360, 144);
    for (i, s) in ["First", "Second", "Third"].iter().enumerate() {
        let sheet = app.create_control::<TabSheet>(Some(p), pc.id());
        app.get_mut::<TabSheet>(sheet).unwrap().set_caption(*s);
        let l = add::<Label>(app, sheet.id(), "", 16, 16, 300, 24);
        app.get_mut::<Label>(l)
            .unwrap()
            .set_caption(format!("The {} page.", s.to_lowercase()));
        let _ = i;
    }
    label(app, p, "GroupBox", 392, 8, 300);
    let g = add::<GroupBox>(app, p, "", 392, 32, 240, 144);
    app.get_mut::<GroupBox>(g).unwrap().set_caption("Options");
    let k = add::<CheckBox>(app, g.id(), "", 16, 32, 200, 24);
    app.get_mut::<CheckBox>(k).unwrap().set_caption("Enabled");
    let b = add::<Button>(app, g.id(), "", 16, 64, 120, 24);
    app.get_mut::<Button>(b).unwrap().set_caption("Apply");
    label(app, p, "Panel, Splitter", 16, 200, 300);
    let left = add::<Panel>(app, p, "", 16, 224, 160, 96);
    app.get_mut::<Panel>(left)
        .unwrap()
        .set_caption("Left panel");
    app.control_mut(left)
        .unwrap()
        .ctl_mut()
        .set_color(Color::Rgb(0x2D, 0x6A, 0x9F));
    dynamic(app, p, "Splitter", 176, 224, 8, 96, &[]);
    let right = add::<Panel>(app, p, "", 184, 224, 192, 96);
    app.get_mut::<Panel>(right)
        .unwrap()
        .set_caption("Right panel");
    label(app, p, "ScrollBox", 392, 176, 300);
    let sb = add::<ScrollBox>(app, p, "", 392, 200, 240, 120);
    for i in 0..8 {
        let b = add::<Button>(app, sb.id(), "", 8, 8 + i * 32, 160, 24);
        app.get_mut::<Button>(b)
            .unwrap()
            .set_caption(format!("Scrolled button {}", i + 1));
    }
    label(app, p, "TabSet, Notebook", 16, 344, 300);
    dynamic(
        app,
        p,
        "TabSet",
        16,
        368,
        360,
        24,
        &[(
            "Tabs",
            Value::List(vec!["One".into(), "Two".into(), "Three".into()]),
        )],
    );
}

fn dialogs(app: &mut App, p: ComponentId) {
    label(app, p, "Dialogs: the widgetset draws them", 16, 8, 400);
    let mut y = 40;
    let b = add::<Button>(app, p, "", 16, y, 224, 24);
    app.get_mut::<Button>(b)
        .unwrap()
        .set_caption("Message box...");
    app.get_mut::<Button>(b).unwrap().on_click.set(|app, _, _| {
        let r = app.message_dlg(
            "Question",
            "Do you like the terminal widgetset?\nIt draws every control itself.",
            MsgDlgType::Confirmation,
            MsgDlgButtons::empty()
                .with(MsgDlgBtn::Yes)
                .with(MsgDlgBtn::No)
                .with(MsgDlgBtn::Cancel),
        );
        app.show_message(&format!("You chose {r:?}"));
    });
    y += 48;
    let b = add::<Button>(app, p, "", 16, y, 224, 24);
    app.get_mut::<Button>(b)
        .unwrap()
        .set_caption("Input prompt...");
    app.get_mut::<Button>(b).unwrap().on_click.set(|app, _, _| {
        let s = input_box(app, "Input", "Your name:", "Ada");
        app.show_message(&format!("Hello, {s}"));
    });
    y += 48;
    let b = add::<Button>(app, p, "", 16, y, 224, 24);
    app.get_mut::<Button>(b).unwrap().set_caption("Color...");
    app.get_mut::<Button>(b).unwrap().on_click.set(|app, _, _| {
        let mut d = ColorDialog::default();
        if d.execute(app) {
            app.show_message("Color chosen");
        }
    });
    y += 48;
    let pm = app.create::<PopupMenu>(Some(p));
    let items: Vec<_> = ["Cut", "Copy", "Paste"]
        .iter()
        .map(|n| app.create_menu_item(Some(p), pm.id(), n))
        .collect();
    for (i, it) in items.iter().enumerate() {
        app.get_mut::<MenuItem>(*it)
            .unwrap()
            .on_click
            .set(move |app, _, _| app.show_message(&format!("Menu item {}", i + 1)));
    }
    let area = add::<Panel>(app, p, "", 16, y, 320, 72);
    app.get_mut::<Panel>(area)
        .unwrap()
        .set_caption("Right-click for a popup menu");
    app.control_mut(area)
        .unwrap()
        .ctl_mut()
        .set_popup_menu(Some(pm.id()));
    let tip = add::<Button>(app, p, "", 272, 40, 224, 24);
    app.get_mut::<Button>(tip)
        .unwrap()
        .set_caption("Hover for a tooltip");
    app.control_mut(tip)
        .unwrap()
        .ctl_mut()
        .set_hint("A tooltip: a small floating box");
    app.control_mut(tip).unwrap().ctl_mut().set_show_hint(true);
}

fn material(app: &mut App, p: ComponentId) {
    label(app, p, "Material controls (feature `material`)", 16, 8, 400);
    let mut y = 40;
    let mut any = false;
    for (class, h, props) in [
        ("MdButton", 24, vec![("Caption", text("Filled button"))]),
        ("MdSwitch", 24, vec![("Caption", text("Switch"))]),
        ("MdTextField", 72, vec![("Label", text("Text field"))]),
        ("MdCard", 72, vec![]),
        (
            "MdCheck",
            24,
            vec![("Caption", text("Check")), ("Checked", Value::Bool(true))],
        ),
        ("MdSlider", 24, vec![("Value", Value::Float(40.0))]),
        ("MdProgress", 24, vec![("Value", Value::Float(0.65))]),
    ] {
        if dynamic(app, p, class, 16, y, 288, h, &props).is_some() {
            any = true;
            y += h + 24;
        }
    }
    // A second column: the bars, the segmented button and the other buttons.
    let mut y = 40;
    for (class, h, props) in [
        (
            "MdAppBar",
            48,
            vec![("Caption", text("Inbox")), ("Actions", text("search|more"))],
        ),
        (
            "MdSegmented",
            24,
            vec![
                ("Items", text("Day|Week|Month")),
                ("Selected", Value::Int(1)),
            ],
        ),
        (
            "MdButton",
            24,
            vec![
                ("Caption", text("Tonal")),
                ("Kind", Value::Ident("mbkTonal".into())),
            ],
        ),
        (
            "MdButton",
            24,
            vec![
                ("Caption", text("Outlined")),
                ("Kind", Value::Ident("mbkOutlined".into())),
            ],
        ),
        (
            "MdButton",
            24,
            vec![
                ("Caption", text("Text")),
                ("Kind", Value::Ident("mbkText".into())),
            ],
        ),
        (
            "MdRadio",
            24,
            vec![("Caption", text("Radio")), ("Checked", Value::Bool(true))],
        ),
        (
            "MdNavBar",
            48,
            vec![("Items", text("home:Home|search:Search|me:Me"))],
        ),
    ] {
        if dynamic(app, p, class, 352, y, 288, h, &props).is_some() {
            y += h + 24;
        }
    }
    if !any {
        let l = add::<Label>(app, p, "", 16, 40, 560, 48);
        app.get_mut::<Label>(l)
            .unwrap()
            .set_caption("This build has no Material controls: build with --features material.");
    }
}

/// Scroll bars, sliders, progress, switches, chips, strips and bars: the controls that have a cell form of their own.
fn bars(app: &mut App, p: ComponentId) {
    label(app, p, "ScrollBar", 16, 8, 200);
    if let Some(id) = dynamic(
        app,
        p,
        "ScrollBar",
        16,
        24,
        168,
        17,
        &[
            ("Kind", Value::Ident("sbVertical".into())),
            ("Max", Value::Int(100)),
            ("PageSize", Value::Int(30)),
            ("Position", Value::Int(20)),
        ],
    ) {
        // (Setting the kind swaps the width and the height.)
        app.control_mut(id)
            .unwrap()
            .ctl_mut()
            .set_bounds_rect(Rect::bounds(16, 24, 17, 168));
    }
    dynamic(
        app,
        p,
        "ScrollBar",
        56,
        32,
        224,
        24,
        &[
            ("Max", Value::Int(100)),
            ("PageSize", Value::Int(20)),
            ("Position", Value::Int(40)),
        ],
    );
    label(app, p, "TrackBar", 56, 72, 200);
    dynamic(
        app,
        p,
        "TrackBar",
        56,
        96,
        224,
        24,
        &[("Max", Value::Int(100)), ("Position", Value::Int(60))],
    );
    dynamic(
        app,
        p,
        "TrackBar",
        56,
        128,
        224,
        24,
        &[("Max", Value::Int(100)), ("Position", Value::Int(10))],
    );
    label(
        app,
        p,
        "ProgressBar, marquee, ActivityIndicator",
        320,
        8,
        400,
    );
    let pb = add::<ProgressBar>(app, p, "", 320, 32, 240, 24);
    app.get_mut::<ProgressBar>(pb).unwrap().set_position(42);
    dynamic(
        app,
        p,
        "ProgressBar",
        320,
        64,
        240,
        24,
        &[("Style", Value::Ident("pbstMarquee".into()))],
    );
    dynamic(app, p, "ActivityIndicator", 576, 32, 48, 24, &[]);
    dynamic(
        app,
        p,
        "LinearGauge",
        320,
        96,
        240,
        24,
        &[("Value", Value::Float(65.0))],
    );
    dynamic(
        app,
        p,
        "RadialGauge",
        576,
        64,
        144,
        24,
        &[("Value", Value::Float(75.0)), ("Title", text("CPU"))],
    );
    label(app, p, "ToggleSwitch, Chip, Badge", 320, 144, 400);
    dynamic(
        app,
        p,
        "ToggleSwitch",
        320,
        168,
        160,
        24,
        &[("State", Value::Ident("tssOn".into()))],
    );
    dynamic(app, p, "ToggleSwitch", 320, 200, 160, 24, &[]);
    dynamic(
        app,
        p,
        "Chip",
        500,
        168,
        128,
        24,
        &[("Caption", text("Rust")), ("Checked", Value::Bool(true))],
    );
    dynamic(
        app,
        p,
        "Chip",
        500,
        200,
        128,
        24,
        &[("Caption", text("Filter")), ("Closable", Value::Bool(true))],
    );
    dynamic(
        app,
        p,
        "Badge",
        640,
        168,
        48,
        24,
        &[("Count", Value::Int(7))],
    );
    label(app, p, "TabBar, HeaderControl", 16, 240, 400);
    if let Some(id) = dynamic(app, p, "TabBar", 16, 264, 360, 24, &[]) {
        if let Some(t) = app.get_mut::<ccl::tabbar::TabBar>(id) {
            for c in ["main.rs", "lib.rs", "tui.rs"] {
                t.add_tab(c);
            }
        }
    }
    if let Some(id) = dynamic(app, p, "HeaderControl", 16, 304, 360, 24, &[]) {
        if let Some(h) = app.get_mut::<ccl::headerctrl::HeaderControl>(id) {
            for (t, w) in [("Name", 120), ("Size", 96), ("Modified", 128)] {
                h.sections_mut().push(ccl::headerctrl::HeaderSection {
                    text: t.into(),
                    width: w,
                    ..Default::default()
                });
            }
        }
    }
    label(app, p, "ToolBar", 16, 408, 400);
    let tb = add::<ccl::comctrls::ToolBar>(app, p, "", 16, 432, 360, 24);
    app.control_mut(tb)
        .unwrap()
        .ctl_mut()
        .set_align(Align::None);
    app.get_mut::<ccl::comctrls::ToolBar>(tb)
        .unwrap()
        .button_width = 56;
    for (i, cap) in ["New", "Open", "|", "Save", "Run"].iter().enumerate() {
        let b = app.create_control::<ccl::comctrls::ToolButton>(Some(p), tb.id());
        if *cap == "|" {
            if let Some(c) = app.get_dyn_mut(b.id()) {
                let _ = c.set_path("Style", Value::Ident("tbsDivider".into()));
            }
        } else {
            app.get_mut::<ccl::comctrls::ToolButton>(b)
                .unwrap()
                .ctl_mut()
                .set_caption(*cap);
        }
        let _ = i;
    }
    label(app, p, "StatusBar", 16, 344, 400);
    if let Some(id) = dynamic(app, p, "StatusBar", 16, 368, 520, 24, &[]) {
        if let Some(sb) = app.get_mut::<ccl::comctrls::StatusBar>(id) {
            for _ in 0..3 {
                sb.add_panel(128);
            }
            for (i, panel) in sb.panels_mut().iter_mut().enumerate() {
                panel.text = ["Ready", "Ln 12, Col 4", "UTF-8"][i].into();
            }
        }
    }
}

fn code(app: &mut App, p: ComponentId) {
    label(app, p, "CodeEdit (feature `code-editor`)", 16, 8, 400);
    let src = "fn main() {\n    let answer = 6 * 7;\n    println!(\"{answer}\");\n}\n";
    if let Some(id) = dynamic(
        app,
        p,
        "CodeEdit",
        16,
        32,
        560,
        192,
        &[(
            "Lines",
            Value::List(src.lines().map(String::from).collect()),
        )],
    ) {
        // Diagnostics become colored curly underlines.
        use ccl::extra::codeedit::{CodeEdit, DiagnosticSeverity, EditorDiagnostic, TextRange};
        if let Some(e) = app.get_mut::<CodeEdit>(id) {
            e.set_diagnostics(vec![
                EditorDiagnostic {
                    range: TextRange::on_line(1, 8, 14),
                    severity: DiagnosticSeverity::Warning,
                    message: "unused".into(),
                    source: None,
                    code: None,
                    related: Vec::new(),
                },
                EditorDiagnostic {
                    range: TextRange::on_line(2, 4, 11),
                    severity: DiagnosticSeverity::Error,
                    message: "no such macro".into(),
                    source: None,
                    code: None,
                    related: Vec::new(),
                },
            ]);
        }
    } else {
        let l = add::<Label>(app, p, "", 16, 40, 560, 48);
        app.get_mut::<Label>(l)
            .unwrap()
            .set_caption("This build has no code editor: build with --features code-editor.");
    }
}

/// Classes that mean nothing alone, or are not controls to look at.
const HIDDEN: &[&str] = &[
    "Form",
    "TabSheet",
    "Page",
    "NavPanePage",
    "WizardPage",
    "PairSplitterSide",
    "ToolButton",
    "StatusPanel",
    "EmbeddedFormPanel",
    "Frame",
    "DataModule",
    "MdAppBar",
    "MdNavBar",
    "ScrollBox",
];

fn all(app: &mut App, p: ComponentId) {
    let mut names: Vec<String> = app.classes.names().to_vec();
    names.sort_by_key(|n| n.to_lowercase());
    let mut y = 8;
    let mut shown = 0;
    for name in names.into_iter().take(
        std::env::var("GAL_LIMIT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(usize::MAX),
    ) {
        if HIDDEN.iter().any(|h| h.eq_ignore_ascii_case(&name)) {
            continue;
        }
        let ok = app
            .classes
            .construct(&name)
            .is_some_and(|c| c.as_control().is_some() && c.as_form().is_none());
        if !ok {
            continue;
        }
        let caption = [("Caption", text(&name)), ("Text", text(&name))];
        let items = [(
            "Items",
            Value::List(vec!["One".into(), "Two".into(), "Three".into()]),
        )];
        label(app, p, &name, 16, y, 200);
        // Each sample in a panel of its own: what grows beyond it is clipped.
        let cell = add::<Panel>(app, p, "", 224, y, 288, 48);
        if let Some(c) = app.get_dyn_mut(cell.id()) {
            let _ = c.set_path("BevelOuter", Value::Ident("bvNone".into()));
        }
        // A button is one text row: in two rows its caption would sit on the upper or the lower one by rounding.
        let one_row = matches!(
            name.as_str(),
            "BitBtn" | "Button" | "SpeedButton" | "ToolButton" | "MdButton"
        );
        if let Some(id) = dynamic(
            app,
            cell.id(),
            &name,
            0,
            0,
            288,
            if one_row { 24 } else { 48 },
            &[],
        ) {
            for (k, v) in caption.iter().chain(items.iter()) {
                if let Some(c) = app.get_dyn_mut(id) {
                    let _ = c.set_path(k, v.clone());
                }
            }
            // Collections cannot be set by name: these classes get a few items.
            if let Some(c) = app
                .get_dyn_mut(id)
                .and_then(|c| c.as_any_mut().downcast_mut::<ccl::breadcrumb::Breadcrumb>())
            {
                c.set_path("Home/Documents/Report");
            }
            if let Some(c) = app.get_dyn_mut(id).and_then(|c| {
                c.as_any_mut()
                    .downcast_mut::<ccl::buttongroup::ButtonGroup>()
            }) {
                for cap in ["Day", "Week", "Month"] {
                    c.items_mut().push(ccl::buttongroup::GrpButtonItem {
                        caption: cap.into(),
                        ..Default::default()
                    });
                }
            }
            if let Some(c) = app
                .get_dyn_mut(id)
                .and_then(|c| c.as_any_mut().downcast_mut::<ccl::avatar::AvatarGroup>())
            {
                for n in ["Ada Lovelace", "Alan Turing", "Grace Hopper"] {
                    c.add(n);
                }
            }
            // Controls that dock or align themselves stay where they are.
        }
        y += 64;
        shown += 1;
    }
    let l = add::<Label>(app, p, "", 16, y, 400, 24);
    app.get_mut::<Label>(l)
        .unwrap()
        .set_caption(format!("{shown} classes."));
}

/// A gradient with a ring, as pixels: what the image ladder shows.
fn sample_image() -> ccl::graphics::Image {
    let (w, h) = (96, 96);
    let mut img = ccl::graphics::Image::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (x as f64 - 48.0, y as f64 - 48.0);
            let d = (dx * dx + dy * dy).sqrt();
            let ring = (38.0..44.0).contains(&d);
            let (r, g, b) = if ring {
                (255, 255, 255)
            } else {
                (
                    x as u32 * 255 / 95,
                    y as u32 * 255 / 95,
                    200 - (x as u32 + y as u32) * 100 / 190,
                )
            };
            img.pixels[(y * w + x) as usize] = 0xFF00_0000 | r << 16 | g << 8 | b;
        }
    }
    img
}

fn terminal_features(app: &mut App, p: ComponentId) {
    let feats = app.widgetset_as::<TuiWidgetset>().map(|w| w.features());
    label(app, p, "What this terminal can do (detected)", 16, 8, 400);
    let mut y = 32;
    match &feats {
        Some(f) => {
            let l = add::<Label>(app, p, "", 16, y, 700, 24);
            app.get_mut::<Label>(l).unwrap().set_caption(format!(
                "Terminal: {}   images: {}",
                f.terminal.name(),
                f.rungs()
                    .iter()
                    .map(|r| r.name())
                    .collect::<Vec<_>>()
                    .join(" > ")
            ));
            y += 32;
            for (i, (name, on)) in f.table().into_iter().enumerate() {
                let l = add::<Label>(
                    app,
                    p,
                    "",
                    16 + (i as i32 % 2) * 280,
                    y + (i as i32 / 2) * 24,
                    272,
                    24,
                );
                app.get_mut::<Label>(l)
                    .unwrap()
                    .set_caption(format!("{} {name}", if on { "✓" } else { "✗" }));
            }
            y += 8 * 24 + 16;
        }
        None => {
            let l = add::<Label>(app, p, "", 16, y, 560, 24);
            app.get_mut::<Label>(l)
                .unwrap()
                .set_caption("Not the terminal widgetset: no terminal features.");
            y += 48;
        }
    }
    label(
        app,
        p,
        "Hyperlinks (OSC 8) and squiggles (SGR 4:3, 58)",
        16,
        y,
        500,
    );
    let l = add::<Label>(app, p, "", 16, y + 24, 560, 24);
    app.get_mut::<Label>(l)
        .unwrap()
        .set_caption("Docs: https://github.com/microsoft/terminal  (Ctrl+click)");
    let e = add::<Label>(app, p, "", 16, y + 48, 400, 24);
    app.get_mut::<Label>(e)
        .unwrap()
        .set_caption("a misspeled word and an error");
    app.control_mut(e).unwrap().ctl_mut().set_font(Font {
        color: Color::Rgb(220, 50, 50),
        style: EnumSet::empty().with(FontStyle::Underline),
        ..Font::default()
    });
    label(
        app,
        p,
        "Taskbar progress (OSC 9;4) and notifications",
        16,
        y + 88,
        500,
    );
    let pb = add::<ProgressBar>(app, p, "", 16, y + 112, 240, 24);
    app.get_mut::<ProgressBar>(pb).unwrap().set_position(30);
    let b = add::<Button>(app, p, "", 272, y + 112, 120, 24);
    app.get_mut::<Button>(b).unwrap().set_caption("Advance");
    app.get_mut::<Button>(b)
        .unwrap()
        .on_click
        .set(move |app, _, _| {
            let v = app.get::<ProgressBar>(pb).map_or(0, |p| p.position());
            if let Some(p) = app.get_mut::<ProgressBar>(pb) {
                p.set_position(if v >= 100 { 0 } else { v + 10 });
            }
        });
    let n = add::<Button>(app, p, "", 408, y + 112, 144, 24);
    app.get_mut::<Button>(n).unwrap().set_caption("Notify");
    app.get_mut::<Button>(n).unwrap().on_click.set(|app, _, _| {
        if let Some(ws) = app.widgetset_as::<TuiWidgetset>() {
            ws.notify("CCL gallery", "Hello from the terminal widgetset");
        }
    });
    label(app, p, "An image through the ladder", 16, y + 160, 500);
    dynamic(
        app,
        p,
        "Image",
        16,
        y + 184,
        192,
        96,
        &[
            ("Picture", Value::Picture(Some(sample_image()))),
            ("Stretch", Value::Bool(true)),
        ],
    );
}

fn status_text(ev: &InputEvent, cols: i32) -> Option<String> {
    Some(match ev {
        InputEvent::MouseDown { pos, button, .. } => format!(
            "mouse down {button:?} at cell {},{}",
            pos.x / 8,
            pos.y / 24 + cols * 0
        ),
        InputEvent::MouseUp { pos, .. } => format!("mouse up at cell {},{}", pos.x / 8, pos.y / 24),
        InputEvent::MouseMove { pos, .. } if pos.x >= 0 => {
            format!("pointer at cell {},{}", pos.x / 8, pos.y / 24)
        }
        InputEvent::KeyDown { key, shift } => format!("key {:#04x} {shift:?}", key.0),
        InputEvent::KeyPress(c) => format!("typed {c:?}"),
        InputEvent::DblClick { .. } => "double click".to_string(),
        _ => return None,
    })
}

pub(crate) fn build(app: &mut App) -> (ComponentId, Pages, Handle<ListBox>) {
    let form = app.create_form::<Form>();
    let me = form.id();
    {
        let f = app.form_mut(form).unwrap();
        f.set_caption("CCL gallery");
        f.ctl_mut().set_size(960, 600);
    }
    // The menu.
    let menu = app.create::<MainMenu>(Some(me));
    let item =
        |app: &mut App, parent: ComponentId, caption: &str, f: Option<Box<dyn FnMut(&mut App)>>| {
            let it = app.create_menu_item(Some(me), parent, caption);
            if let Some(mut f) = f {
                app.get_mut::<MenuItem>(it)
                    .unwrap()
                    .on_click
                    .set(move |app, _, _| f(app));
            }
            it.id()
        };
    let file = item(app, menu.id(), "&File", None);
    item(app, file, "E&xit", Some(Box::new(|app| app.terminate())));
    let view = item(app, menu.id(), "&View", None);
    let theme = item(app, view, "&Theme", None);
    item(
        app,
        theme,
        "&Dark",
        Some(Box::new(|app| widget_set_dark(app, true))),
    );
    item(
        app,
        theme,
        "&Light",
        Some(Box::new(|app| widget_set_dark(app, false))),
    );
    // The look of the terminal widgetset: Textual's (the default) or the classic one.
    let look = item(app, view, "L&ook", None);
    for (cap, t) in [("&Textual", Theme::Textual), ("&Classic", Theme::Classic)] {
        item(
            app,
            look,
            cap,
            Some(Box::new(move |app| {
                if let Some(ws) = app.widgetset_as::<TuiWidgetset>() {
                    ws.set_theme(t);
                }
                app.request_paint();
            })),
        );
    }
    let border = item(app, view, "&Frames", None);
    for (cap, b) in [
        ("&Single", FrameStyle::Light),
        ("&Rounded", FrameStyle::Rounded),
        ("&Double", FrameStyle::Double),
        ("&Heavy", FrameStyle::Heavy),
        ("&ASCII", FrameStyle::Ascii),
    ] {
        item(
            app,
            border,
            cap,
            Some(Box::new(move |app| {
                if let Some(ws) = app.widgetset_as::<TuiWidgetset>() {
                    ws.set_border(b);
                }
                app.request_paint();
            })),
        );
    }
    let depth = item(app, view, "&Colors", None);
    for (cap, d) in [
        ("&True color", ColorDepth::True),
        ("&256", ColorDepth::Ansi256),
        ("&16", ColorDepth::Ansi16),
        ("&None", ColorDepth::Mono),
    ] {
        item(
            app,
            depth,
            cap,
            Some(Box::new(move |app| {
                if let Some(ws) = app.widgetset_as::<TuiWidgetset>() {
                    ws.set_color_depth(d);
                }
                app.request_paint();
            })),
        );
    }
    let help = item(app, menu.id(), "&Help", None);
    item(
        app,
        help,
        "&About...",
        Some(Box::new(|app| {
            app.show_message(
                "CCL terminal gallery\nEvery control is painted by CCL onto terminal cells.",
            )
        })),
    );
    app.form_mut(form)
        .unwrap()
        .form_mut()
        .set_menu(Some(menu.id()));

    // The status bar, the navigation list and the pages.
    let status = add::<Label>(app, me, "Status", 0, 0, 100, 24);
    app.control_mut(status)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Bottom);
    app.get_mut::<Label>(status).unwrap().set_caption("Ready");
    let nav = add::<ListBox>(app, me, "Nav", 0, 0, 176, 100);
    app.control_mut(nav)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Left);
    let host = add::<Panel>(app, me, "Host", 0, 0, 100, 100);
    app.control_mut(host)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Client);

    let mut pages: Pages = Vec::new();
    type Builder = fn(&mut App, ComponentId);
    let builders: [(&str, Builder); 9] = [
        ("Basic", basic),
        ("Lists and trees", lists),
        ("Containers", containers),
        ("Dialogs", dialogs),
        ("Terminal features", terminal_features),
        ("Material", material),
        ("Code editor", code),
        ("Bars and switches", bars),
        ("All controls", all),
    ];
    for (name, build) in builders {
        let pg = page(app, host.id(), name);
        build(app, pg);
        app.get_mut::<ListBox>(nav).unwrap().items_mut().add(name);
        pages.push((name.to_string(), pg));
    }
    let ids: Vec<ComponentId> = pages.iter().map(|(_, id)| *id).collect();
    // (The list is taken out of the application while its own event runs: the sender is the list.)
    let show = move |app: &mut App, sender: &mut dyn Component| {
        let i = sender
            .as_any()
            .downcast_ref::<ListBox>()
            .map_or(0, |l| l.item_index().max(0) as usize);
        for (n, id) in ids.iter().enumerate() {
            if let Some(c) = app.control_mut(*id) {
                c.ctl_mut().set_visible(n == i);
            }
        }
    };
    let (s2, s3, s4) = (show.clone(), show.clone(), show.clone());
    app.get_mut::<ListBox>(nav)
        .unwrap()
        .on_selection_change
        .set(move |app, sender, _| s2(app, sender));
    app.get_mut::<ListBox>(nav)
        .unwrap()
        .ctl_mut()
        .on_mouse_up
        .set(move |app, sender, _| s3(app, sender));
    app.get_mut::<ListBox>(nav)
        .unwrap()
        .ctl_mut()
        .on_key_up
        .set(move |app, sender, _| s4(app, sender));
    app.get_mut::<ListBox>(nav).unwrap().set_item_index(0);
    if let Some(c) = app.control_mut(pages[0].1) {
        c.ctl_mut().set_visible(true);
    }
    app.events.on_user_input.set(move |app, ev| {
        if let Some(t) = status_text(ev, 0) {
            if let Some(l) = app.get_mut::<Label>(status) {
                l.set_caption(t);
            }
        }
    });
    (me, pages, nav)
}

/// The last frame as a cell file (`cols rows`, then a `char fg bg attrs width` line per cell) for tools that draw it.
fn dump_cells(screen: &ccl::widgetsets::tui::HeadlessHandle, path: &str) {
    let Some(g) = screen.grid() else { return };
    let mut out = format!("{} {}\n", g.cols, g.rows);
    for c in &g.cells {
        out.push_str(&format!(
            "{} {:02x}{:02x}{:02x} {:02x}{:02x}{:02x} {} {}\n",
            c.ch as u32, c.fg.0, c.fg.1, c.fg.2, c.bg.0, c.bg.1, c.bg.2, c.attrs, c.width
        ));
    }
    let _ = std::fs::write(path, out);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let dark = !args.iter().any(|a| a == "--light");
    if let Some(i) = args.iter().position(|a| a == "--dump") {
        let (cols, rows) = args
            .get(i + 1)
            .and_then(|s| s.split_once('x'))
            .and_then(|(c, r)| Some((c.parse().ok()?, r.parse().ok()?)))
            .unwrap_or((120, 34));
        let only: Option<usize> = args
            .iter()
            .position(|a| a == "--page")
            .and_then(|j| args.get(j + 1))
            .and_then(|v| v.parse().ok());
        let (ws, screen) = TuiWidgetset::headless(cols, rows);
        let mut app = App::new(Box::new(ws));
        widget_set_dark(&mut app, dark);
        if args.iter().any(|a| a == "--look") && args.iter().any(|a| a == "material") {
            #[cfg(feature = "material")]
            ccl::material::install(&mut app, dark);
        }
        let (main, pages, nav_list) = build(&mut app);
        app.set_main_form(Some(main));
        app.show_form(main);
        app.pump(4);
        let nav = pages.len();
        for n in 0..nav {
            if only.is_some_and(|o| o != n) {
                continue;
            }
            // Click the entry in the list.
            screen.click_text(&pages[n].0);
            for _ in 0..8 {
                app.pump(1);
            }
            eprintln!(
                "index {:?} top {:?}",
                app.get::<ListBox>(nav_list).map(|l| l.item_index()),
                app.control(nav_list).map(|c| c.ctl().bounds())
            );
            if let Some(h) = args
                .iter()
                .position(|a| a == "--hover")
                .and_then(|j| args.get(j + 1))
                .and_then(|v| v.split_once(','))
                .and_then(|(c, r)| Some((c.parse::<i32>().ok()?, r.parse::<i32>().ok()?)))
            {
                screen.mouse_move(h.0, h.1);
                if args.iter().any(|a| a == "--press") {
                    screen.mouse_down(h.0, h.1);
                }
                for _ in 0..8 {
                    app.pump(1);
                }
            }
            println!("==== page {n}: {} ====\n{}", pages[n].0, screen.screen());
            if let Some(dir) = args
                .iter()
                .position(|a| a == "--cells")
                .and_then(|j| args.get(j + 1))
            {
                dump_cells(&screen, &format!("{dir}/page{n}.cells"));
            }
            if args.iter().any(|a| a == "--colors") {
                println!("{}", screen.color_map());
            }
            if args.iter().any(|a| a == "--press") {
                screen.mouse_up(0, 0);
            }
        }
        if let Some(j) = args.iter().position(|a| a == "--dump-ansi") {
            let _ = std::fs::write(
                args.get(j + 1).map(String::as_str).unwrap_or("tui.ansi"),
                screen.take_ansi(),
            );
        }
        return;
    }
    let mut app = match TuiWidgetset::new() {
        Ok(ws)
            if !args
                .iter()
                .any(|a| a.starts_with("--widgetset=") && a != "--widgetset=tui") =>
        {
            App::new(Box::new(ws))
        }
        Ok(_) | Err(_) => App::new(ccl::widgetsets::default_widgetset(Vec::new())),
    };
    app.title = "CCL gallery".into();
    widget_set_dark(&mut app, dark);
    let (main, _, _) = build(&mut app);
    app.set_main_form(Some(main));
    app.run();
}
