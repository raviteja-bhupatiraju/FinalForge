//! The Component Gallery sample (File > New Items > Sample: Component
//! Gallery, and `samples/gallery`): one form, laid out like a control
//! showcase.  A title band (with a search box that jumps to the page of a
//! component) and a toolbar sit at the top, a tab strip picks a category
//! (Basics, Inputs, Lists and Grids...), a second, vertical strip inside
//! it one of the category's pages, and every CCL component is on a page,
//! in captioned groups, doing what it does: the
//! editors and lists, the panels that lay out, the pickers, the rich and
//! code editors, the charts, the web view, every dialog, printing, timers,
//! the tray icon, validators, storage and a data-aware grid on a CSV file.
//! The status bar names the category and page and what was last done.
//! `docs/gallery-coverage.md` lists every registered class and where the
//! gallery shows it; a test keeps that complete.
//!
//! The layout follows one grid: 16 px around a page and between groups,
//! 8 px between related controls, 23 px edits and 25 px buttons, labels
//! on their control's baseline.  The groups of the last row grow with the
//! window, and so do the lists, grids, memos and charts in them.

use std::path::{Path, PathBuf};

use super::wizards::{UnitFiles, unit_files, write_project};
use ccl::app::App;
use ccl::component::ComponentId;
use ccl::reflect::Value;
use ccl::types::Color;

fn set(app: &mut App, id: ComponentId, prop: &str, v: Value) {
    if let Some(c) = app.get_dyn_mut(id)
        && let Err(e) = c.set_path(prop, v)
    {
        panic!("{}.{prop}: {e}", c.class_name());
    }
}

fn ident(s: &str) -> Value {
    Value::Ident(s.to_string())
}
fn text(s: &str) -> Value {
    Value::Str(s.to_string())
}
fn event(s: &str) -> Value {
    Value::Method(Some(super::codegen::handler_fn_name(s)))
}
fn int(v: i64) -> Value {
    Value::Int(v)
}
fn yes() -> Value {
    Value::Bool(true)
}
fn rgb(r: u8, g: u8, b: u8) -> Value {
    Value::Color(Color::Rgb(r, g, b))
}
fn lines(l: &[&str]) -> Value {
    Value::List(l.iter().map(|s| s.to_string()).collect())
}
/// `Items` of a collection whose items have only a caption.
fn captions(field: &str, l: &[&str]) -> Value {
    Value::Items(
        l.iter()
            .map(|c| vec![(field.to_string(), text(c))])
            .collect(),
    )
}
fn bounds(x: i64, y: i64, w: i64, h: i64) -> [(&'static str, Value); 4] {
    [
        ("Left", int(x)),
        ("Top", int(y)),
        ("Width", int(w)),
        ("Height", int(h)),
    ]
}

/// A component of class `class` named `name`, owned by the form and (for
/// a control) inside `parent`, with `props`.
fn add(
    app: &mut App,
    root: ComponentId,
    parent: ComponentId,
    class: &str,
    name: &str,
    props: &[(&str, Value)],
) -> ComponentId {
    let comp = app
        .classes
        .construct(class)
        .unwrap_or_else(|| panic!("no class {class}"));
    let control = comp.as_control().is_some();
    let id = app.insert_boxed(comp, Some(root));
    TRACK.with(|t| {
        let mut t = t.borrow_mut();
        let page = t.page.clone();
        t.made.push((page, class.to_string()));
    });
    if let Some(c) = app.get_dyn_mut(id) {
        c.base_mut().set_name(name);
    }
    if control {
        app.set_parent(id, Some(parent));
    }
    for (p, v) in props {
        set(app, id, p, v.clone());
    }
    id
}

/// `props` plus bounds.
fn at(
    x: i64,
    y: i64,
    w: i64,
    h: i64,
    props: &[(&'static str, Value)],
) -> Vec<(&'static str, Value)> {
    bounds(x, y, w, h)
        .into_iter()
        .chain(props.iter().cloned())
        .collect()
}

// ---- the grid ---------------------------------------------------------------
//
// The groups are placed by `Align` and `BorderSpacing`, not by anchors, so
// that they follow the window however its pages were first laid out: a
// page is its header, then columns or rows (borderless panels) of groups;
// the last group of a column takes the rest of it, and the list, grid, memo
// or chart in a group fills it.

/// A page's margin, and the space between groups.
const M: i64 = 16;
/// The width of a page's content at the default window size.
const FULL: i64 = 848;
/// Two columns: a group's width, and the left column's (with its margin).
const W2: i64 = (FULL - M) / 2;
const COL2: i64 = M + W2;
/// Three columns.
const W3: i64 = (FULL - 2 * M) / 3;
const COL3: i64 = M + W3;
/// Inside a group: the first control's place, and the width left for
/// controls (`w - INNER`).
const GX: i64 = 10;
const GY: i64 = 6;
const INNER: i64 = 24;
/// A group's height for content whose lowest control ends at `bottom`.
const fn gh(bottom: i64) -> i64 {
    bottom + 30
}
/// The heights of an edit and a button, and a row of edits.
const EH: i64 = 23;
const BH: i64 = 25;
const ROW: i64 = EH + 8;

/// `BorderSpacing` (left, top, right, bottom): a group in a column or row
/// that has another to its right, and the rightmost one.
const NEXT: [i64; 4] = [M, 0, 0, M];
const LAST: [i64; 4] = [M, 0, M, M];
/// A control that fills a group, and one along its top.
const FILL: [i64; 4] = [8, 6, 8, 8];
const TOPROW: [i64; 4] = [8, 6, 8, 0];

/// `props` with `Align`, the size across it (`Height` for `alTop` and
/// `alBottom`, `Width` for `alLeft` and `alRight`) and `BorderSpacing`.
fn al(
    align: &str,
    size: i64,
    sp: [i64; 4],
    props: &[(&'static str, Value)],
) -> Vec<(&'static str, Value)> {
    let mut v = vec![("Align", ident(align))];
    match align {
        "alTop" | "alBottom" => v.push(("Height", int(size))),
        "alLeft" | "alRight" => v.push(("Width", int(size))),
        _ => {}
    }
    for (k, n) in [
        "BorderSpacing.Left",
        "BorderSpacing.Top",
        "BorderSpacing.Right",
        "BorderSpacing.Bottom",
    ]
    .into_iter()
    .zip(sp)
    {
        if n != 0 {
            v.push((k, int(n)));
        }
    }
    v.extend(props.iter().cloned());
    v
}

/// A borderless panel holding a column or a row of groups.
fn strip(
    app: &mut App,
    f: ComponentId,
    p: ComponentId,
    name: &str,
    align: &str,
    size: i64,
) -> ComponentId {
    add(
        app,
        f,
        p,
        "Panel",
        name,
        &al(
            align,
            size,
            [0; 4],
            &[("Caption", text("")), ("BevelOuter", ident("bvNone"))],
        ),
    )
}

/// A label; `y` is its top (a control's top + 4 puts it on the control's
/// baseline).
#[allow(clippy::too_many_arguments)] // a form-building helper: positional geometry like its siblings
fn label(
    app: &mut App,
    f: ComponentId,
    p: ComponentId,
    name: &str,
    caption: &str,
    x: i64,
    y: i64,
    w: i64,
) -> ComponentId {
    add(
        app,
        f,
        p,
        "Label",
        name,
        &at(x, y, w, 15, &[("Caption", text(caption))]),
    )
}

/// A captioned group, placed by `Align`.
#[allow(clippy::too_many_arguments)]
fn group(
    app: &mut App,
    f: ComponentId,
    p: ComponentId,
    name: &str,
    caption: &str,
    align: &str,
    size: i64,
    sp: [i64; 4],
) -> ComponentId {
    add(
        app,
        f,
        p,
        "GroupBox",
        name,
        &al(align, size, sp, &[("Caption", text(caption))]),
    )
}

/// The pages, by category: the tab's text (also the page's caption), the
/// page's name.  A category is a tab of the form's page control; its
/// pages are the tabs (on the left) of a page control inside it.
type PageInfo = (&'static str, &'static str);
const NAV: &[(&str, &[PageInfo])] = &[
    (
        "Basics",
        &[
            ("Standard", "StandardPage"),
            ("Buttons and Labels", "ButtonsPage"),
            ("Modern Controls", "ModernPage"),
            ("Material Controls", "MaterialPage"),
        ],
    ),
    ("Inputs", &[("Editors and Pickers", "EditorsPage")]),
    (
        "Lists and Grids",
        &[
            ("Lists", "ListsPage"),
            ("Grids", "GridsPage"),
            ("Common Controls", "CommonPage"),
        ],
    ),
    (
        "Layout",
        &[
            ("Layout Panels", "LayoutPage"),
            ("Containers", "ContainersPage"),
            ("Navigation", "NavigationPage"),
            ("Command Panels", "CommandPage"),
        ],
    ),
    (
        "Rich Text and Code",
        &[
            ("Text and Code", "TextPage"),
            ("Markdown and Diff", "MarkdownPage"),
            ("Rendered Documents", "RenderedPage"),
        ],
    ),
    (
        "Data",
        &[
            ("Data-aware Controls", "DataPage"),
            ("SQL Database", "SqlPage"),
            ("Bindings", "BindingsPage"),
        ],
    ),
    (
        "Charts",
        &[("Charts", "ChartPage"), ("Dashboard", "DashboardPage")],
    ),
    (
        "Services",
        &[
            ("Dialogs", "DialogsPage"),
            ("Actions", "ActionsPage"),
            ("System and Services", "SystemPage"),
            ("Validation and Storage", "ValidationPage"),
        ],
    ),
    (
        "Media and Web",
        &[
            ("Shapes and Images", "GraphicsPage"),
            ("Media", "MediaPage"),
            ("Web and Print Preview", "WebPage"),
        ],
    ),
    (
        "Themes",
        &[("Theme Switcher", "ThemePage"), ("Window Look", "LookPage")],
    ),
    (
        "Access and i18n",
        &[("Accessibility and i18n", "AccessPage")],
    ),
    ("Packages", &[("Network and Python", "PackagesPage")]),
];

/// The image list's glyphs, in order (`FormCreate` adds them): command
/// glyphs by name, the others are class glyphs.
const GLYPHS: &[&str] = &[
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
];
const IMG_OPEN: i64 = 0;
const IMG_SAVE: i64 = 1;
const IMG_FONT: i64 = 2;
const IMG_COLOR: i64 = 3;
const IMG_PRINT: i64 = 4;
const IMG_FIND: i64 = 6;
const IMG_ABOUT: i64 = 7;

fn page_by_name(name: &str) -> &'static str {
    NAV.iter()
        .flat_map(|(_, p)| p.iter())
        .find(|p| p.1 == name)
        .map(|p| p.0)
        .unwrap_or_else(|| panic!("no page {name}"))
}

/// The category of page `name`: its index, and the page control inside
/// the category's tab.
fn category_of(name: &str) -> usize {
    NAV.iter()
        .position(|(_, p)| p.iter().any(|p| p.1 == name))
        .unwrap_or_else(|| panic!("no page {name}"))
}

/// What the build learns about the pages: the class of every component
/// (for the page's "Classes" line and the search box), and the labels
/// that name them.
#[derive(Default)]
struct Tracker {
    /// The page being built.
    page: String,
    /// Every component made: (page name, class).
    made: Vec<(String, String)>,
    /// The "Classes" label of each page: (page name, label).
    class_labels: Vec<(String, ComponentId)>,
    /// The page control of each category.
    subs: Vec<ComponentId>,
}

thread_local! {
    static TRACK: std::cell::RefCell<Tracker> = std::cell::RefCell::new(Tracker::default());
}

/// The classes the page lines leave out: they are the page's furniture.
const FURNITURE: &[&str] = &[
    "Label",
    "Panel",
    "GroupBox",
    "TabSheet",
    "Card",
    "Page",
    "ToolButton",
    "MenuItem",
    "Splitter",
];

/// Fills each page's "Classes" line with the classes made on it.
fn finish_pages(app: &mut App) {
    let (labels, made) = TRACK.with(|t| {
        let t = t.borrow();
        (t.class_labels.clone(), t.made.clone())
    });
    for (page, label) in labels {
        let mut seen: Vec<&str> = Vec::new();
        for (p, class) in &made {
            if *p == page
                && !seen.contains(&class.as_str())
                && (page == "StandardPage" || !FURNITURE.contains(&class.as_str()))
            {
                seen.push(class);
            }
        }
        let mut line = String::new();
        for c in seen {
            if line.len() + c.len() > 225 {
                line.push_str(", ...");
                break;
            }
            if !line.is_empty() {
                line.push_str(", ");
            }
            line.push_str(c);
        }
        if let Some(l) = app.get_dyn_mut(label) {
            let _ = l.set_path("Caption", text(&line));
        }
    }
}

/// A page (a tab sheet of its category's page control) with its header:
/// its title, a line on what it shows and the classes on it.
fn sheet(
    app: &mut App,
    f: ComponentId,
    _pages: ComponentId,
    name: &str,
    info: &str,
) -> ComponentId {
    let caption = page_by_name(name);
    let pages = TRACK.with(|t| t.borrow().subs[category_of(name)]);
    let p = add(
        app,
        f,
        pages,
        "TabSheet",
        name,
        &[("Caption", text(caption))],
    );
    TRACK.with(|t| t.borrow_mut().page = name.to_string());
    // A long line wraps to a second.
    let info_h = if info.len() > 125 { 30 } else { 15 };
    let header = strip(
        app,
        f,
        p,
        &format!("{name}Header"),
        "alTop",
        HEADER + info_h,
    );
    add(
        app,
        f,
        header,
        "Label",
        &format!("{name}Title"),
        &al(
            "alTop",
            25,
            [M, 10, M, 0],
            &[
                ("Caption", text(caption)),
                ("ShowAccelChar", Value::Bool(false)),
                ("Font.Size", int(14)),
                ("Font.Style", Value::Set(vec!["fsBold".into()])),
                ("Font.Color", Value::Color(Color::ACCENT)),
            ],
        ),
    );
    add(
        app,
        f,
        header,
        "Label",
        &format!("{name}Info"),
        &al(
            "alTop",
            info_h,
            [M, 4, M, 0],
            &[
                ("Caption", text(info)),
                ("WordWrap", yes()),
                ("Font.Color", Value::Color(Color::GRAY_TEXT)),
            ],
        ),
    );
    let classes = add(
        app,
        f,
        header,
        "Label",
        &format!("{name}Classes"),
        &al(
            "alTop",
            28,
            [M, 4, M, 0],
            &[
                ("Caption", text("")),
                ("WordWrap", yes()),
                ("ShowAccelChar", Value::Bool(false)),
                ("Font.Size", int(8)),
                ("Font.Color", Value::Color(Color::GRAY_TEXT)),
            ],
        ),
    );
    TRACK.with(|t| {
        t.borrow_mut()
            .class_labels
            .push((name.to_string(), classes))
    });
    p
}

/// The height of a page's header without its line of text: title, the line
/// of text (15 or 30), classes.
const HEADER: i64 = 10 + 25 + 4 + 4 + 28 + 4;

/// Makes the gallery project in `dir`: the path of its form.
pub fn gallery_sample(dir: &Path) -> std::io::Result<PathBuf> {
    let mut app = App::headless();
    let root = app.create_form::<ccl::forms::Form>().id();
    if let Some(f) = app.get_mut::<ccl::forms::Form>(root) {
        f.form.ctl.base.set_name("GalleryForm");
        f.form.set_caption("CCL Component Gallery");
        f.form.ctl.set_bounds(60, 40, 1180, 860);
        f.form.set_position(ccl::types::Position::ScreenCenter);
    }
    set(&mut app, root, "Constraints.MinWidth", int(960));
    set(&mut app, root, "Constraints.MinHeight", int(700));
    set(&mut app, root, "OnCreate", event("FormCreate"));
    TRACK.with(|t| *t.borrow_mut() = Tracker::default());
    let unit = build(&mut app, root)?;
    let rfm = write_project(dir, &[unit])?;
    // The file action bar names its alignment (alTop, which is the tool bar's own): after its Height line.
    let text = std::fs::read_to_string(&rfm)?;
    if let Some(pos) = text.find("object FileActionBar: ToolBar\n")
        && let Some(h) = text[pos..].find("Height = ").map(|n| pos + n)
    {
        let line_start = text[..h].rfind('\n').map_or(0, |n| n + 1);
        let line_end = text[h..].find('\n').map_or(text.len(), |n| h + n + 1);
        let indent = &text[line_start..h];
        let mut out = text.clone();
        out.insert_str(line_end, &format!("{indent}Align = alTop\n"));
        std::fs::write(&rfm, out)?;
    }
    with_style_support(dir)?;
    // The video the media page plays.
    std::fs::create_dir_all(dir.join("media"))?;
    std::fs::write(dir.join("media").join("clip.mp4"), CLIP)?;
    Ok(rfm)
}

/// The time the date and time pickers show (they would show the time of the run, and the sample would differ at
/// every generation).
const PICKER_TIME: &str = "14:22:46";

/// A few seconds of video for the media page's player.
const CLIP: &[u8] = include_bytes!("../../../../samples/gallery/media/clip.mp4");

/// `--style NAME` (or `CCL_STYLE=NAME`) for the program: the bundled styles
/// are registered and the named one set before the form opens.  The theme
/// switcher page needs the styles anyway.
const STYLE_ARGS: &str = r#"    // `--style NAME` or `CCL_STYLE=NAME`: a bundled style (`Windows11 Dark`,
    // `Adwaita Light`...), `System` (the desktop's light/dark) or `Native`.
    let style = std::env::args().skip_while(|a| a != "--style").nth(1).or_else(|| std::env::var("CCL_STYLE").ok());
    if let Some(name) = style {
        ccl::styles::bundled::register_all();
        if !app.set_style(&name) {
            eprintln!("unknown style {name}; the styles are {:?}", app.style_names());
        }
    }
"#;

/// Gives the project in `dir` the bundled styles (feature `styles-bundled`)
/// and the `--style` argument.
fn with_style_support(dir: &Path) -> std::io::Result<()> {
    let manifest_path = dir.join("Cargo.toml");
    let manifest = std::fs::read_to_string(&manifest_path)?;
    if let Ok(mut doc) = manifest.parse::<toml_edit::DocumentMut>()
        && let Some(features) = doc
            .get_mut("dependencies")
            .and_then(|d| d.get_mut("ccl"))
            .and_then(|r| r.get_mut("features"))
            .and_then(|f| f.as_array_mut())
        && !features
            .iter()
            .any(|f| f.as_str() == Some("styles-bundled"))
    {
        features.push("styles-bundled");
        std::fs::write(&manifest_path, doc.to_string())?;
    }
    let main_path = dir.join("src").join("main.rs");
    let main = std::fs::read_to_string(&main_path)?;
    if !main.contains("--style") {
        let mut out = String::new();
        for line in main.lines() {
            out.push_str(line);
            out.push('\n');
            if line.trim_start().starts_with("let mut app") && line.contains("App::") {
                out.push_str(STYLE_ARGS);
            }
        }
        std::fs::write(&main_path, out)?;
    }
    Ok(())
}

/// A menu item with a bundled icon (`''`: none) and a handler.
fn menu_item(
    app: &mut App,
    f: ComponentId,
    parent: ComponentId,
    name: &str,
    caption: &str,
    icon: &str,
    handler: &str,
) -> ComponentId {
    let i = app.create_menu_item(Some(f), parent, caption).id();
    app.get_dyn_mut(i).unwrap().base_mut().set_name(name);
    if !icon.is_empty() {
        set(app, i, "IconName", text(icon));
    }
    if !handler.is_empty() {
        set(app, i, "OnClick", event(handler));
    }
    i
}

fn build(app: &mut App, f: ComponentId) -> std::io::Result<UnitFiles> {
    // ---- the frame: menus, actions, toolbar, title band, tree, status bar ------
    let images = add(app, f, f, "ImageList", "ImageList1", &[]);
    let menu = add(
        app,
        f,
        f,
        "MainMenu",
        "MainMenu1",
        &[("Images", Value::Ref(Some(images)))],
    );
    let file = menu_item(app, f, menu, "FileMenu", "&File", "", "");
    menu_item(
        app,
        f,
        file,
        "OpenItem",
        "&Open...",
        "folder-open",
        "OpenButtonClick",
    );
    menu_item(
        app,
        f,
        file,
        "SaveItem",
        "&Save as...",
        "save",
        "SaveButtonClick",
    );
    menu_item(app, f, file, "FileSep1", "-", "", "");
    menu_item(
        app,
        f,
        file,
        "PageSetupItem",
        "Page set&up...",
        "file-cog",
        "PageSetupButtonClick",
    );
    menu_item(
        app,
        f,
        file,
        "PreviewItem",
        "Print pre&view...",
        "eye",
        "PreviewButtonClick",
    );
    menu_item(
        app,
        f,
        file,
        "PrintItem",
        "&Print...",
        "printer",
        "PrintButtonClick",
    );
    menu_item(app, f, file, "FileSep2", "-", "", "");
    menu_item(
        app,
        f,
        file,
        "ExitItem",
        "E&xit",
        "log-out",
        "ExitItemClick",
    );
    let edit = menu_item(app, f, menu, "EditMenu", "&Edit", "", "");
    menu_item(
        app,
        f,
        edit,
        "FindItem",
        "&Find...",
        "search",
        "FindButtonClick",
    );
    menu_item(
        app,
        f,
        edit,
        "ReplaceItem",
        "&Replace...",
        "replace",
        "ReplaceButtonClick",
    );
    menu_item(app, f, edit, "EditSep1", "-", "", "");
    menu_item(
        app,
        f,
        edit,
        "FontItem",
        "F&ont...",
        "type",
        "FontButtonClick",
    );
    menu_item(
        app,
        f,
        edit,
        "ColorItem",
        "&Color...",
        "palette",
        "ColorButtonClick",
    );
    let help = menu_item(app, f, menu, "HelpMenu", "&Help", "", "");
    menu_item(
        app,
        f,
        help,
        "AboutItem",
        "&About the gallery...",
        "info",
        "AboutItemClick",
    );
    set(app, f, "Menu", Value::Ref(Some(menu)));

    let actions = add(
        app,
        f,
        f,
        "ActionList",
        "ActionList1",
        &[("Images", Value::Ref(Some(images)))],
    );
    let greet = add(
        app,
        f,
        f,
        "Action",
        "GreetAction",
        &[
            ("Caption", text("&Greet")),
            ("Hint", text("Greets the name in the edit")),
            ("OnExecute", event("GreetActionExecute")),
        ],
    );
    app.with_taken(greet, |app, c| c.set_parent_component(app, Some(actions)));
    let popup = add(app, f, f, "PopupMenu", "PopupMenu1", &[]);
    menu_item(
        app,
        f,
        popup,
        "ClearMemoItem",
        "&Clear the memo",
        "eraser",
        "ClearMemoItemClick",
    );
    menu_item(
        app,
        f,
        popup,
        "ResetMemoItem",
        "&Put the text back",
        "undo-2",
        "ResetMemoItemClick",
    );

    let toolbar = add(
        app,
        f,
        f,
        "ToolBar",
        "ToolBar1",
        &[
            ("ButtonHeight", int(26)),
            ("ShowCaptions", yes()),
            ("List", yes()),
            ("Flat", yes()),
            ("Images", Value::Ref(Some(images))),
            ("ShowHint", yes()),
        ],
    );
    // Bundled icons (sharp at every DPI, light on a dark style).
    let tools: &[(&str, &str, &str, &str, &str)] = &[
        (
            "OpenTool",
            "Open",
            "folder-open",
            "OpenButtonClick",
            "Open a file (an open dialog)",
        ),
        (
            "SaveTool",
            "Save",
            "save",
            "SaveButtonClick",
            "Save a file (a save dialog)",
        ),
        ("ToolSep1", "", "", "", ""),
        (
            "FontTool",
            "Font",
            "type",
            "FontButtonClick",
            "Pick a font (a font dialog)",
        ),
        (
            "ColorTool",
            "Color",
            "palette",
            "ColorButtonClick",
            "Pick a color (a color dialog)",
        ),
        ("ToolSep2", "", "", "", ""),
        (
            "PreviewTool",
            "Preview",
            "eye",
            "PreviewButtonClick",
            "Preview the printed page",
        ),
        (
            "PrintTool",
            "Print",
            "printer",
            "PrintButtonClick",
            "Print a page (a print dialog)",
        ),
        ("ToolSep3", "", "", "", ""),
        (
            "FindTool",
            "Find",
            "search",
            "FindButtonClick",
            "Find text in the dialogs page's memo",
        ),
        (
            "AboutTool",
            "About",
            "info",
            "AboutItemClick",
            "About the gallery",
        ),
    ];
    for (name, caption, icon, handler, hint) in tools {
        if handler.is_empty() {
            add(
                app,
                f,
                toolbar,
                "ToolButton",
                name,
                &[("Style", ident("tbsDivider")), ("Width", int(9))],
            );
        } else {
            add(
                app,
                f,
                toolbar,
                "ToolButton",
                name,
                &[
                    ("Caption", text(caption)),
                    ("IconName", text(icon)),
                    ("Hint", text(hint)),
                    ("OnClick", event(handler)),
                ],
            );
        }
    }

    // The title band.
    let band = add(
        app,
        f,
        f,
        "Panel",
        "TitleBand",
        &[
            ("Align", ident("alTop")),
            ("Height", int(58)),
            ("BevelOuter", ident("bvNone")),
            ("Caption", text("")),
            ("Color", rgb(0, 84, 153)),
        ],
    );
    add(
        app,
        f,
        band,
        "Label",
        "AppTitle",
        &at(
            M,
            8,
            500,
            25,
            &[
                ("Caption", text("CCL Component Gallery")),
                ("Font.Size", int(15)),
                ("Font.Style", Value::Set(vec!["fsBold".into()])),
                ("Font.Color", rgb(255, 255, 255)),
            ],
        ),
    );
    add(
        app,
        f,
        band,
        "Label",
        "AppSubtitle",
        &at(
            M,
            35,
            640,
            15,
            &[
                (
                    "Caption",
                    text(
                        "Every component of the Common Component Library, at work. Pick a tab; the status bar tells what you did.",
                    ),
                ),
                ("Font.Color", rgb(214, 230, 245)),
            ],
        ),
    );
    add(
        app,
        f,
        band,
        "SearchBox",
        "GallerySearch",
        &al(
            "alRight",
            260,
            [0, 15, M, 15],
            &[
                ("TabOrder", int(99)),
                ("TextHint", text("Find a component: Chart, Timer...")),
                ("OnInvokeSearch", event("GallerySearchInvokeSearch")),
            ],
        ),
    );

    add(
        app,
        f,
        f,
        "StatusBar",
        "StatusBar1",
        &[
            ("SimplePanel", Value::Bool(false)),
            (
                "Panels",
                Value::Items(vec![
                    vec![
                        ("Text".into(), text("Basics > Standard")),
                        ("Width".into(), int(300)),
                    ],
                    vec![("Text".into(), text("Welcome to the CCL component gallery."))],
                ]),
            ),
        ],
    );

    // The categories are the tabs; inside each, the pages are the tabs of a
    // second page control, on the left.  The pages fade into each other
    // (not when Windows' animations are off).
    let pages = add(
        app,
        f,
        f,
        "PageControl",
        "Pages",
        &[
            ("Align", ident("alClient")),
            ("MultiLine", yes()),
            ("TabHeight", int(28)),
            ("HotTrack", yes()),
            ("Transition", ident("ttFade")),
            ("TransitionDuration", int(150)),
            ("OnChange", event("PagesChange")),
        ],
    );
    for (i, (category, pages_of)) in NAV.iter().enumerate() {
        let tab = add(
            app,
            f,
            pages,
            "TabSheet",
            &format!("CategoryTab{i}"),
            &[("Caption", text(category))],
        );
        let many = pages_of.len() > 1;
        let mut props = vec![
            ("Align", ident("alClient")),
            ("ShowTabs", Value::Bool(many)),
            ("TabPosition", ident("tpLeft")),
            ("TabWidth", int(176)),
            ("TabHeight", int(30)),
            ("Transition", ident("ttFade")),
            ("TransitionDuration", int(150)),
            ("OnChange", event("SubPagesChange")),
        ];
        if !many {
            props.retain(|p| p.0 != "TabPosition" && p.0 != "TabWidth");
        }
        let sub = add(app, f, tab, "PageControl", &format!("SubPages{i}"), &props);
        TRACK.with(|t| t.borrow_mut().subs.push(sub));
    }

    standard_page(app, f, pages, popup, greet);
    buttons_page(app, f, pages);
    modern_page(app, f, pages);
    material_page(app, f, pages);
    editors_page(app, f, pages, images);
    lists_page(app, f, pages, images);
    grids_page(app, f, pages);
    common_page(app, f, pages);
    layout_page(app, f, pages);
    containers_page(app, f, pages);
    navigation_page(app, f, pages);
    command_page(app, f, pages);
    text_page(app, f, pages);
    markdown_page(app, f, pages);
    rendered_page(app, f, pages);
    data_page(app, f, pages);
    sql_page(app, f, pages);
    bindings_page(app, f, pages);
    chart_page(app, f, pages);
    dashboard_page(app, f, pages);
    dialogs_page(app, f, pages);
    actions_page(app, f, pages);
    system_page(app, f, pages);
    validation_page(app, f, pages);
    graphics_page(app, f, pages, images);
    media_page(app, f, pages);
    web_page(app, f, pages);
    theme_page(app, f, pages);
    look_page(app, f, pages);
    access_page(app, f, pages);
    packages_page(app, f, pages);
    finish_pages(app);

    super::place_non_visual(app, f);
    let bodies = bodies();
    let refs: Vec<(&str, &str)> = bodies.iter().map(|(n, b)| (*n, b.as_str())).collect();
    let mut unit = unit_files(
        app,
        f,
        "gallery_form",
        "use ccl::graphics::Canvas;\nuse ccl::reflect::Value;\n",
        &refs,
        true,
    )?;
    unit.code.push_str(&helpers());
    Ok(unit)
}

// ---- the pages -----------------------------------------------------------------

fn standard_page(
    app: &mut App,
    f: ComponentId,
    pages: ComponentId,
    popup: ComponentId,
    greet: ComponentId,
) {
    let p = sheet(
        app,
        f,
        pages,
        "StandardPage",
        "The everyday controls: labels, edits, buttons, choices and lists. The menu bar is a MainMenu, the memo's right-click menu a PopupMenu.",
    );
    let w = W2 - INNER;
    let half = (w - 8) / 2;
    let left = strip(app, f, p, "StandardLeft", "alLeft", COL2);
    let right = strip(app, f, p, "StandardRight", "alClient", 0);
    // Choices (at the bottom of the left column).
    let g = group(
        app,
        f,
        left,
        "ChoiceGroup",
        "Choices",
        "alBottom",
        gh(GY + 66 + 104),
        NEXT,
    );
    add(
        app,
        f,
        g,
        "ToggleBox",
        "ToggleBox1",
        &at(
            GX,
            GY,
            120,
            BH,
            &[
                ("Caption", text("&Toggle me")),
                ("OnClick", event("ToggleBox1Click")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "CheckBox",
        "CheckBox1",
        &at(
            146,
            GY + 3,
            250,
            19,
            &[
                ("Caption", text("&Check box: wrap the memo's lines")),
                ("Checked", yes()),
                ("OnClick", event("CheckBox1Click")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "RadioButton",
        "RadioButton1",
        &at(
            GX,
            GY + 36,
            120,
            19,
            &[
                ("Caption", text("Radio &one")),
                ("Checked", yes()),
                ("OnClick", event("RadioButtonClick")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "RadioButton",
        "RadioButton2",
        &at(
            146,
            GY + 36,
            120,
            19,
            &[
                ("Caption", text("Radio t&wo")),
                ("OnClick", event("RadioButtonClick")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "RadioGroup",
        "RadioGroup1",
        &at(
            GX,
            GY + 66,
            half,
            104,
            &[
                ("Caption", text("Radio group")),
                ("Items", lines(&["Red", "Green", "Blue"])),
                ("ItemIndex", int(2)),
                ("OnSelectionChanged", event("RadioGroup1SelectionChanged")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "CheckGroup",
        "CheckGroup1",
        &at(
            GX + half + 8,
            GY + 66,
            half,
            104,
            &[
                ("Caption", text("Check group")),
                ("Items", lines(&["Bold", "Italic", "Underline"])),
                ("OnItemClick", event("CheckGroup1ItemClick")),
            ],
        ),
    );
    // Text: a row with the name, then the memo.
    let g = group(
        app,
        f,
        left,
        "TextGroup",
        "Text and an action",
        "alClient",
        0,
        NEXT,
    );
    let row = strip(app, f, g, "NameRow", "alTop", EH + 2);
    set(app, row, "BorderSpacing.Left", int(8));
    set(app, row, "BorderSpacing.Top", int(GY));
    set(app, row, "BorderSpacing.Right", int(8));
    label(app, f, row, "NameLabel", "&Name:", 0, 5, 70);
    add(
        app,
        f,
        row,
        "Button",
        "GreetButton",
        &al(
            "alRight",
            96,
            [0; 4],
            &[("Action", Value::Ref(Some(greet)))],
        ),
    );
    add(
        app,
        f,
        row,
        "Edit",
        "NameEdit",
        &al(
            "alClient",
            0,
            [78, 1, 8, 1],
            &[
                ("Text", text("Ada")),
                ("TextHint", text("Your name")),
                ("OnChange", event("NameEditChange")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "Memo",
        "Memo1",
        &al(
            "alClient",
            0,
            [8, 8, 8, 8],
            &[
                ("Lines", lines(MEMO_TEXT)),
                ("ScrollBars", ident("ssVertical")),
                ("WordWrap", yes()),
                ("PopupMenu", Value::Ref(Some(popup))),
            ],
        ),
    );
    // Panels (at the bottom of the right column).
    let g = group(
        app,
        f,
        right,
        "PanelGroup",
        "Panels",
        "alBottom",
        gh(GY + 64),
        LAST,
    );
    add(
        app,
        f,
        g,
        "Panel",
        "Panel1",
        &al(
            "alLeft",
            half,
            [8, GY, 0, 8],
            &[
                ("Caption", text("A raised panel")),
                ("BevelOuter", ident("bvRaised")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "Panel",
        "Panel2",
        &al(
            "alClient",
            0,
            [8, GY, 8, 8],
            &[
                ("Caption", text("A lowered panel")),
                ("BevelOuter", ident("bvLowered")),
                ("Color", Value::Color(Color::WINDOW)),
            ],
        ),
    );
    // Lists: the list box fills the group; the combo box and the scroll bar
    // sit at its right.
    let g = group(app, f, right, "ListGroup", "Lists", "alClient", 0, LAST);
    let side = strip(app, f, g, "ListSide", "alRight", half);
    set(app, side, "BorderSpacing.Top", int(GY));
    set(app, side, "BorderSpacing.Right", int(8));
    label(app, f, side, "ComboLabel", "Co&mbo box:", 0, 0, half);
    add(
        app,
        f,
        side,
        "ComboBox",
        "ComboBox1",
        &at(
            0,
            20,
            half,
            EH,
            &[
                ("Items", lines(&["Small", "Medium", "Large"])),
                ("ItemIndex", int(1)),
                ("Style", ident("csDropDownList")),
                ("OnSelect", event("ComboBox1Select")),
            ],
        ),
    );
    label(
        app,
        f,
        side,
        "ScrollLabel",
        "Scroll bar: 30",
        0,
        20 + EH + 12,
        half,
    );
    add(
        app,
        f,
        side,
        "ScrollBar",
        "ScrollBar1",
        &at(
            0,
            20 + EH + 32,
            half,
            17,
            &[
                ("Max", int(100)),
                ("Position", int(30)),
                ("OnChange", event("ScrollBar1Change")),
            ],
        ),
    );
    let list_side = strip(app, f, g, "ListMain", "alClient", 0);
    add(
        app,
        f,
        list_side,
        "Label",
        "ListLabel",
        &al("alTop", 15, TOPROW, &[("Caption", text("&List box:"))]),
    );
    add(
        app,
        f,
        list_side,
        "ListBox",
        "ListBox1",
        &al(
            "alClient",
            0,
            [8, 5, 8, 8],
            &[
                (
                    "Items",
                    lines(&[
                        "Delphi",
                        "Lazarus",
                        "Visual Basic",
                        "WinForms",
                        "WPF",
                        "CCL",
                    ]),
                ),
                ("ItemIndex", int(5)),
                ("OnClick", event("ListBox1Click")),
            ],
        ),
    );
}

const MEMO_TEXT: &[&str] = &[
    "A memo holds several lines of plain text.",
    "Right-click it for its popup menu. The check box below turns word wrapping on and off: a long line like this one then wraps at the edge of the memo, or runs on past it.",
];

fn buttons_page(app: &mut App, f: ComponentId, pages: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "ButtonsPage",
        "Buttons with glyphs and colors, a switch, labels with links and markup, and edits that know their content.",
    );
    let w = W2 - INNER;
    let half = (w - 8) / 2;
    let left = strip(app, f, p, "ButtonsLeft", "alLeft", COL2);
    let right = strip(app, f, p, "ButtonsRight", "alClient", 0);
    // Buttons.
    let g = group(
        app,
        f,
        left,
        "ButtonGroupBox",
        "Buttons",
        "alTop",
        gh(GY + 32 + 8 + 28),
        NEXT,
    );
    add(
        app,
        f,
        g,
        "BitBtn",
        "BitBtn1",
        &at(
            GX,
            GY,
            96,
            32,
            &[("Kind", ident("bkOK")), ("OnClick", event("BitBtn1Click"))],
        ),
    );
    add(
        app,
        f,
        g,
        "BitBtn",
        "BitBtn2",
        &at(
            GX + 104,
            GY,
            96,
            32,
            &[
                ("Kind", ident("bkCancel")),
                ("OnClick", event("BitBtn2Click")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "SpeedButton",
        "SpeedButton1",
        &at(
            GX + 208,
            GY,
            w - 208,
            32,
            &[
                ("Caption", text("A flat speed button")),
                ("Flat", yes()),
                ("OnClick", event("SpeedButton1Click")),
            ],
        ),
    );
    label(
        app,
        f,
        g,
        "ColorButtonLabel",
        "Color button:",
        GX,
        GY + 40 + 7,
        112,
    );
    add(
        app,
        f,
        g,
        "ColorButton",
        "ColorButton1",
        &at(
            GX + 120,
            GY + 40,
            150,
            28,
            &[
                ("Caption", text("Color")),
                ("ButtonColor", rgb(0, 120, 215)),
                ("DropDownPalette", yes()),
                ("OnColorChanged", event("ColorButton1ColorChanged")),
            ],
        ),
    );
    // Edits that know their content.
    let g = group(
        app,
        f,
        left,
        "SpecialEditGroup",
        "Edits that know their content",
        "alTop",
        gh(GY + 20 + EH + 12 + 20 + EH),
        NEXT,
    );
    add(
        app,
        f,
        g,
        "LabeledEdit",
        "LabeledEdit1",
        &at(
            GX,
            GY + 20,
            half,
            EH,
            &[
                ("EditLabel.Caption", text("Labeled edit (its own label):")),
                ("Text", text("Ada Lovelace")),
            ],
        ),
    );
    label(
        app,
        f,
        g,
        "PhoneLabel",
        "Mask edit (a phone number):",
        GX + half + 8,
        GY,
        half + 32,
    );
    add(
        app,
        f,
        g,
        "MaskEdit",
        "PhoneEdit",
        &at(
            GX + half + 8,
            GY + 20,
            half,
            EH,
            &[
                ("EditMask", text("(000) 000-0000;0;_")),
                ("OnChange", event("PhoneEditChange")),
            ],
        ),
    );
    let y2 = GY + 20 + EH + 12;
    label(
        app,
        f,
        g,
        "NumberLabel",
        "Number box (0 to 100):",
        GX,
        y2,
        half,
    );
    add(
        app,
        f,
        g,
        "NumberBox",
        "NumberBox1",
        &at(
            GX,
            y2 + 20,
            half,
            EH,
            &[
                ("Mode", ident("nbmFloat")),
                ("Value", Value::Float(12.5)),
                ("MaxValue", Value::Float(100.0)),
                ("OnChangeValue", event("NumberBox1ChangeValue")),
            ],
        ),
    );
    label(
        app,
        f,
        g,
        "SearchLabel",
        "Search box (press Enter):",
        GX + half + 8,
        y2,
        half + 16,
    );
    add(
        app,
        f,
        g,
        "SearchBox",
        "SearchBox1",
        &at(
            GX + half + 8,
            y2 + 20,
            half,
            EH,
            &[("OnInvokeSearch", event("SearchBox1InvokeSearch"))],
        ),
    );
    // Labels.
    let g = group(
        app,
        f,
        right,
        "LabelGroup",
        "Labels",
        "alTop",
        gh(GY + 23 + 8 + 17 + 8 + 36 + 8 + 30 + 18),
        LAST,
    );
    add(
        app,
        f,
        g,
        "StaticText",
        "StaticText1",
        &al(
            "alTop",
            23,
            TOPROW,
            &[
                ("Caption", text("Static text: a label with a border")),
                ("BorderStyle", ident("sbsSunken")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "LinkLabel",
        "LinkLabel1",
        &al(
            "alTop",
            17,
            [8, 8, 8, 0],
            &[
                (
                    "Caption",
                    text(
                        "A link label: <a href=\"https://www.lazarus-ide.org\">Lazarus</a> and <a href=\"delphi\">Delphi</a>",
                    ),
                ),
                ("OnLinkClick", event("LinkLabel1LinkClick")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "MarkupLabel",
        "MarkupLabel1",
        &al(
            "alTop",
            36,
            [8, 8, 8, 0],
            &[
                (
                    "Caption",
                    text(
                        "A <b>markup</b> label: <i>italic</i>, <font color=\"clRed\">red</font> and <u>underlined</u> runs, wrapped at the edge.",
                    ),
                ),
                ("WordWrap", yes()),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "Label",
        "BigLabel",
        &al(
            "alTop",
            30,
            [8, 8, 8, 0],
            &[
                ("Caption", text("Labels take any font")),
                ("Font.Size", int(16)),
                ("Font.Style", Value::Set(vec!["fsItalic".into()])),
                ("Font.Color", rgb(0, 120, 215)),
            ],
        ),
    );
    // Button kinds: the glyph and caption of a kind, and what it answers.
    let g = group(
        app,
        f,
        left,
        "KindGroup",
        "Button kinds (BitBtn.Kind)",
        "alClient",
        0,
        NEXT,
    );
    let kw = (w - 16) / 3;
    for (i, kind) in ["bkYes", "bkNo", "bkHelp", "bkClose", "bkRetry", "bkIgnore"]
        .iter()
        .enumerate()
    {
        let (x, y) = (GX + (i as i64 % 3) * (kw + 8), GY + (i as i64 / 3) * 38);
        add(
            app,
            f,
            g,
            "BitBtn",
            &format!("KindBtn{}", i + 1),
            &at(
                x,
                y,
                kw,
                30,
                &[("Kind", ident(kind)), ("OnClick", event("KindBtnClick"))],
            ),
        );
    }
    // Switch and activity indicator.
    let g = group(
        app,
        f,
        right,
        "SwitchGroup",
        "Switch and activity indicator",
        "alTop",
        gh(GY + 32),
        LAST,
    );
    add(
        app,
        f,
        g,
        "ToggleSwitch",
        "ToggleSwitch1",
        &at(
            GX,
            GY + 5,
            110,
            22,
            &[("OnChange", event("ToggleSwitch1Change"))],
        ),
    );
    add(
        app,
        f,
        g,
        "ActivityIndicator",
        "ActivityIndicator1",
        &at(GX + 118, GY, 32, 32, &[]),
    );
    label(
        app,
        f,
        g,
        "SwitchLabel",
        "Turn the switch on to start the indicator.",
        GX + 158,
        GY + 9,
        w - 158,
    );
    // States.
    let g = group(
        app,
        f,
        right,
        "StateGroup",
        "Default, disabled and three-state",
        "alClient",
        0,
        LAST,
    );
    add(
        app,
        f,
        g,
        "Button",
        "DefaultButton",
        &at(
            GX,
            GY,
            130,
            BH,
            &[
                ("Caption", text("A &default button")),
                ("Default", yes()),
                ("Hint", text("The default button answers Enter")),
                ("ShowHint", yes()),
                ("OnClick", event("StateControlClick")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "Button",
        "DisabledButton",
        &at(
            GX + 138,
            GY,
            130,
            BH,
            &[
                ("Caption", text("A disabled button")),
                ("Enabled", Value::Bool(false)),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "CheckBox",
        "TriStateCheck",
        &at(
            GX,
            GY + 36,
            w,
            19,
            &[
                ("Caption", text("A three-state check box: click it")),
                ("AllowGrayed", yes()),
                ("State", ident("cbGrayed")),
                ("OnClick", event("StateControlClick")),
            ],
        ),
    );
}

fn editors_page(app: &mut App, f: ComponentId, pages: ComponentId, images: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "EditorsPage",
        "Edits with a button or a drop-down that help to enter numbers, dates, times, files, keys and choices.",
    );
    let lw = 104;
    let cx = GX + lw + 8;
    let cw = W2 - INNER - lw - 8;
    let rows = gh(GY + 6 * ROW + EH);
    let row = strip(app, f, p, "EditorsRow", "alTop", rows + M);
    let g = group(
        app,
        f,
        row,
        "NumberGroup",
        "Numbers, dates and times",
        "alLeft",
        COL2,
        NEXT,
    );
    set(app, g, "Width", int(W2));
    let fields: &[(&str, &str, &str)] = &[
        ("SpinLabel", "Spin edit:", "SpinEdit"),
        ("FloatSpinLabel", "Float spin edit:", "FloatSpinEdit"),
        ("CalcEditLabel", "Calc edit:", "CalcEdit"),
        ("DateEditLabel", "Date edit:", "DateEdit"),
        ("TimeEditLabel", "Time edit:", "TimeEdit"),
        ("ValidateEditLabel", "Validate edit:", "ValidateEdit"),
        ("DomainUpDownLabel", "Domain up-down:", "DomainUpDown"),
    ];
    let numbers: [Vec<(&'static str, Value)>; 7] = [
        vec![
            ("MinValue", int(0)),
            ("MaxValue", int(100)),
            ("Value", int(7)),
        ],
        vec![
            ("Increment", Value::Float(0.25)),
            ("Value", Value::Float(2.5)),
            ("DecimalPlaces", int(2)),
        ],
        vec![
            ("Value", Value::Float(42.0)),
            ("OnAcceptValue", event("CalcEdit1AcceptValue")),
        ],
        vec![
            ("DefaultToday", yes()),
            ("OnAcceptDate", event("DateEdit1AcceptDate")),
        ],
        vec![("Time", text("09:30"))],
        vec![
            ("DisplayFormat", ident("dfInteger")),
            ("Text", text("1234")),
            ("TextHint", text("Digits only")),
        ],
        vec![
            ("Items", lines(&["Low", "Medium", "High"])),
            ("SelectedIndex", int(1)),
            ("Wrap", yes()),
            (
                "OnSelectedItemChanged",
                event("DomainUpDown1SelectedItemChanged"),
            ),
        ],
    ];
    // The labels are as wide as their text needs; the edits line up in one column.
    let number_label_widths = [lw, 136, lw, lw, lw, 120, 128];
    for (i, ((lname, caption, class), props)) in fields.iter().zip(numbers).enumerate() {
        let y = GY + i as i64 * ROW;
        label(app, f, g, lname, caption, GX, y + 4, number_label_widths[i]);
        add(
            app,
            f,
            g,
            class,
            &format!("{class}1"),
            &at(154, y, 160, EH, &props),
        );
    }
    let g = group(
        app,
        f,
        row,
        "ChoiceEditGroup",
        "Files, keys and choices",
        "alClient",
        0,
        LAST,
    );
    let items_ex = Value::Items(
        [
            ("Open", IMG_OPEN),
            ("Save", IMG_SAVE),
            ("Font", IMG_FONT),
            ("Color", IMG_COLOR),
            ("Print", IMG_PRINT),
            ("Find", IMG_FIND),
        ]
        .iter()
        .map(|(c, i)| {
            vec![
                ("Caption".to_string(), text(c)),
                ("ImageIndex".to_string(), int(*i)),
            ]
        })
        .collect(),
    );
    // (label name, caption, class, properties) of each row.
    type Choice = (
        &'static str,
        &'static str,
        &'static str,
        Vec<(&'static str, Value)>,
    );
    let choices: Vec<Choice> = vec![
        (
            "EditButtonLabel",
            "Edit button:",
            "EditButton",
            vec![
                ("Text", text("Click the button")),
                ("OnButtonClick", event("EditButton1ButtonClick")),
            ],
        ),
        (
            "FileNameLabel",
            "File name edit:",
            "FileNameEdit",
            vec![("TextHint", text("Pick a file"))],
        ),
        (
            "DirectoryLabel",
            "Directory edit:",
            "DirectoryEdit",
            vec![("TextHint", text("Pick a folder"))],
        ),
        ("HotKeyLabel", "Hot key:", "HotKey", vec![]),
        (
            "ComboExLabel",
            "Combo box ex:",
            "ComboBoxEx",
            vec![
                ("Images", Value::Ref(Some(images))),
                ("ItemsEx", items_ex),
                ("ItemIndex", int(0)),
            ],
        ),
        (
            "CheckComboLabel",
            "Check combo box:",
            "CheckComboBox",
            vec![
                (
                    "Items",
                    lines(&["Bold", "Italic", "Underline", "Strike out"]),
                ),
                ("OnItemChange", event("CheckComboBox1ItemChange")),
            ],
        ),
    ];
    // (Label width, edit column) of each row.
    let choice_columns = [
        (lw, cx),
        (128, 146),
        (128, 146),
        (lw, cx),
        (112, 130),
        (136, 154),
    ];
    for (i, (lname, caption, class, props)) in choices.into_iter().enumerate() {
        let y = GY + i as i64 * ROW;
        let (label_width, edit_left) = choice_columns[i];
        label(app, f, g, lname, caption, GX, y + 4, label_width);
        add(
            app,
            f,
            g,
            class,
            &format!("{class}1"),
            &at(edit_left, y, cw, EH, &props),
        );
    }
    // How to use them.
    let g = group(
        app,
        f,
        p,
        "EditorNotes",
        "How to use them",
        "alClient",
        0,
        LAST,
    );
    add(
        app,
        f,
        g,
        "Label",
        "EditorNotesLabel",
        &al(
            "alClient",
            0,
            FILL,
            &[
                (
                    "Caption",
                    text(
                        "The spin edits step with their arrows, the mouse wheel or the arrow keys. The calc edit opens a calculator, the date edit a calendar, the time edit a list of times; the validate edit takes digits only, and the domain up-down steps through a list of words. The file name and directory edits open their dialogs. A hot key edit records the keys you press, the combo box ex shows glyphs, and the check combo box checks several items at once.",
                    ),
                ),
                ("WordWrap", yes()),
            ],
        ),
    );
}

fn lists_page(app: &mut App, f: ComponentId, pages: ComponentId, images: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "ListsPage",
        "Lists that check, show colors and glyphs, and lists you filter by typing in the edit above them.",
    );
    let row = strip(app, f, p, "ListsTopRow", "alTop", gh(GY + 150) + M);
    let g = group(
        app,
        f,
        row,
        "CheckListGroup",
        "Check list box",
        "alLeft",
        COL3,
        NEXT,
    );
    set(app, g, "Width", int(W3));
    add(
        app,
        f,
        g,
        "CheckListBox",
        "CheckListBox1",
        &al(
            "alClient",
            0,
            FILL,
            &[
                (
                    "Items",
                    lines(&["Milk", "Bread", "Eggs", "Coffee", "Apples", "Cheese"]),
                ),
                ("OnClickCheck", event("CheckListBox1ClickCheck")),
            ],
        ),
    );
    let g = group(
        app,
        f,
        row,
        "ColorListGroup",
        "Color box and color list",
        "alLeft",
        COL3,
        NEXT,
    );
    set(app, g, "Width", int(W3));
    add(
        app,
        f,
        g,
        "ColorBox",
        "ColorBox1",
        &al(
            "alTop",
            EH,
            TOPROW,
            &[
                ("Selected", Value::Color(Color::Rgb(255, 255, 0))),
                ("OnChange", event("ColorBox1Change")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "Shape",
        "ColorPreview",
        &al(
            "alRight",
            48,
            [0, 8, 8, 8],
            &[
                ("Shape", ident("stRoundRect")),
                ("BrushColor", Value::Color(Color::Rgb(255, 255, 0))),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "ColorListBox",
        "ColorListBox1",
        &al(
            "alClient",
            0,
            FILL,
            &[("OnChange", event("ColorListBox1Change"))],
        ),
    );
    let g = group(
        app,
        f,
        row,
        "ImageListGroup",
        "Image list box",
        "alClient",
        0,
        LAST,
    );
    let items = Value::Items(
        [
            ("Open a file", IMG_OPEN),
            ("Save it", IMG_SAVE),
            ("Pick a font", IMG_FONT),
            ("Pick a color", IMG_COLOR),
            ("Print", IMG_PRINT),
            ("Find text", IMG_FIND),
        ]
        .iter()
        .map(|(c, i)| {
            vec![
                ("Caption".to_string(), text(c)),
                ("ImageIndex".to_string(), int(*i)),
            ]
        })
        .collect(),
    );
    add(
        app,
        f,
        g,
        "ImageListBox",
        "ImageListBox1",
        &al(
            "alClient",
            0,
            FILL,
            &[
                ("Images", Value::Ref(Some(images))),
                ("Items", items),
                ("ItemIndex", int(0)),
            ],
        ),
    );
    // Filtered lists.
    let row = strip(app, f, p, "ListsBottomRow", "alClient", 0);
    let g = group(
        app,
        f,
        row,
        "FilterListGroup",
        "Filter a list box",
        "alLeft",
        COL3,
        NEXT,
    );
    set(app, g, "Width", int(W3));
    let filter = add(
        app,
        f,
        g,
        "ListFilterEdit",
        "ListFilterEdit1",
        &al(
            "alTop",
            EH,
            TOPROW,
            &[("TextHint", text("Type to filter the names"))],
        ),
    );
    let list = add(
        app,
        f,
        g,
        "ListBox",
        "FilteredList",
        &al(
            "alClient",
            0,
            FILL,
            &[(
                "Items",
                lines(&[
                    "Ada", "Alan", "Anders", "Barbara", "Dennis", "Edsger", "Grace", "Ken",
                    "Linus", "Niklaus",
                ]),
            )],
        ),
    );
    set(app, filter, "FilteredListbox", Value::Ref(Some(list)));
    let g = group(
        app,
        f,
        row,
        "FilterViewGroup",
        "Filter a list view",
        "alLeft",
        COL3,
        NEXT,
    );
    set(app, g, "Width", int(W3));
    let filter = add(
        app,
        f,
        g,
        "ListViewFilterEdit",
        "ListViewFilterEdit1",
        &al(
            "alTop",
            EH,
            TOPROW,
            &[("TextHint", text("Type to filter the languages"))],
        ),
    );
    let lv = add(
        app,
        f,
        g,
        "ListView",
        "FilteredListView",
        &al(
            "alClient",
            0,
            FILL,
            &[
                ("ViewStyle", ident("vsReport")),
                ("RowSelect", yes()),
                (
                    "Columns",
                    Value::Items(vec![
                        vec![
                            ("Caption".into(), text("Language")),
                            ("Width".into(), int(130)),
                        ],
                        vec![("Caption".into(), text("Since")), ("Width".into(), int(70))],
                    ]),
                ),
                (
                    "Items",
                    lines(&[
                        "Pascal\t1970",
                        "C\t1972",
                        "Python\t1991",
                        "Delphi\t1995",
                        "Nim\t2008",
                        "Rust\t2015",
                        "Zig\t2016",
                    ]),
                ),
            ],
        ),
    );
    set(app, filter, "FilteredListview", Value::Ref(Some(lv)));
    let g = group(
        app,
        f,
        row,
        "FilterTreeGroup",
        "Filter a tree view",
        "alClient",
        0,
        LAST,
    );
    let filter = add(
        app,
        f,
        g,
        "TreeFilterEdit",
        "TreeFilterEdit1",
        &al(
            "alTop",
            EH,
            TOPROW,
            &[("TextHint", text("Type to filter the tree"))],
        ),
    );
    let tv = add(
        app,
        f,
        g,
        "TreeView",
        "FilteredTree",
        &al(
            "alClient",
            0,
            FILL,
            &[(
                "Items",
                lines(&[
                    "Fruit\u{1}Expanded",
                    "\tApple",
                    "\tPear",
                    "\tCherry",
                    "Vegetables\u{1}Expanded",
                    "\tCarrot",
                    "\tLeek",
                    "\tPea",
                ]),
            )],
        ),
    );
    set(app, filter, "FilteredTreeview", Value::Ref(Some(tv)));
}

fn grids_page(app: &mut App, f: ComponentId, pages: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "GridsPage",
        "Grids of text you can edit, of names and values, and of cells your code paints.",
    );
    let row = strip(app, f, p, "GridsTopRow", "alTop", gh(GY + 176) + M);
    let g = group(
        app,
        f,
        row,
        "StringGridGroup",
        "String grid (edit the cells)",
        "alLeft",
        M + 520,
        NEXT,
    );
    set(app, g, "Width", int(520));
    add(
        app,
        f,
        g,
        "StringGrid",
        "StringGrid1",
        &al(
            "alClient",
            0,
            FILL,
            &[
                ("ColCount", int(6)),
                ("RowCount", int(6)),
                ("DefaultColWidth", int(78)),
                (
                    "Options",
                    Value::Set(vec![
                        "goFixedVertLine".into(),
                        "goFixedHorzLine".into(),
                        "goVertLine".into(),
                        "goHorzLine".into(),
                        "goEditing".into(),
                    ]),
                ),
            ],
        ),
    );
    let g = group(
        app,
        f,
        row,
        "ValueListGroup",
        "Value list editor",
        "alClient",
        0,
        LAST,
    );
    add(
        app,
        f,
        g,
        "ValueListEditor",
        "ValueListEditor1",
        &al(
            "alClient",
            0,
            FILL,
            &[(
                "Strings",
                lines(&[
                    "Name=Ada Lovelace",
                    "Born=1815",
                    "Known for=The first program",
                    "Worked with=Charles Babbage",
                    "Machine=Analytical Engine",
                ]),
            )],
        ),
    );
    let g = group(
        app,
        f,
        p,
        "GridExtrasGroup",
        "String grid extras (click a title to sort; prices are formatted, sites are links)",
        "alTop",
        gh(GY + 112),
        LAST,
    );
    let column = |title: &str, width: i64, style: &str| {
        vec![
            ("Title".to_string(), text(title)),
            ("Width".to_string(), int(width)),
            ("Style".to_string(), ident(style)),
        ]
    };
    let mut done = column("Done", 140, "csProgress");
    done.push(("MaxValue".to_string(), int(10)));
    add(
        app,
        f,
        g,
        "StringGrid",
        "StringGrid2",
        &al(
            "alClient",
            0,
            FILL,
            &[
                ("ColCount", int(4)),
                ("RowCount", int(5)),
                ("ColumnClickSorts", yes()),
                (
                    "Columns",
                    Value::Items(vec![
                        column("Price", 110, "csText"),
                        column("Site", 180, "csLink"),
                        done,
                    ]),
                ),
                ("OnGetCellText", event("StringGrid2GetCellText")),
                ("OnLinkClick", event("StringGrid2LinkClick")),
            ],
        ),
    );
    let g = group(
        app,
        f,
        p,
        "DrawGridGroup",
        "Draw grid (its cells are painted in code)",
        "alClient",
        0,
        LAST,
    );
    add(
        app,
        f,
        g,
        "DrawGrid",
        "DrawGrid1",
        &al(
            "alClient",
            0,
            FILL,
            &[
                ("ColCount", int(12)),
                ("RowCount", int(8)),
                ("DefaultColWidth", int(64)),
                ("OnDrawCell", event("DrawGrid1DrawCell")),
            ],
        ),
    );
}

fn common_page(app: &mut App, f: ComponentId, pages: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "CommonPage",
        "The Windows common controls: sliders and progress, tree and list views, headers, tabs, and date pickers.",
    );
    let w = W2 - INNER;
    let left = strip(app, f, p, "CommonLeft", "alLeft", COL2);
    let right = strip(app, f, p, "CommonRight", "alClient", 0);
    // Sliders.
    let g = group(
        app,
        f,
        left,
        "SliderGroup",
        "Track bar, progress bar and up-down",
        "alTop",
        gh(GY + 78 + 20 + 12 + EH),
        NEXT,
    );
    label(
        app,
        f,
        g,
        "TrackLabel",
        "Track bar (drag it; the progress bar follows):",
        GX,
        GY,
        w,
    );
    add(
        app,
        f,
        g,
        "TrackBar",
        "TrackBar1",
        &at(
            GX,
            GY + 20,
            w,
            30,
            &[
                ("Max", int(100)),
                ("Position", int(40)),
                ("Frequency", int(10)),
                ("OnChange", event("TrackBar1Change")),
            ],
        ),
    );
    label(
        app,
        f,
        g,
        "ProgressLabel",
        "Progress bar: 40 %",
        GX,
        GY + 58,
        w,
    );
    add(
        app,
        f,
        g,
        "ProgressBar",
        "ProgressBar1",
        &at(
            GX,
            GY + 78,
            w,
            20,
            &[("Max", int(100)), ("Position", int(40))],
        ),
    );
    let y = GY + 78 + 20 + 12;
    label(
        app,
        f,
        g,
        "UpDownLabel",
        "Up-down (0 to 10):",
        GX,
        y + 4,
        152,
    );
    add(
        app,
        f,
        g,
        "Edit",
        "UpDownEdit",
        &at(GX + 160, y, 60, EH, &[("Text", text("5"))]),
    );
    let ud = add(
        app,
        f,
        g,
        "UpDown",
        "UpDown1",
        &at(
            GX + 220,
            y,
            17,
            EH,
            &[("Max", int(10)), ("Position", int(5))],
        ),
    );
    let ude = app.find_component(f, "UpDownEdit");
    set(app, ud, "Associate", Value::Ref(ude));
    // Tab control.
    let g = group(
        app,
        f,
        left,
        "TabControlGroup",
        "Tab control",
        "alTop",
        gh(GY + 96),
        NEXT,
    );
    let tc = add(
        app,
        f,
        g,
        "TabControl",
        "TabControl1",
        &at(
            GX,
            GY,
            w,
            96,
            &[
                ("Tabs", lines(&["General", "Layout", "Colors"])),
                ("OnChange", event("TabControl1Change")),
            ],
        ),
    );
    add(
        app,
        f,
        tc,
        "Label",
        "TabLabel",
        &at(
            12,
            36,
            w - 24,
            34,
            &[
                (
                    "Caption",
                    text(
                        "One control, several tabs: the program changes what it shows. This is General.",
                    ),
                ),
                ("WordWrap", yes()),
            ],
        ),
    );
    // Tree view.
    let g = group(app, f, left, "TreeGroup", "Tree view", "alClient", 0, NEXT);
    add(
        app,
        f,
        g,
        "TreeView",
        "TreeView1",
        &al(
            "alClient",
            0,
            FILL,
            &[
                (
                    "Items",
                    lines(&[
                        "Components\u{1}Expanded",
                        "\tStandard\u{1}Expanded",
                        "\t\tButton",
                        "\t\tEdit",
                        "\tAdditional",
                        "\t\tChart",
                        "\tCommon Controls",
                        "\t\tTreeView",
                    ]),
                ),
                ("OnChange", event("TreeView1Change")),
            ],
        ),
    );
    // Dates (at the bottom of the right column).
    let g = group(
        app,
        f,
        right,
        "DateGroup",
        "Date and time pickers, month calendar",
        "alBottom",
        gh(GY + 180),
        LAST,
    );
    label(app, f, g, "DatePickLabel", "Date:", GX, GY + 4, 48);
    add(
        app,
        f,
        g,
        "DateTimePicker",
        "DateTimePicker1",
        &at(
            GX + 48,
            GY,
            120,
            EH,
            &[
                ("Time", text(PICKER_TIME)),
                ("OnChange", event("DateTimePicker1Change")),
            ],
        ),
    );
    label(app, f, g, "TimePickLabel", "Time:", GX, GY + ROW + 4, 48);
    add(
        app,
        f,
        g,
        "DateTimePicker",
        "TimePicker1",
        &at(
            GX + 48,
            GY + ROW,
            120,
            EH,
            &[("Time", text(PICKER_TIME)), ("Kind", ident("dtkTime"))],
        ),
    );
    add(
        app,
        f,
        g,
        "MonthCalendar",
        "MonthCalendar1",
        &at(
            GX + w - 218,
            GY,
            226,
            180,
            &[
                ("ShowWeekNumbers", yes()),
                ("OnChange", event("MonthCalendar1Change")),
            ],
        ),
    );
    // List view and header.
    let g = group(
        app,
        f,
        right,
        "ListViewGroup",
        "List view and header control",
        "alClient",
        0,
        LAST,
    );
    add(
        app,
        f,
        g,
        "HeaderControl",
        "HeaderControl1",
        &al(
            "alTop",
            24,
            TOPROW,
            &[
                (
                    "Sections",
                    Value::Items(vec![
                        vec![
                            ("Text".into(), text("A header")),
                            ("Width".into(), int(130)),
                        ],
                        vec![
                            ("Text".into(), text("control: click")),
                            ("Width".into(), int(130)),
                        ],
                        vec![
                            ("Text".into(), text("a section")),
                            ("Width".into(), int(130)),
                        ],
                    ]),
                ),
                ("OnSectionClick", event("HeaderControl1SectionClick")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "ListView",
        "ListView1",
        &al(
            "alClient",
            0,
            FILL,
            &[
                ("ViewStyle", ident("vsReport")),
                ("RowSelect", yes()),
                ("GridLines", yes()),
                (
                    "Columns",
                    Value::Items(vec![
                        vec![("Caption".into(), text("Name")), ("Width".into(), int(130))],
                        vec![("Caption".into(), text("Year")), ("Width".into(), int(70))],
                        vec![
                            ("Caption".into(), text("Made by")),
                            ("Width".into(), int(170)),
                        ],
                    ]),
                ),
                (
                    "Items",
                    lines(&[
                        "Delphi\t1995\tBorland",
                        "Lazarus\t1999\tFree Pascal team",
                        "Visual Basic\t1991\tMicrosoft",
                        "WinForms\t2002\tMicrosoft",
                        "CCL\t2026\tFinal Forge",
                    ]),
                ),
                ("OnClick", event("ListView1Click")),
            ],
        ),
    );
}

fn text_page(app: &mut App, f: ComponentId, pages: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "TextPage",
        "Formatted text in a rich edit, and source code in a code editor with highlighting, folding and completion.",
    );
    let g = group(
        app,
        f,
        p,
        "RichEditGroup",
        "Rich edit (RTF: fonts, colors, paragraphs)",
        "alTop",
        gh(GY + 170),
        LAST,
    );
    add(
        app,
        f,
        g,
        "RichEdit",
        "RichEdit1",
        &al("alClient", 0, FILL, &[]),
    );
    let g = group(
        app,
        f,
        p,
        "LogViewGroup",
        "Log view (levels, search, follow the tail; double-click a record)",
        "alBottom",
        gh(GY + 104),
        LAST,
    );
    add(
        app,
        f,
        g,
        "LogView",
        "LogView1",
        &al(
            "alClient",
            0,
            FILL,
            &[
                ("ShowSource", yes()),
                ("OnRecordDblClick", event("LogView1RecordDblClick")),
            ],
        ),
    );
    let g = group(
        app,
        f,
        p,
        "CodeEditGroup",
        "Code editor (Rust)",
        "alClient",
        0,
        LAST,
    );
    add(
        app,
        f,
        g,
        "CodeEdit",
        "CodeEdit1",
        &al(
            "alClient",
            0,
            FILL,
            &[(
                "Lines",
                lines(&[
                    "// A code editor: highlighting, folding, completion.",
                    "fn main() {",
                    "    let names = [\"Ada\", \"Grace\", \"Niklaus\"];",
                    "    for name in names {",
                    "        println!(\"Hello, {name}!\");",
                    "    }",
                    "}",
                ]),
            )],
        ),
    );
    set(
        app,
        app.find_component(f, "CodeEdit1").unwrap(),
        "Language",
        ident("clRust"),
    );
}

fn graphics_page(app: &mut App, f: ComponentId, pages: ComponentId, images: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "GraphicsPage",
        "Shapes and bevels that draw themselves, a paint box your code draws on, and an image.",
    );
    // (name, shape, color, caption) of each shape.
    type ShapeInfo = (&'static str, &'static str, (u8, u8, u8), &'static str);
    let shapes: &[ShapeInfo] = &[
        ("Shape1", "stEllipse", (255, 200, 0), "Ellipse"),
        (
            "Shape2",
            "stRoundRect",
            (120, 180, 255),
            "Rounded rectangle",
        ),
        ("Shape3", "stStar", (240, 90, 90), "Star"),
        ("Shape4", "stTriangle", (90, 190, 120), "Triangle"),
        ("Shape5", "stDiamond", (170, 120, 220), "Diamond"),
        ("Shape6", "stCircle", (0, 160, 180), "Circle"),
    ];
    let n = shapes.len() as i64;
    let sw = (FULL - INNER - (n - 1) * 8) / n;
    let g = group(
        app,
        f,
        p,
        "ShapeGroup",
        "Shapes",
        "alTop",
        gh(GY + 84 + 6 + 15),
        LAST,
    );
    for (i, (name, kind, (r, gr, b), caption)) in shapes.iter().enumerate() {
        let x = GX + i as i64 * (sw + 8);
        add(
            app,
            f,
            g,
            "Shape",
            name,
            &at(
                x,
                GY,
                sw,
                84,
                &[
                    ("Shape", ident(kind)),
                    ("BrushColor", rgb(*r, *gr, *b)),
                    ("PenColor", rgb(*r / 2, *gr / 2, *b / 2)),
                ],
            ),
        );
        // The captions are as wide as they need; the later ones move over to make room.
        let (lx, lwidth) = (
            x + if i >= 2 { 14 } else { 0 },
            sw + if i == 1 { 14 } else { 0 },
        );
        add(
            app,
            f,
            g,
            "Label",
            &format!("{name}Label"),
            &at(
                lx,
                GY + 84 + 6,
                lwidth,
                15,
                &[
                    ("Caption", text(caption)),
                    ("Alignment", ident("taCenter")),
                    ("AutoSize", Value::Bool(false)),
                ],
            ),
        );
    }
    let row = strip(app, f, p, "GraphicsRow", "alClient", 0);
    let g = group(
        app,
        f,
        row,
        "PaintBoxGroup",
        "Paint box (drawn by the program)",
        "alLeft",
        COL2,
        NEXT,
    );
    set(app, g, "Width", int(W2));
    add(
        app,
        f,
        g,
        "PaintBox",
        "PaintBox1",
        &al("alClient", 0, FILL, &[]),
    );
    let g = group(
        app,
        f,
        row,
        "ImageGroup",
        "Image and bevels",
        "alClient",
        0,
        LAST,
    );
    let w = W2 - INNER;
    let top = strip(app, f, g, "ImageRow", "alTop", 64);
    set(app, top, "BorderSpacing.Left", int(8));
    set(app, top, "BorderSpacing.Top", int(GY));
    set(app, top, "BorderSpacing.Right", int(8));
    add(
        app,
        f,
        top,
        "Image",
        "Image1",
        &at(
            0,
            0,
            64,
            64,
            &[
                ("Center", yes()),
                ("Images", Value::Ref(Some(images))),
                ("ImageIndex", int(IMG_ABOUT)),
            ],
        ),
    );
    label(
        app,
        f,
        top,
        "ImageLabel",
        "An image, from the image list",
        72,
        24,
        w - 72,
    );
    add(
        app,
        f,
        g,
        "Bevel",
        "Bevel1",
        &al("alTop", 2, [8, 12, 8, 0], &[("Shape", ident("bsTopLine"))]),
    );
    add(
        app,
        f,
        g,
        "Bevel",
        "Bevel2",
        &al(
            "alClient",
            0,
            [8, 12, 8, 8],
            &[("Shape", ident("bsBox")), ("Style", ident("bsLowered"))],
        ),
    );
    add(
        app,
        f,
        g,
        "Label",
        "BevelLabel",
        &at(
            GX + 12,
            GY + 64 + 12 + 2 + 12 + 12,
            w - 24,
            34,
            &[
                (
                    "Caption",
                    text(
                        "Bevels draw lines and boxes: a line above, a lowered box around this text.",
                    ),
                ),
                ("WordWrap", yes()),
            ],
        ),
    );
}

/// The Charts tab.  Charts are not in the core library: `Chart`,
/// `ChartToolset` and their series are the Charts package's
/// (`packages/charts`), so this page says so until a project has it.
fn chart_page(app: &mut App, f: ComponentId, pages: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "ChartPage",
        "Scientific, finance and business charts come from the Charts package, not from the core library.",
    );
    let g = group(
        app,
        f,
        p,
        "ChartsPackageGroup",
        "The Charts package",
        "alClient",
        0,
        LAST,
    );
    add(
        app,
        f,
        g,
        "EmptyState",
        "ChartsEmptyState",
        &al(
            "alClient",
            0,
            FILL,
            &[
                ("IconName", text("chart-column")),
                ("Title", text("Charts come from the Charts package")),
                (
                    "Text",
                    text(
                        "Chart, ChartToolset and the series (bars, lines, areas, pies, candles...) are the classes of ccl-charts, in packages/charts. Install it in Final Forge (Tools > Packages) or add it to a project: its palette page is Charts. The Dashboard tab beside this one has the gauges, sparklines, heat map and Gantt chart, which are in the core library.",
                    ),
                ),
            ],
        ),
    );
}

/// A white card (a borderless panel) with a title, placed by `Align`.
#[allow(clippy::too_many_arguments)]
fn card(
    app: &mut App,
    f: ComponentId,
    p: ComponentId,
    name: &str,
    title: &str,
    align: &str,
    size: i64,
    sp: [i64; 4],
) -> ComponentId {
    let c = add(
        app,
        f,
        p,
        "Panel",
        name,
        &al(
            align,
            size,
            sp,
            &[
                ("Caption", text("")),
                ("BevelOuter", ident("bvNone")),
                ("Color", Value::Color(Color::WINDOW)),
            ],
        ),
    );
    add(
        app,
        f,
        c,
        "Label",
        &format!("{name}Title"),
        &al(
            "alTop",
            18,
            [14, 12, 14, 0],
            &[
                ("Caption", text(title)),
                ("ShowAccelChar", Value::Bool(false)),
                ("Font.Style", Value::Set(vec!["fsBold".into()])),
            ],
        ),
    );
    c
}

fn dashboard_page(app: &mut App, f: ComponentId, pages: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "DashboardPage",
        "KPI cards, sparklines, gauges, a heat map and a Gantt chart, all bound to sample data. Tab through them; drag the Gantt's bars.",
    );
    let float = Value::Float;
    // The KPI cards.
    let kpis = strip(app, f, p, "KpiRow", "alTop", 146);
    // (name, title, value, format, delta, higher is better, caption, icon, values) of each card.
    type Card = (
        &'static str,
        &'static str,
        f64,
        &'static str,
        f64,
        bool,
        &'static str,
        &'static str,
        &'static str,
    );
    let cards: &[Card] = &[
        (
            "RevenueCard",
            "Revenue",
            1_284_500.0,
            "$#,##0",
            0.084,
            true,
            "vs last month",
            "circle-dollar-sign",
            "820, 860, 845, 910, 940, 925, 990, 1010, 1060, 1105, 1170, 1284",
        ),
        (
            "UsersCard",
            "Active users",
            48_210.0,
            "compact",
            -0.021,
            true,
            "vs last month",
            "users",
            "51, 50.4, 50.8, 49.9, 49.6, 50.1, 49.2, 48.8, 49.1, 48.6, 48.4, 48.2",
        ),
        (
            "ConversionCard",
            "Conversion",
            0.0362,
            "0.00%",
            0.041,
            true,
            "vs last month",
            "target",
            "3.1, 3.2, 3.15, 3.3, 3.28, 3.35, 3.4, 3.38, 3.47, 3.52, 3.5, 3.62",
        ),
        (
            "LatencyCard",
            "Response time",
            182.0,
            "0 ms",
            -0.12,
            false,
            "p95, vs last week",
            "timer",
            "240, 232, 236, 221, 215, 219, 204, 199, 196, 190, 188, 182",
        ),
    ];
    let cw = (FULL - 3 * M) / 4;
    for (i, (name, title, value, format, delta, higher, caption, icon, values)) in
        cards.iter().enumerate()
    {
        add(
            app,
            f,
            kpis,
            "KpiCard",
            name,
            &al(
                "alLeft",
                cw,
                [M, 0, if i == 3 { M } else { 0 }, 12],
                &[
                    ("Title", text(title)),
                    ("Value", float(*value)),
                    ("ValueFormat", text(format)),
                    ("Delta", float(*delta)),
                    ("HigherIsBetter", Value::Bool(*higher)),
                    ("DeltaCaption", text(caption)),
                    ("IconName", text(icon)),
                    ("Values", text(values)),
                    ("OnClick", event("KpiCardClick")),
                ],
            ),
        );
    }
    // Server health and the orders heat map.
    let mid = strip(app, f, p, "MiddleRow", "alTop", 196);
    let health = card(
        app,
        f,
        mid,
        "HealthCard",
        "Server health",
        "alLeft",
        330,
        [M, 0, 0, 12],
    );
    let band = |from: f64, to: f64, kind: &str, caption: &str| {
        vec![
            ("StartValue".to_string(), float(from)),
            ("EndValue".to_string(), float(to)),
            ("Kind".to_string(), ident(kind)),
            ("Caption".to_string(), text(caption)),
        ]
    };
    let bands = Value::Items(vec![
        band(0.0, 60.0, "gbGood", "Normal"),
        band(60.0, 85.0, "gbWarning", "Busy"),
        band(85.0, 100.0, "gbCritical", "Overload"),
    ]);
    add(
        app,
        f,
        health,
        "RadialGauge",
        "CpuGauge",
        &at(
            8,
            34,
            150,
            148,
            &[
                ("Title", text("CPU")),
                ("Value", float(72.0)),
                ("Units", text("%")),
                ("Bands", bands.clone()),
                ("AccessibleName", text("CPU load")),
            ],
        ),
    );
    add(
        app,
        f,
        health,
        "LinearGauge",
        "MemoryGauge",
        &at(
            166,
            34,
            150,
            46,
            &[
                ("Title", text("Memory")),
                ("Value", float(58.0)),
                ("Units", text("%")),
                ("Bands", bands.clone()),
                ("ShowTicks", Value::Bool(false)),
            ],
        ),
    );
    add(
        app,
        f,
        health,
        "LinearGauge",
        "DiskGauge",
        &at(
            166,
            84,
            150,
            46,
            &[
                ("Title", text("Disk")),
                ("Value", float(87.0)),
                ("Units", text("%")),
                ("Bands", bands),
                ("ShowTicks", Value::Bool(false)),
            ],
        ),
    );
    add(
        app,
        f,
        health,
        "LinearGauge",
        "QueueGauge",
        &at(
            166,
            134,
            150,
            46,
            &[
                ("Title", text("Queue")),
                ("Value", float(23.0)),
                ("Max", float(200.0)),
                ("Style", ident("lgsPointer")),
                ("ShowTicks", Value::Bool(false)),
            ],
        ),
    );
    let regions = card(
        app,
        f,
        mid,
        "RegionsCard",
        "Sales by region",
        "alRight",
        252,
        [0, 0, M, 12],
    );
    let heat = card(
        app,
        f,
        mid,
        "OrdersCard",
        "Orders by weekday and hour",
        "alClient",
        0,
        [M, 0, M, 12],
    );
    add(
        app,
        f,
        heat,
        "HeatMap",
        "OrdersHeatMap",
        &al(
            "alClient",
            0,
            [10, 6, 10, 10],
            &[
                (
                    "RowLabels",
                    lines(&["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]),
                ),
                (
                    "ColumnLabels",
                    lines(&["8a", "10a", "12p", "2p", "4p", "6p", "8p"]),
                ),
                (
                    "Values",
                    lines(&[
                        "12 31 58 47 40 52 28",
                        "15 34 61 50 43 55 30",
                        "14 30 63 49 41 58 33",
                        "16 36 66 54 47 61 37",
                        "18 38 70 57 52 74 49",
                        "9 21 44 46 48 63 51",
                        "7 18 39 41 44 57 45",
                    ]),
                ),
                ("ShowValues", Value::Bool(false)),
                ("Legend", ident("hlNone")),
                ("OnCellClick", event("OrdersHeatMapCellClick")),
            ],
        ),
    );
    // The regions' trends.
    let trend: &[(&str, &str, &str)] = &[
        ("North America", "$412K", "31, 33, 32, 35, 37, 36, 39, 41"),
        ("Europe", "$356K", "28, 29, 31, 30, 32, 34, 33, 36"),
        ("Asia Pacific", "$298K", "18, 20, 23, 22, 25, 27, 29, 30"),
        ("Latin America", "$118K", "12, 11, 12, 10, 11, 10, 9, 10"),
    ];
    for (i, (region, total, values)) in trend.iter().enumerate() {
        let y = 40 + i as i64 * 24;
        let key = region.replace(' ', "");
        label(app, f, regions, &format!("{key}Label"), region, 14, y, 112);
        add(
            app,
            f,
            regions,
            "Sparkline",
            &format!("{key}Trend"),
            &at(
                128,
                y - 4,
                66,
                22,
                &[
                    ("Values", text(values)),
                    ("Kind", ident("skArea")),
                    ("AccessibleName", text(&format!("{region} sales trend"))),
                ],
            ),
        );
        add(
            app,
            f,
            regions,
            "Label",
            &format!("{key}Total"),
            &at(
                196,
                y,
                48,
                15,
                &[
                    ("Caption", text(total)),
                    ("Alignment", ident("taRightJustify")),
                    ("Font.Style", Value::Set(vec!["fsBold".into()])),
                ],
            ),
        );
    }
    // The diagram, the flame graph and the docking host.
    let viz = strip(app, f, p, "VizRow", "alBottom", 190);
    let node = |id: &str, title: &str, x: i64, y: i64| -> Vec<(String, Value)> {
        vec![
            ("Id".to_string(), text(id)),
            ("Title".to_string(), text(title)),
            ("X".to_string(), int(x)),
            ("Y".to_string(), int(y)),
        ]
    };
    let edge = |from: &str, to: &str| -> Vec<(String, Value)> {
        vec![
            ("From".to_string(), text(from)),
            ("To".to_string(), text(to)),
        ]
    };
    let g = card(
        app,
        f,
        viz,
        "GraphCard",
        "Dependencies",
        "alLeft",
        (FULL - 2 * M) / 3,
        [M, 0, 6, M],
    );
    add(
        app,
        f,
        g,
        "GraphView",
        "DependencyGraph",
        &al(
            "alClient",
            0,
            [10, 6, 10, 10],
            &[
                (
                    "Nodes",
                    Value::Items(vec![
                        node("app", "app", 90, 0),
                        node("ccl", "ccl", 0, 80),
                        node("macros", "ccl-macros", 150, 80),
                    ]),
                ),
                (
                    "Edges",
                    Value::Items(vec![
                        edge("app", "ccl"),
                        edge("app", "macros"),
                        edge("ccl", "macros"),
                    ]),
                ),
            ],
        ),
    );
    let fl = card(
        app,
        f,
        viz,
        "FlameCard",
        "Profile",
        "alLeft",
        (FULL - 2 * M) / 3,
        [6, 0, 6, M],
    );
    add(
        app,
        f,
        fl,
        "FlameGraph",
        "ProfileFlame",
        &al(
            "alClient",
            0,
            [10, 6, 10, 10],
            &[(
                "EmptyText",
                text("Frames are set by the program (FlameGraph.set_root)."),
            )],
        ),
    );
    let dk = card(
        app,
        f,
        viz,
        "DockCard",
        "Docking",
        "alClient",
        0,
        [6, 0, M, M],
    );
    add(
        app,
        f,
        dk,
        "DockHost",
        "PaneHost",
        &al("alClient", 0, [10, 6, 10, 10], &[]),
    );
    // The release plan.
    let plan = card(
        app,
        f,
        p,
        "PlanCard",
        "Release plan",
        "alClient",
        0,
        [M, 0, M, M],
    );
    let task = |name: &str,
                caption: &str,
                start: &str,
                finish: &str,
                progress: i64,
                group: &str,
                deps: &str,
                milestone: bool| {
        let mut v = vec![
            ("Name".to_string(), text(name)),
            ("Caption".to_string(), text(caption)),
            ("Start".to_string(), text(start)),
            ("Finish".to_string(), text(finish)),
            ("Progress".to_string(), int(progress)),
            ("Group".to_string(), text(group)),
        ];
        if !deps.is_empty() {
            v.push(("DependsOn".to_string(), text(deps)));
        }
        if milestone {
            v.push(("Milestone".to_string(), yes()));
        }
        v
    };
    add(
        app,
        f,
        plan,
        "Gantt",
        "ReleasePlan",
        &al(
            "alClient",
            0,
            [10, 6, 10, 10],
            &[
                (
                    "Tasks",
                    Value::Items(vec![
                        task(
                            "design",
                            "Design",
                            "2026-10-05",
                            "2026-10-21",
                            100,
                            "Plan",
                            "",
                            false,
                        ),
                        task(
                            "build",
                            "Build",
                            "2026-10-15",
                            "2026-11-06",
                            45,
                            "Build",
                            "design",
                            false,
                        ),
                        task(
                            "test",
                            "Test",
                            "2026-11-02",
                            "2026-11-13",
                            0,
                            "Build",
                            "build",
                            false,
                        ),
                        task(
                            "docs",
                            "Docs",
                            "2026-10-26",
                            "2026-11-11",
                            20,
                            "Ship",
                            "design",
                            false,
                        ),
                        task(
                            "release",
                            "Release",
                            "2026-11-16",
                            "2026-11-16",
                            0,
                            "Ship",
                            "test, docs",
                            true,
                        ),
                    ]),
                ),
                ("TaskColumnWidth", int(110)),
                ("RowHeight", int(22)),
                ("OnTaskChange", event("ReleasePlanTaskChange")),
            ],
        ),
    );
}

fn web_page(app: &mut App, f: ComponentId, pages: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "WebPage",
        "A web view whose page talks to the program, and a print preview of the page File > Print prints.",
    );
    let g = group(
        app,
        f,
        p,
        "WebViewGroup",
        "Web view (click the button in the page)",
        "alTop",
        gh(GY + 150),
        LAST,
    );
    add(
        app,
        f,
        g,
        "WebView",
        "WebView1",
        &al(
            "alClient",
            0,
            FILL,
            &[
                (
                    "HTML",
                    lines(&[
                        "<html><body style='font-family:Segoe UI,sans-serif;margin:16px;background:#f3f6fa'>",
                        "<h3 style='margin:0 0 8px 0;color:#005499'>A web view</h3>",
                        "<p style='margin:0 0 12px 0'>HTML, CSS and script, inside the form.</p>",
                        "<button onclick=\"window.ipc.postMessage('Hello from the page')\">Send a message to the program</button>",
                        "</body></html>",
                    ]),
                ),
                ("OnMessage", event("WebView1Message")),
            ],
        ),
    );
    let g = group(
        app,
        f,
        p,
        "PreviewGroup",
        "Print preview",
        "alClient",
        0,
        LAST,
    );
    let top = strip(app, f, g, "PreviewRow", "alTop", BH);
    set(app, top, "BorderSpacing.Left", int(8));
    set(app, top, "BorderSpacing.Top", int(GY));
    set(app, top, "BorderSpacing.Right", int(8));
    add(
        app,
        f,
        top,
        "Button",
        "RedrawPreviewButton",
        &at(
            0,
            0,
            150,
            BH,
            &[
                ("Caption", text("&Draw the page again")),
                ("OnClick", event("RedrawPreviewButtonClick")),
            ],
        ),
    );
    label(
        app,
        f,
        top,
        "PreviewLabel",
        "The preview shows the printer's pages before they are printed.",
        158,
        5,
        500,
    );
    add(
        app,
        f,
        g,
        "PrintPreview",
        "PrintPreview1",
        &al("alClient", 0, FILL, &[]),
    );
}

fn look_page(app: &mut App, f: ComponentId, pages: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "LookPage",
        "The window's backdrop, title bar and corners (Windows 11), the desktop's accent color, and animated page changes.",
    );
    let w = W3 - INNER;
    let row = strip(app, f, p, "LookTopRow", "alTop", gh(GY + 104 + 8 + 34) + M);
    // Backdrop.
    let g = group(app, f, row, "BackdropBox", "Backdrop", "alLeft", COL3, NEXT);
    set(app, g, "Width", int(W3));
    add(
        app,
        f,
        g,
        "RadioGroup",
        "BackdropGroup",
        &at(
            GX,
            GY,
            w,
            104,
            &[
                ("Caption", text("Behind the window")),
                ("Items", lines(&["None", "Mica", "Mica Alt", "Acrylic"])),
                ("ItemIndex", int(0)),
                ("OnSelectionChanged", event("BackdropGroupSelectionChanged")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "Label",
        "BackdropNote",
        &at(
            GX,
            GY + 112,
            w,
            34,
            &[
                (
                    "Caption",
                    text(
                        "The form and the controls without a color of their own show it; edits and lists stay solid.",
                    ),
                ),
                ("WordWrap", yes()),
            ],
        ),
    );
    // Title bar and corners.
    let g = group(
        app,
        f,
        row,
        "TitleBarBox",
        "Title bar",
        "alLeft",
        COL3,
        NEXT,
    );
    set(app, g, "Width", int(W3));
    add(
        app,
        f,
        g,
        "RadioGroup",
        "TitleBarGroup",
        &at(
            GX,
            GY,
            w,
            104,
            &[
                ("Caption", text("Light or dark")),
                (
                    "Items",
                    lines(&["As the style", "As the desktop", "Light", "Dark"]),
                ),
                ("ItemIndex", int(0)),
                ("OnSelectionChanged", event("TitleBarGroupSelectionChanged")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "CheckBox",
        "AccentCaptionCheck",
        &at(
            GX,
            GY + 112,
            w / 2 - 4,
            19,
            &[
                ("Caption", text("Accent frame")),
                ("OnClick", event("AccentCaptionCheckClick")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "ComboBox",
        "CornersCombo",
        &at(
            GX + w / 2 + 4,
            GY + 110,
            w / 2 - 4,
            EH,
            &[
                (
                    "Items",
                    lines(&["Default corners", "Round", "Slightly round", "Square"]),
                ),
                ("ItemIndex", int(0)),
                ("Style", ident("csDropDownList")),
                ("OnSelect", event("CornersComboSelect")),
            ],
        ),
    );
    // The accent color.
    let g = group(
        app,
        f,
        row,
        "AccentBox",
        "Accent color",
        "alClient",
        0,
        LAST,
    );
    add(
        app,
        f,
        g,
        "Shape",
        "AccentSwatch",
        &at(
            GX,
            GY,
            64,
            64,
            &[
                ("Shape", ident("stRoundRect")),
                ("BrushColor", Value::Color(Color::ACCENT)),
                ("PenColor", Value::Color(Color::ACCENT)),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "Label",
        "AccentLabel",
        &at(
            GX + 76,
            GY,
            w - 76,
            64,
            &[
                (
                    "Caption",
                    text(
                        "clAccent is the desktop's accent color. Change it in the Windows settings: this swatch follows.",
                    ),
                ),
                ("WordWrap", yes()),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "Button",
        "AccentButton",
        &at(
            GX,
            GY + 76,
            150,
            BH,
            &[
                ("Caption", text("Accent title &bar")),
                ("OnClick", event("AccentButtonClick")),
            ],
        ),
    );
    // Transitions.
    let row = strip(app, f, p, "LookBottomRow", "alClient", 0);
    let g = group(
        app,
        f,
        row,
        "TransitionBox",
        "Transitions",
        "alClient",
        0,
        LAST,
    );
    label(app, f, g, "TransitionLabel", "Transition:", GX, GY + 4, 96);
    add(
        app,
        f,
        g,
        "ComboBox",
        "TransitionCombo",
        &at(
            GX + 102,
            GY,
            180,
            EH,
            &[
                (
                    "Items",
                    lines(&[
                        "None",
                        "Fade",
                        "Slide left",
                        "Slide right",
                        "Slide up",
                        "Slide down",
                        "Zoom",
                    ]),
                ),
                ("ItemIndex", int(2)),
                ("Style", ident("csDropDownList")),
                ("OnSelect", event("TransitionComboSelect")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "Button",
        "LookNextButton",
        &at(
            GX + 294,
            GY - 1,
            140,
            BH,
            &[
                ("Caption", text("Next &card")),
                ("OnClick", event("LookNextButtonClick")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "Label",
        "TransitionNote",
        &at(
            GX + 446,
            GY + 4,
            FULL - GX - 460,
            15,
            &[("Caption", text("Off when Windows' animations are off."))],
        ),
    );
    let cards = add(
        app,
        f,
        g,
        "CardPanel",
        "LookCards",
        &al(
            "alClient",
            0,
            [8, GY + 36, 8, 8],
            &[
                ("Transition", ident("ttSlideLeft")),
                ("TransitionDuration", int(250)),
            ],
        ),
    );
    for (i, (caption, color, line)) in [
        ("Morning", (255, 236, 200), "Cards, notebook pages, page control tabs, navigation pane pages and folding panels can fade, slide or zoom."),
        ("Noon", (214, 236, 255), "The old page is pictured, the new one shown beneath, and the two pictures are animated over it."),
        ("Evening", (226, 220, 250), "With Transition = ttNone (the default) a page change costs nothing extra."),
    ]
    .iter()
    .enumerate()
    {
        let card = add(app, f, cards, "Card", &format!("LookCard{}", i + 1), &[("Caption", text(caption)), ("Color", rgb(color.0, color.1, color.2))]);
        add(app, f, card, "Label", &format!("LookCardTitle{}", i + 1), &at(16, 14, 400, 25, &[("Caption", text(caption)), ("Font.Size", int(14)), ("Font.Style", Value::Set(vec!["fsBold".into()])), ("Font.Color", rgb(40, 40, 40))]));
        add(app, f, card, "Label", &format!("LookCardText{}", i + 1), &at(16, 50, 640, 34, &[("Caption", text(line)), ("WordWrap", yes()), ("Font.Color", rgb(40, 40, 40))]));
    }
}

fn layout_page(app: &mut App, f: ComponentId, pages: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "LayoutPage",
        "Panels that place their children: in a flow, a grid or a stack, split by a bar you drag, or scrolled.",
    );
    let left = strip(app, f, p, "LayoutLeft", "alLeft", COL2);
    let right = strip(app, f, p, "LayoutRight", "alClient", 0);
    // Flow panel.
    let g = group(
        app,
        f,
        left,
        "FlowGroup",
        "Flow panel (the buttons wrap)",
        "alTop",
        gh(GY + 66),
        NEXT,
    );
    let flow = add(
        app,
        f,
        g,
        "FlowPanel",
        "FlowPanel1",
        &al(
            "alClient",
            0,
            FILL,
            &[("Caption", text("")), ("BevelOuter", ident("bvNone"))],
        ),
    );
    for (i, c) in [
        "Cut",
        "Copy",
        "Paste",
        "Delete",
        "Undo",
        "Redo",
        "Select all",
    ]
    .iter()
    .enumerate()
    {
        add(
            app,
            f,
            flow,
            "Button",
            &format!("FlowButton{}", i + 1),
            &[
                ("Width", int(90)),
                ("Height", int(BH)),
                ("Caption", text(c)),
                ("BorderSpacing.Around", int(4)),
            ],
        );
    }
    // Grid panel.
    let g = group(
        app,
        f,
        left,
        "GridPanelGroup",
        "Grid panel (two columns, three rows)",
        "alTop",
        gh(GY + 84),
        NEXT,
    );
    let cells = |n: usize| {
        Value::Items(
            (0..n)
                .map(|_| {
                    vec![
                        ("SizeStyle".to_string(), ident("ssPercent")),
                        ("Value".to_string(), Value::Float(100.0 / n as f64)),
                    ]
                })
                .collect(),
        )
    };
    let grid = add(
        app,
        f,
        g,
        "GridPanel",
        "GridPanel1",
        &al(
            "alClient",
            0,
            FILL,
            &[
                ("Caption", text("")),
                ("BevelOuter", ident("bvLowered")),
                ("ColumnCollection", cells(2)),
                ("RowCollection", cells(3)),
            ],
        ),
    );
    for (i, t) in [
        "Top left",
        "Top right",
        "Middle left",
        "Middle right",
        "Bottom left",
        "Bottom right",
    ]
    .iter()
    .enumerate()
    {
        add(
            app,
            f,
            grid,
            "Label",
            &format!("CellLabel{}", i + 1),
            &[("Caption", text(t))],
        );
    }
    // Uniform grid.
    let g = group(
        app,
        f,
        left,
        "UniformGridGroup",
        "Uniform grid (three columns of equal cells)",
        "alTop",
        gh(GY + 56),
        NEXT,
    );
    let ugrid = add(
        app,
        f,
        g,
        "UniformGrid",
        "UniformGrid1",
        &al(
            "alClient",
            0,
            FILL,
            &[
                ("Caption", text("")),
                ("BevelOuter", ident("bvNone")),
                ("Columns", int(3)),
            ],
        ),
    );
    for (i, c) in ["One", "Two", "Three", "Four", "Five", "Six"]
        .iter()
        .enumerate()
    {
        add(
            app,
            f,
            ugrid,
            "Button",
            &format!("UniformButton{}", i + 1),
            &[("Caption", text(c)), ("BorderSpacing.Around", int(2))],
        );
    }
    // Stack panel.
    let g = group(
        app,
        f,
        left,
        "StackGroup",
        "Stack panel",
        "alClient",
        0,
        NEXT,
    );
    let stack = add(
        app,
        f,
        g,
        "StackPanel",
        "StackPanel1",
        &at(
            GX,
            GY,
            200,
            3 * BH + 2 * 8 + 8,
            &[("Caption", text("")), ("BevelOuter", ident("bvNone"))],
        ),
    );
    for (i, c) in ["First in the stack", "Second", "Third"].iter().enumerate() {
        add(
            app,
            f,
            stack,
            "Button",
            &format!("StackButton{}", i + 1),
            &[
                ("Width", int(180)),
                ("Height", int(BH)),
                ("Caption", text(c)),
            ],
        );
    }
    // Pair splitter.
    let w = W2 - INNER;
    let g = group(
        app,
        f,
        right,
        "PairGroup",
        "Pair splitter (drag the bar)",
        "alTop",
        gh(GY + 84),
        LAST,
    );
    let pair = add(
        app,
        f,
        g,
        "PairSplitter",
        "PairSplitter1",
        &al("alClient", 0, FILL, &[("Position", int(w / 2))]),
    );
    let sides: Vec<ComponentId> = app
        .control(pair)
        .map(|c| c.ctl().children().to_vec())
        .unwrap_or_default();
    for (i, side) in sides.into_iter().enumerate() {
        add(
            app,
            f,
            side,
            "Label",
            &format!("PairLabel{}", i + 1),
            &at(
                8,
                8,
                150,
                15,
                &[(
                    "Caption",
                    text(if i == 0 {
                        "The left side"
                    } else {
                        "The right side"
                    }),
                )],
            ),
        );
    }
    // Splitter.
    let g = group(
        app,
        f,
        right,
        "SplitterGroup",
        "Splitter (drag the bar between the panels)",
        "alTop",
        gh(GY + 84),
        LAST,
    );
    let host = add(
        app,
        f,
        g,
        "Panel",
        "SplitterHost",
        &al(
            "alClient",
            0,
            FILL,
            &[("Caption", text("")), ("BevelOuter", ident("bvLowered"))],
        ),
    );
    add(
        app,
        f,
        host,
        "Panel",
        "SplitLeft",
        &[
            ("Align", ident("alLeft")),
            ("Width", int(150)),
            ("Caption", text("Left panel")),
            ("BevelOuter", ident("bvNone")),
            ("Color", rgb(232, 240, 250)),
            ("Font.Color", rgb(30, 30, 30)),
        ],
    );
    add(
        app,
        f,
        host,
        "Splitter",
        "Splitter1",
        &[("Align", ident("alLeft")), ("Width", int(5))],
    );
    add(
        app,
        f,
        host,
        "Panel",
        "SplitClient",
        &[
            ("Align", ident("alClient")),
            ("Caption", text("Client panel")),
            ("BevelOuter", ident("bvNone")),
        ],
    );
    // Viewbox.
    let g = group(
        app,
        f,
        right,
        "ViewboxGroup",
        "Viewbox (its panel is drawn 160 x 72, scaled to fit)",
        "alTop",
        gh(GY + 80),
        LAST,
    );
    let vb = add(
        app,
        f,
        g,
        "Viewbox",
        "Viewbox1",
        &al("alClient", 0, FILL, &[]),
    );
    let vp = add(
        app,
        f,
        vb,
        "Panel",
        "ViewboxPanel",
        &[
            ("Width", int(160)),
            ("Height", int(72)),
            ("Caption", text("")),
            ("Color", rgb(232, 240, 250)),
        ],
    );
    add(
        app,
        f,
        vp,
        "Label",
        "ViewboxLabel",
        &at(
            8,
            8,
            144,
            15,
            &[
                ("Caption", text("Scaled to fit")),
                ("Font.Color", rgb(30, 30, 30)),
            ],
        ),
    );
    add(
        app,
        f,
        vp,
        "Button",
        "ViewboxButton",
        &at(8, 36, 100, BH, &[("Caption", text("A button"))]),
    );
    // Scroll box.
    let g = group(
        app,
        f,
        right,
        "ScrollBoxGroup",
        "Scroll box (scroll it)",
        "alClient",
        0,
        LAST,
    );
    let sb = add(
        app,
        f,
        g,
        "ScrollBox",
        "ScrollBox1",
        &al("alClient", 0, FILL, &[]),
    );
    for i in 0..12 {
        add(
            app,
            f,
            sb,
            "Label",
            &format!("ScrollItem{}", i + 1),
            &at(
                8,
                8 + i * 24,
                220,
                15,
                &[(
                    "Caption",
                    text(&format!("Line {} of the scroll box", i + 1)),
                )],
            ),
        );
    }
}

fn containers_page(app: &mut App, f: ComponentId, pages: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "ContainersPage",
        "Containers that show one card or page at a time, fold away, close, or repeat one template for many rows.",
    );
    let w = W3 - INNER;
    let box_h = 112;
    let row = strip(
        app,
        f,
        p,
        "ContainersTopRow",
        "alTop",
        gh(GY + box_h + 8 + BH) + M,
    );
    // Split view.
    let g = group(
        app,
        f,
        row,
        "SplitViewGroup",
        "Split view",
        "alLeft",
        COL3,
        NEXT,
    );
    set(app, g, "Width", int(W3));
    let split = add(
        app,
        f,
        g,
        "SplitView",
        "SplitView1",
        &at(
            GX,
            GY,
            w,
            box_h,
            &[("OpenedWidth", int(130)), ("Color", rgb(232, 240, 250))],
        ),
    );
    add(
        app,
        f,
        split,
        "Label",
        "SplitLabel",
        &at(
            8,
            8,
            110,
            15,
            &[
                ("Caption", text("The pane")),
                ("Font.Color", rgb(30, 30, 30)),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "Button",
        "SplitViewButton",
        &at(
            GX,
            GY + box_h + 8,
            140,
            BH,
            &[
                ("Caption", text("&Open or close it")),
                ("OnClick", event("SplitViewButtonClick")),
            ],
        ),
    );
    // Card panel.
    let g = group(app, f, row, "CardGroup", "Card panel", "alLeft", COL3, NEXT);
    set(app, g, "Width", int(W3));
    let cards = add(
        app,
        f,
        g,
        "CardPanel",
        "CardPanel1",
        &at(
            GX,
            GY,
            w,
            box_h,
            &[("OnCardChange", event("CardPanel1CardChange"))],
        ),
    );
    for (i, (caption, color)) in [
        ("First card", (255, 244, 214)),
        ("Second card", (222, 242, 228)),
    ]
    .iter()
    .enumerate()
    {
        let card = add(
            app,
            f,
            cards,
            "Card",
            &format!("Card{}", i + 1),
            &[
                ("Caption", text(caption)),
                ("Color", rgb(color.0, color.1, color.2)),
            ],
        );
        add(
            app,
            f,
            card,
            "Label",
            &format!("CardLabel{}", i + 1),
            &at(
                12,
                12,
                w - 24,
                15,
                &[
                    ("Caption", text(&format!("The {}", caption.to_lowercase()))),
                    ("Font.Color", rgb(30, 30, 30)),
                ],
            ),
        );
    }
    add(
        app,
        f,
        g,
        "Button",
        "NextCardButton",
        &at(
            GX,
            GY + box_h + 8,
            140,
            BH,
            &[
                ("Caption", text("Ne&xt card")),
                ("OnClick", event("NextCardButtonClick")),
            ],
        ),
    );
    // Notebook.
    let g = group(
        app,
        f,
        row,
        "NotebookGroup",
        "Notebook",
        "alClient",
        0,
        LAST,
    );
    let book = add(
        app,
        f,
        g,
        "Notebook",
        "Notebook1",
        &at(GX, GY, w, box_h, &[]),
    );
    for i in 0..2 {
        let pg = add(
            app,
            f,
            book,
            "Page",
            &format!("NotebookPage{}", i + 1),
            &[("Caption", text(&format!("Page {}", i + 1)))],
        );
        add(
            app,
            f,
            pg,
            "Label",
            &format!("NotebookLabel{}", i + 1),
            &at(
                12,
                12,
                w - 24,
                15,
                &[("Caption", text(&format!("Notebook page {} of 2", i + 1)))],
            ),
        );
    }
    add(
        app,
        f,
        g,
        "Button",
        "NextPageButton",
        &at(
            GX,
            GY + box_h + 8,
            140,
            BH,
            &[
                ("Caption", text("Next &page")),
                ("OnClick", event("NextPageButtonClick")),
            ],
        ),
    );
    let row = strip(app, f, p, "ContainersBottomRow", "alClient", 0);
    // Category panels.
    let g = group(
        app,
        f,
        row,
        "CategoryGroup",
        "Category panels (fold them)",
        "alLeft",
        COL3,
        NEXT,
    );
    set(app, g, "Width", int(W3));
    let cpg = add(
        app,
        f,
        g,
        "CategoryPanelGroup",
        "CategoryPanelGroup1",
        &al("alClient", 0, FILL, &[]),
    );
    for (i, (caption, options)) in [
        ("General", ["Show the toolbar", "Show the status bar"]),
        ("Advanced", ["Use the GPU", "Log what happens"]),
    ]
    .iter()
    .enumerate()
    {
        let cp = add(
            app,
            f,
            cpg,
            "CategoryPanel",
            &format!("CategoryPanel{}", i + 1),
            &[
                ("Caption", text(caption)),
                ("Height", int(90)),
                ("OnExpand", event("CategoryPanelExpand")),
            ],
        );
        for (j, o) in options.iter().enumerate() {
            add(
                app,
                f,
                cp,
                "CheckBox",
                &format!("CategoryCheck{}", i * 2 + j + 1),
                &at(
                    12,
                    8 + j as i64 * 26,
                    w - 30,
                    19,
                    &[("Caption", text(o)), ("Checked", Value::Bool(j == 0))],
                ),
            );
        }
    }
    // Caption panel and divider.
    let g = group(
        app,
        f,
        row,
        "CaptionGroup",
        "Caption panel and divider bevel",
        "alLeft",
        COL3,
        NEXT,
    );
    set(app, g, "Width", int(W3));
    let cap = add(
        app,
        f,
        g,
        "CaptionPanel",
        "CaptionPanel1",
        &at(
            GX,
            GY,
            w,
            112,
            &[
                ("Caption", text("Caption panel")),
                ("OnButtonClick", event("CaptionPanel1ButtonClick")),
            ],
        ),
    );
    add(
        app,
        f,
        cap,
        "Label",
        "CaptionLabel",
        &at(
            10,
            10,
            w - 24,
            34,
            &[
                (
                    "Caption",
                    text("A panel with a title bar. Its close button hides it."),
                ),
                ("WordWrap", yes()),
            ],
        ),
    );
    let y = GY + 112 + 8;
    add(
        app,
        f,
        g,
        "Button",
        "ShowCaptionPanelButton",
        &at(
            GX,
            y,
            140,
            BH,
            &[
                ("Caption", text("&Show it again")),
                ("OnClick", event("ShowCaptionPanelButtonClick")),
            ],
        ),
    );
    let y = y + BH + 16;
    add(
        app,
        f,
        g,
        "DividerBevel",
        "DividerBevel1",
        &at(GX, y, w, 17, &[("Caption", text("A divider bevel"))]),
    );
    add(
        app,
        f,
        g,
        "Label",
        "DividerLabel",
        &at(
            GX,
            y + 25,
            w,
            34,
            &[
                (
                    "Caption",
                    text("A captioned line between the parts of a form."),
                ),
                ("WordWrap", yes()),
            ],
        ),
    );
    // Control list.
    let g = group(
        app,
        f,
        row,
        "ControlListGroup",
        "Control list (50 rows, one template)",
        "alClient",
        0,
        LAST,
    );
    let list = add(
        app,
        f,
        g,
        "ControlList",
        "ControlList1",
        &al(
            "alClient",
            0,
            FILL,
            &[
                ("ItemCount", int(50)),
                ("ItemHeight", int(28)),
                ("OnBeforeDrawItem", event("ControlList1BeforeDrawItem")),
            ],
        ),
    );
    add(
        app,
        f,
        list,
        "Label",
        "ItemLabel",
        &at(8, 6, 200, 15, &[("Caption", text("Row"))]),
    );
}

fn navigation_page(app: &mut App, f: ComponentId, pages: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "NavigationPage",
        "Ways to move between pages: tab bars and sets, a navigation pane, a page list with its tree, and a wizard.",
    );
    let w = W2 - INNER;
    let row = strip(
        app,
        f,
        p,
        "NavigationTopRow",
        "alTop",
        gh(GY + 28 + 8 + 15) + M,
    );
    let g = group(app, f, row, "TabBarGroup", "Tab bar", "alLeft", COL2, NEXT);
    set(app, g, "Width", int(W2));
    add(
        app,
        f,
        g,
        "TabBar",
        "TabBar1",
        &at(
            GX,
            GY,
            w,
            28,
            &[
                ("Tabs", captions("Caption", &["Home", "Insert", "View"])),
                ("TabIndex", int(0)),
                ("OnChange", event("TabBar1Change")),
            ],
        ),
    );
    label(
        app,
        f,
        g,
        "TabBarLabel",
        "The Home tab is chosen.",
        GX,
        GY + 36,
        w,
    );
    let g = group(app, f, row, "TabSetGroup", "Tab set", "alClient", 0, LAST);
    add(
        app,
        f,
        g,
        "TabSet",
        "TabSet1",
        &al(
            "alTop",
            24,
            TOPROW,
            &[
                ("Tabs", lines(&["Sheet1", "Sheet2", "Sheet3"])),
                ("TabIndex", int(0)),
                ("OnChange", event("TabSet1Change")),
            ],
        ),
    );
    label(
        app,
        f,
        g,
        "TabSetLabel",
        "Sheet1 is chosen.",
        GX,
        GY + 36,
        w,
    );
    let row = strip(app, f, p, "NavigationBottomRow", "alClient", 0);
    let g = group(
        app,
        f,
        row,
        "NavPaneGroup",
        "Navigation pane",
        "alLeft",
        M + 200,
        NEXT,
    );
    set(app, g, "Width", int(200));
    let nav = add(
        app,
        f,
        g,
        "NavigationPane",
        "NavigationPane1",
        &al(
            "alClient",
            0,
            FILL,
            &[("OnChange", event("NavigationPane1Change"))],
        ),
    );
    for (i, caption) in ["Mail", "Calendar", "Contacts"].iter().enumerate() {
        let np = add(
            app,
            f,
            nav,
            "NavPanePage",
            &format!("NavPanePage{}", i + 1),
            &[("Caption", text(caption))],
        );
        add(
            app,
            f,
            np,
            "Label",
            &format!("NavLabel{}", i + 1),
            &at(
                10,
                10,
                160,
                15,
                &[("Caption", text(&format!("The {caption} page")))],
            ),
        );
    }
    let g = group(
        app,
        f,
        row,
        "PageListGroup",
        "Page list and its tree",
        "alLeft",
        M + 240,
        NEXT,
    );
    set(app, g, "Width", int(240));
    let tree = add(
        app,
        f,
        g,
        "PageListTreeView",
        "PageListTreeView1",
        &al("alTop", 96, TOPROW, &[]),
    );
    let plist = add(
        app,
        f,
        g,
        "PageList",
        "PageList1",
        &al(
            "alClient",
            0,
            FILL,
            &[("OnChange", event("PageList1Change"))],
        ),
    );
    for (i, caption) in ["Environment", "Environment\\Fonts", "Editor"]
        .iter()
        .enumerate()
    {
        let pg = add(
            app,
            f,
            plist,
            "Page",
            &format!("SettingsPage{}", i + 1),
            &[("Caption", text(caption))],
        );
        add(
            app,
            f,
            pg,
            "Label",
            &format!("SettingsLabel{}", i + 1),
            &at(
                10,
                10,
                if i == 1 { 224 } else { 220 },
                15,
                &[("Caption", text(&format!("Settings: {caption}")))],
            ),
        );
    }
    set(app, tree, "PageList", Value::Ref(Some(plist)));
    let g = group(app, f, row, "WizardGroup", "Wizard", "alClient", 0, LAST);
    let wizard = add(
        app,
        f,
        g,
        "Wizard",
        "Wizard1",
        &al(
            "alClient",
            0,
            FILL,
            &[("OnFinishButtonClick", event("Wizard1FinishButtonClick"))],
        ),
    );
    for (i, (caption, body)) in [
        ("Welcome", "This wizard takes three steps. Press Next."),
        ("Options", "A page for choices. Next again."),
        ("Done", "The last page: Finish ends the wizard."),
    ]
    .iter()
    .enumerate()
    {
        let wp = add(
            app,
            f,
            wizard,
            "WizardPage",
            &format!("WizardPage{}", i + 1),
            &[("Caption", text(caption))],
        );
        add(
            app,
            f,
            wp,
            "Label",
            &format!("WizardLabel{}", i + 1),
            &at(
                12,
                12,
                260,
                34,
                &[("Caption", text(body)), ("WordWrap", yes())],
            ),
        );
    }
}

fn command_page(app: &mut App, f: ComponentId, pages: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "CommandPage",
        "Panels of commands: a button group, category buttons, the buttons a dialog needs, and a panel that holds another form.",
    );
    let w = W2 - INNER;
    let row = strip(app, f, p, "CommandTopRow", "alTop", gh(GY + 64) + M);
    let g = group(
        app,
        f,
        row,
        "ButtonGroupGroup",
        "Button group",
        "alLeft",
        COL2,
        NEXT,
    );
    set(app, g, "Width", int(W2));
    add(
        app,
        f,
        g,
        "ButtonGroup",
        "ButtonGroup1",
        &at(
            GX,
            GY,
            w,
            64,
            &[
                ("ButtonWidth", int(96)),
                ("ButtonHeight", int(30)),
                (
                    "Items",
                    captions(
                        "Caption",
                        &[
                            "Cut",
                            "Copy",
                            "Paste",
                            "Undo",
                            "Redo",
                            "Delete",
                            "Select all",
                            "Find",
                        ],
                    ),
                ),
                ("OnButtonClicked", event("ButtonGroup1ButtonClicked")),
            ],
        ),
    );
    let g = group(
        app,
        f,
        row,
        "ButtonPanelGroup",
        "Button panel (a dialog's buttons)",
        "alClient",
        0,
        LAST,
    );
    label(
        app,
        f,
        g,
        "ButtonPanelLabel",
        "The buttons a dialog needs, in the platform's order:",
        GX,
        GY,
        w,
    );
    add(
        app,
        f,
        g,
        "ButtonPanel",
        "ButtonPanel1",
        &[
            ("Align", ident("alBottom")),
            ("OnButtonClick", event("ButtonPanel1ButtonClick")),
        ],
    );
    let row = strip(app, f, p, "CommandBottomRow", "alClient", 0);
    let g = group(
        app,
        f,
        row,
        "CategoryButtonsGroup",
        "Category buttons",
        "alLeft",
        COL2,
        NEXT,
    );
    set(app, g, "Width", int(W2));
    add(
        app,
        f,
        g,
        "CategoryButtons",
        "CategoryButtons1",
        &al(
            "alClient",
            0,
            FILL,
            &[
                ("ButtonWidth", int(w - 24)),
                (
                    "Categories",
                    lines(&[
                        "Files",
                        "  New",
                        "  Open",
                        "  Save",
                        "Edit",
                        "  Find",
                        "  Replace",
                        "View",
                        "  Zoom in",
                        "  Zoom out",
                    ]),
                ),
                ("OnButtonClicked", event("CategoryButtons1ButtonClicked")),
            ],
        ),
    );
    let g = group(
        app,
        f,
        row,
        "EmbeddedGroup",
        "Embedded form panel",
        "alClient",
        0,
        LAST,
    );
    add(
        app,
        f,
        g,
        "EmbeddedFormPanel",
        "EmbeddedFormPanel1",
        &al(
            "alClient",
            0,
            FILL,
            &[(
                "Caption",
                text("A form is shown here at run time (EmbeddedFormPanel.Form)"),
            )],
        ),
    );
}

fn dialogs_page(app: &mut App, f: ComponentId, pages: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "DialogsPage",
        "Every dialog, a button each. What a dialog answers shows on the right; find, replace and font work on the memo.",
    );
    // (class, component, caption, handler)
    type Dlg = (&'static str, &'static str, &'static str, &'static str);
    let columns: [&[(&str, &str, &[Dlg])]; 2] = [
        &[
            (
                "FileDialogGroup",
                "Files and folders",
                &[
                    ("OpenDialog", "OpenDialog1", "&Open...", "OpenButtonClick"),
                    (
                        "SaveDialog",
                        "SaveDialog1",
                        "&Save as...",
                        "SaveButtonClick",
                    ),
                    (
                        "SelectDirectoryDialog",
                        "SelectDirectoryDialog1",
                        "Choose a fol&der...",
                        "FolderButtonClick",
                    ),
                ],
            ),
            (
                "TextDialogGroup",
                "Color, font and text",
                &[
                    (
                        "ColorDialog",
                        "ColorDialog1",
                        "&Color...",
                        "ColorButtonClick",
                    ),
                    ("FontDialog", "FontDialog1", "&Font...", "FontButtonClick"),
                    ("FindDialog", "FindDialog1", "F&ind...", "FindButtonClick"),
                    (
                        "ReplaceDialog",
                        "ReplaceDialog1",
                        "&Replace...",
                        "ReplaceButtonClick",
                    ),
                ],
            ),
            (
                "PrintDialogGroup",
                "Printing",
                &[
                    (
                        "PrintDialog",
                        "PrintDialog1",
                        "&Print...",
                        "PrintButtonClick",
                    ),
                    (
                        "PrinterSetupDialog",
                        "PrinterSetupDialog1",
                        "Printer se&tup...",
                        "PrinterSetupButtonClick",
                    ),
                    (
                        "PageSetupDialog",
                        "PageSetupDialog1",
                        "Pa&ge setup...",
                        "PageSetupButtonClick",
                    ),
                    ("", "", "Print pre&view...", "PreviewButtonClick"),
                    (
                        "PrintDocument",
                        "PrintDocument1",
                        "Print the &memo (PrintDocument)...",
                        "PrintDocButtonClick",
                    ),
                ],
            ),
        ],
        &[
            (
                "MessageDialogGroup",
                "Messages and questions",
                &[
                    ("", "", "&Message, then input...", "MessageButtonClick"),
                    (
                        "TaskDialog",
                        "TaskDialog1",
                        "Tas&k dialog...",
                        "TaskButtonClick",
                    ),
                    (
                        "DSADialog",
                        "DSADialog1",
                        "Don't show a&gain...",
                        "DSAButtonClick",
                    ),
                    (
                        "LoginDialog",
                        "LoginDialog1",
                        "&Login...",
                        "LoginButtonClick",
                    ),
                ],
            ),
            (
                "PickerDialogGroup",
                "Pickers and progress",
                &[
                    (
                        "CalendarDialog",
                        "CalendarDialog1",
                        "C&alendar...",
                        "CalendarButtonClick",
                    ),
                    (
                        "CalculatorDialog",
                        "CalculatorDialog1",
                        "Calc&ulator...",
                        "CalculatorButtonClick",
                    ),
                    (
                        "DualListDialog",
                        "DualListDialog1",
                        "Dual &list...",
                        "DualListButtonClick",
                    ),
                    (
                        "ProgressDialog",
                        "ProgressDialog1",
                        "Pro&gress...",
                        "ProgressButtonClick",
                    ),
                ],
            ),
        ],
    ];
    let w = W3 - INNER;
    for (c, groups) in columns.iter().enumerate() {
        let col = strip(
            app,
            f,
            p,
            &format!("DialogsColumn{}", c + 1),
            "alLeft",
            COL3,
        );
        for (gname, caption, dlgs) in groups.iter() {
            let n = dlgs.len() as i64;
            let g = group(
                app,
                f,
                col,
                gname,
                caption,
                "alTop",
                gh(GY + n * (BH + 8) - 8),
                NEXT,
            );
            for (i, (class, name, caption, handler)) in dlgs.iter().enumerate() {
                if !class.is_empty() {
                    add(app, f, f, class, name, &[]);
                }
                let bname = format!(
                    "{}Button",
                    if name.is_empty() {
                        handler.trim_end_matches("ButtonClick")
                    } else {
                        name.trim_end_matches('1')
                    }
                );
                add(
                    app,
                    f,
                    g,
                    "Button",
                    &bname,
                    &at(
                        GX,
                        GY + i as i64 * (BH + 8),
                        w,
                        BH,
                        &[("Caption", text(caption)), ("OnClick", event(handler))],
                    ),
                );
            }
        }
    }
    let dsa = app.find_component(f, "DSADialog1").unwrap();
    set(
        app,
        dsa,
        "Text",
        text("A message with a \"Do not show this message again\" check box."),
    );
    set(app, dsa, "DialogID", text("GalleryTip"));
    let pd = app.find_component(f, "ProgressDialog1").unwrap();
    set(app, pd, "Text", text("Counting to a hundred..."));
    set(app, pd, "OnProgress", event("ProgressDialog1Progress"));
    let dl = app.find_component(f, "DualListDialog1").unwrap();
    set(
        app,
        dl,
        "List1",
        lines(&["Apples", "Bananas", "Cherries", "Dates"]),
    );
    let td = app.find_component(f, "TaskDialog1").unwrap();
    set(app, td, "Caption", text("CCL Gallery"));
    let fd = app.find_component(f, "FindDialog1").unwrap();
    set(app, fd, "OnFind", event("FindDialog1Find"));
    let rd = app.find_component(f, "ReplaceDialog1").unwrap();
    set(app, rd, "OnReplace", event("ReplaceDialog1Replace"));
    let pdoc = app.find_component(f, "PrintDocument1").unwrap();
    set(app, pdoc, "DocumentName", text("CCL Gallery"));
    set(app, pdoc, "HeaderText", text("[Title]||[Date]"));
    set(app, pdoc, "FooterText", text("|Page [Page] of [Pages]|"));
    let pdlg = app.find_component(f, "PrintDialog1");
    set(app, pdoc, "PrintDialog", Value::Ref(pdlg));
    // The answers.
    let g = group(
        app,
        f,
        p,
        "ResultGroup",
        "What the dialogs answer",
        "alClient",
        0,
        LAST,
    );
    add(
        app,
        f,
        g,
        "Label",
        "DialogResult",
        &al(
            "alTop",
            51,
            TOPROW,
            &[
                ("Caption", text("Press a button: the answer shows here.")),
                ("WordWrap", yes()),
                ("Font.Style", Value::Set(vec!["fsBold".into()])),
            ],
        ),
    );
    let memo = add(
        app,
        f,
        g,
        "Memo",
        "DialogMemo",
        &al(
            "alClient",
            0,
            FILL,
            &[
                (
                    "Lines",
                    lines(&[
                        "The find and replace dialogs work on this text.",
                        "",
                        "Find a word, replace it, or all of them.",
                        "",
                        "The font dialog sets this memo's font.",
                    ]),
                ),
                ("ScrollBars", ident("ssVertical")),
            ],
        ),
    );
    // The print document prints (and previews) the memo.
    set(app, pdoc, "Source", Value::Ref(Some(memo)));
}

fn system_page(app: &mut App, f: ComponentId, pages: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "SystemPage",
        "Timers, the tray icon and notifications, and the components that work without a face: listed below with what they do.",
    );
    let w = W2 - INNER;
    add(
        app,
        f,
        f,
        "Timer",
        "Timer1",
        &[("Interval", int(1000)), ("OnTimer", event("Timer1Timer"))],
    );
    add(
        app,
        f,
        f,
        "IdleTimer",
        "IdleTimer1",
        &[
            ("Interval", int(3000)),
            ("OnTimer", event("IdleTimer1Timer")),
        ],
    );
    let row = strip(app, f, p, "SystemTopRow", "alTop", gh(GY + 28 + 8 + 15) + M);
    let g = group(app, f, row, "TimerGroup", "Timer", "alLeft", COL2, NEXT);
    set(app, g, "Width", int(W2));
    add(
        app,
        f,
        g,
        "Label",
        "ClockLabel",
        &at(
            GX,
            GY,
            w,
            28,
            &[
                ("Caption", text("The timer shows the time here")),
                ("Font.Size", int(15)),
                ("Font.Color", rgb(0, 84, 153)),
            ],
        ),
    );
    label(
        app,
        f,
        g,
        "IdleLabel",
        "An idle timer reports here after 3 s of quiet.",
        GX,
        GY + 36,
        w,
    );
    add(
        app,
        f,
        f,
        "TrayIcon",
        "TrayIcon1",
        &[
            ("BalloonTitle", text("CCL Gallery")),
            ("BalloonHint", text("Hello from the tray")),
        ],
    );
    add(
        app,
        f,
        f,
        "BalloonHint",
        "BalloonHint1",
        &[
            ("Title", text("A balloon hint")),
            (
                "Description",
                text("It points at the button that showed it."),
            ),
        ],
    );
    add(
        app,
        f,
        f,
        "DesktopAlert",
        "DesktopAlert1",
        &[
            ("HeaderText", text("CCL Gallery")),
            (
                "MessageText",
                text("A desktop alert, in the corner of the screen."),
            ),
        ],
    );
    add(
        app,
        f,
        f,
        "PopupNotifier",
        "PopupNotifier1",
        &[
            ("Title", text("CCL Gallery")),
            ("Text", text("A popup notifier.")),
        ],
    );
    let g = group(
        app,
        f,
        row,
        "NotifyGroup",
        "Tray icon and notifications",
        "alClient",
        0,
        LAST,
    );
    add(
        app,
        f,
        g,
        "CheckBox",
        "TrayCheck",
        &at(
            GX,
            GY,
            w,
            19,
            &[
                ("Caption", text("Show the tray icon (with a balloon)")),
                ("OnChange", event("TrayCheckChange")),
            ],
        ),
    );
    add(
        app,
        f,
        f,
        "Toast",
        "Toast1",
        &[
            ("Title", text("CCL Gallery")),
            ("Text", text("A native notification, from the system.")),
            ("OnActivated", event("Toast1Activated")),
        ],
    );
    let bw = (w - 24) / 4;
    for (i, (name, caption, handler)) in [
        ("BalloonButton", "&Balloon hint", "BalloonButtonClick"),
        ("AlertButton", "&Desktop alert", "AlertButtonClick"),
        ("NotifierButton", "&Popup notifier", "NotifierButtonClick"),
        ("ToastButton", "&Toast", "ToastButtonClick"),
    ]
    .into_iter()
    .enumerate()
    {
        add(
            app,
            f,
            g,
            "Button",
            name,
            &at(
                GX + i as i64 * (bw + 8),
                GY + 26,
                bw,
                BH,
                &[("Caption", text(caption)), ("OnClick", event(handler))],
            ),
        );
    }
    add(
        app,
        f,
        f,
        "ApplicationEvents",
        "ApplicationEvents1",
        &[("OnActivate", event("ApplicationEvents1Activate"))],
    );
    add(
        app,
        f,
        f,
        "ApplicationProperties",
        "ApplicationProperties1",
        &[("Title", text("CCL Gallery"))],
    );
    add(
        app,
        f,
        f,
        "ClipboardMonitor",
        "ClipboardMonitor1",
        &[("OnChange", event("ClipboardMonitor1Change"))],
    );
    add(app, f, f, "Thread", "Thread1", &[]);
    add(
        app,
        f,
        f,
        "Process",
        "Process1",
        &[("Executable", text(if cfg!(windows) { "cmd" } else { "sh" }))],
    );
    add(app, f, f, "ChangeNotify", "ChangeNotify1", &[]);
    add(
        app,
        f,
        f,
        "AppInstances",
        "AppInstances1",
        &[("Active", Value::Bool(false))],
    );
    add(app, f, f, "MRUManager", "MRUManager1", &[]);
    add(app, f, f, "SearchFiles", "SearchFiles1", &[]);
    add(
        app,
        f,
        f,
        "StrHolder",
        "StrHolder1",
        &[(
            "Strings",
            lines(&["A string holder keeps text in the form."]),
        )],
    );
    add(app, f, f, "MultiStringHolder", "MultiStringHolder1", &[]);
    add(
        app,
        f,
        f,
        "UndoStack",
        "UndoStack1",
        &[("UndoLimit", int(100))],
    );
    add(
        app,
        f,
        f,
        "AppSettings",
        "AppSettings1",
        &[
            ("AppName", text("CCL Gallery")),
            ("AutoLoad", Value::Bool(false)),
            ("AutoSave", Value::Bool(false)),
        ],
    );
    add(app, f, f, "AppLifecycle", "AppLifecycle1", &[]);
    let name_edit = app
        .find_component(f, "NameEdit")
        .map(|_| {
            vec![vec![
                ("Control".to_string(), text("NameEdit")),
                (
                    "HelpString".to_string(),
                    text("Type a name: the Greet button says hello to it."),
                ),
            ]]
        })
        .unwrap_or_default();
    add(
        app,
        f,
        f,
        "HelpProvider",
        "HelpProvider1",
        &[("Items", Value::Items(name_edit))],
    );
    let g = group(
        app,
        f,
        p,
        "ServicesGroup",
        "Components without a face, on this form",
        "alClient",
        0,
        LAST,
    );
    let bar = add(
        app,
        f,
        g,
        "ProgressBar",
        "AnimatedBar",
        &al("alTop", 14, TOPROW, &[("Max", int(100))]),
    );
    add(
        app,
        f,
        f,
        "Animator",
        "Animator1",
        &[
            ("Target", Value::Ref(Some(bar))),
            ("PropertyName", text("Position")),
            ("From", Value::Float(0.0)),
            ("To", Value::Float(100.0)),
            ("Duration", int(2000)),
            ("Easing", ident("etSineInOut")),
            ("Loop", yes()),
            ("AutoReverse", yes()),
            ("Active", yes()),
        ],
    );
    add(
        app,
        f,
        g,
        "ListView",
        "ServicesList",
        &al(
            "alClient",
            0,
            FILL,
            &[
                ("ViewStyle", ident("vsReport")),
                ("RowSelect", yes()),
                (
                    "Columns",
                    Value::Items(vec![
                        vec![
                            ("Caption".into(), text("Component")),
                            ("Width".into(), int(250)),
                        ],
                        vec![
                            ("Caption".into(), text("What it does here")),
                            ("Width".into(), int(540)),
                        ],
                    ]),
                ),
                ("Items", lines(SERVICES)),
            ],
        ),
    );
}

const SERVICES: &[&str] = &[
    "Timer1 (Timer)\tTicks every second: the clock above",
    "IdleTimer1 (IdleTimer)\tFires after three seconds without input",
    "TrayIcon1 (TrayIcon)\tAn icon in the notification area, with a balloon",
    "BalloonHint1 (BalloonHint)\tA hint balloon pointing at a control",
    "DesktopAlert1 (DesktopAlert)\tA message that slides in at the corner of the screen",
    "PopupNotifier1 (PopupNotifier)\tA small notification window",
    "ApplicationEvents1 (ApplicationEvents)\tThe application's events: activation reports in the status bar",
    "ApplicationProperties1 (ApplicationProperties)\tThe application's title and hint settings",
    "ClipboardMonitor1 (ClipboardMonitor)\tReports when the clipboard changes (copy something)",
    "Thread1 (Thread)\tRuns work off the user interface thread",
    "Process1 (Process)\tStarts and talks to another program",
    "ChangeNotify1 (ChangeNotify)\tWatches folders for changes",
    "AppInstances1 (AppInstances)\tKeeps the program to one instance (off here)",
    "MRUManager1 (MRUManager)\tA list of recently used files",
    "SearchFiles1 (SearchFiles)\tFinds files by pattern",
    "StrHolder1 (StrHolder)\tKeeps text in the form",
    "MultiStringHolder1 (MultiStringHolder)\tKeeps named texts in the form",
    "Toast1 (Toast)\tA native notification (the Toast button above)",
    "UndoStack1 (UndoStack)\tUndo and redo of commands and property changes",
    "AppSettings1 (AppSettings)\tTyped settings in the user's config folder (not saved here)",
    "AppLifecycle1 (AppLifecycle)\tRestart, restart after a crash, the panic dialog",
    "HelpProvider1 (HelpProvider)\tF1 help: press F1 in the name edit on the Standard page",
    "Animator1 (Animator)\tMoves the bar above back and forth",
];

fn validation_page(app: &mut App, f: ComponentId, pages: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "ValidationPage",
        "Validators check edits when you press Validate, an error indicator marks the bad ones; storage components keep settings; a property grid edits a control.",
    );
    let w = W2 - INNER;
    let lw = 120;
    let cx = GX + lw + 24;
    let cw = w - lw - 8;
    let rows = 4;
    let bottom = GY + rows * ROW + BH + 12 + 51;
    let row = strip(app, f, p, "ValidationRow", "alTop", gh(bottom) + M);
    let g = group(
        app,
        f,
        row,
        "ValidatorGroup",
        "Validators",
        "alLeft",
        COL2,
        NEXT,
    );
    set(app, g, "Width", int(W2 + 12));
    for (i, (lname, caption, ename, value)) in [
        ("AgeLabel", "Age (18 to 120):", "AgeEdit", ""),
        ("EmailLabel", "E-mail:", "EmailEdit", ""),
        ("RepeatLabel", "E-mail again:", "EmailAgainEdit", ""),
        ("EvenLabel", "An even number:", "EvenEdit", "4"),
    ]
    .iter()
    .enumerate()
    {
        let y = GY + i as i64 * ROW;
        label(app, f, g, lname, caption, GX, y + 4, [136, lw, lw, 128][i]);
        add(
            app,
            f,
            g,
            "Edit",
            ename,
            &at(cx, y, cw, EH, &[("Text", text(value))]),
        );
    }
    let y = GY + rows * ROW;
    add(
        app,
        f,
        g,
        "Button",
        "ValidateButton",
        &at(
            cx,
            y,
            96,
            BH,
            &[
                ("Caption", text("&Validate")),
                ("OnClick", event("ValidateButtonClick")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "Label",
        "ValidationLabel",
        &at(
            GX,
            y + BH + 12,
            w,
            51,
            &[
                ("Caption", text("Fill in the edits and press Validate.")),
                ("WordWrap", yes()),
            ],
        ),
    );
    let summary = add(app, f, f, "ValidationSummary", "ValidationSummary1", &[]);
    let indicator = add(app, f, f, "ErrorIndicator", "ErrorIndicator1", &[]);
    let validators = add(
        app,
        f,
        f,
        "Validators",
        "Validators1",
        &[
            ("ValidationSummary", Value::Ref(Some(summary))),
            ("ErrorIndicator", Value::Ref(Some(indicator))),
        ],
    );
    let age = app.find_component(f, "AgeEdit");
    let required = add(
        app,
        f,
        f,
        "RequiredFieldValidator",
        "AgeRequired",
        &[
            ("ControlToValidate", Value::Ref(age)),
            ("PropertyToValidate", text("Text")),
            ("ErrorMessage", text("Give an age.")),
        ],
    );
    let range = add(
        app,
        f,
        f,
        "RangeValidator",
        "AgeRange",
        &[
            ("ControlToValidate", Value::Ref(age)),
            ("PropertyToValidate", text("Text")),
            ("ErrorMessage", text("The age is 18 to 120.")),
            ("MinimumValue", text("18")),
            ("MaximumValue", text("120")),
        ],
    );
    let email = app.find_component(f, "EmailEdit");
    let pattern = add(
        app,
        f,
        f,
        "RegularExpressionValidator",
        "EmailPattern",
        &[
            ("ControlToValidate", Value::Ref(email)),
            ("PropertyToValidate", text("Text")),
            ("ErrorMessage", text("That is not an e-mail address.")),
            (
                "ValidationExpression",
                text(r"^[^@\s]+@[^@\s]+\.[a-z]{2,}$"),
            ),
        ],
    );
    let even = app.find_component(f, "EvenEdit");
    let custom = add(
        app,
        f,
        f,
        "CustomValidator",
        "EvenCheck",
        &[
            ("ControlToValidate", Value::Ref(even)),
            ("PropertyToValidate", text("Text")),
            ("ErrorMessage", text("The number is odd.")),
            ("OnValidate", event("EvenCheckValidate")),
        ],
    );
    let again = app.find_component(f, "EmailAgainEdit");
    let compare = add(
        app,
        f,
        f,
        "ControlsCompareValidator",
        "EmailRepeated",
        &[
            ("ControlToValidate", Value::Ref(again)),
            ("CompareToControl", Value::Ref(email)),
            ("ErrorMessage", text("The e-mail addresses differ.")),
        ],
    );
    let not_zero = add(
        app,
        f,
        f,
        "CompareValidator",
        "EvenNotZero",
        &[
            ("ControlToValidate", Value::Ref(even)),
            ("ValueToCompare", text("0")),
            ("Operator", ident("vcoNotEqual")),
            ("ErrorMessage", text("Zero is not allowed.")),
        ],
    );
    for v in [required, range, pattern, custom, compare, not_zero] {
        app.with_taken_as::<ccl::extra::Validators, _>(validators, |app, l| l.insert(app, v));
    }
    // Storage.
    add(
        app,
        f,
        f,
        "IniFileStorage",
        "IniFileStorage1",
        &[("Root", text("ccl-gallery"))],
    );
    add(
        app,
        f,
        f,
        "XMLStorage",
        "XMLStorage1",
        &[("Root", text("ccl-gallery"))],
    );
    add(
        app,
        f,
        f,
        "JSONStorage",
        "JSONStorage1",
        &[("Root", text("ccl-gallery"))],
    );
    let storage = add(
        app,
        f,
        f,
        "AppStorage",
        "AppStorage1",
        &[("Root", text("ccl-gallery"))],
    );
    add(
        app,
        f,
        f,
        "FormStorage",
        "FormStorage1",
        &[
            ("AppStorage", Value::Ref(Some(storage))),
            ("AppStoragePath", text("Gallery")),
        ],
    );
    let g = group(app, f, row, "StorageGroup", "Storage", "alClient", 0, LAST);
    add(
        app,
        f,
        g,
        "Label",
        "StorageLabel",
        &al(
            "alClient",
            0,
            FILL,
            &[
                (
                    "Caption",
                    text(
                        "AppStorage keeps settings under a root, in the registry or a file; IniFileStorage, XMLStorage and JSONStorage keep them in an INI, XML or JSON file. FormStorage stores a form's place and size through an AppStorage: move or resize the gallery and it opens there next time.",
                    ),
                ),
                ("WordWrap", yes()),
            ],
        ),
    );
    // A property grid on the age edit: change its properties live.
    // The errors of the last validations (focus leaving an edit), listed;
    // a click on one goes to its edit.
    let g = group(
        app,
        f,
        p,
        "ErrorListGroup",
        "Validation errors",
        "alRight",
        W2 + M,
        LAST,
    );
    set(app, g, "Width", int(W2));
    add(
        app,
        f,
        g,
        "ValidationSummaryList",
        "ValidationSummaryList1",
        &al("alClient", 0, FILL, &[]),
    );
    let g = group(
        app,
        f,
        p,
        "PropertyGridGroup",
        "Property grid (the age edit's properties)",
        "alClient",
        0,
        NEXT,
    );
    let age = app.find_component(f, "AgeEdit");
    add(
        app,
        f,
        g,
        "PropertyGrid",
        "PropertyGrid1",
        &al("alClient", 0, FILL, &[("SelectedObject", Value::Ref(age))]),
    );
}

fn data_page(app: &mut App, f: ComponentId, pages: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "DataPage",
        "A CSV file in a data-aware grid with a navigator; the controls on the right follow the current record.",
    );
    let ds = add(app, f, f, "CSVDataSet", "People", &[("HasHeader", yes())]);
    let src = add(
        app,
        f,
        f,
        "DataSource",
        "PeopleSource",
        &[("DataSet", Value::Ref(Some(ds)))],
    );
    let fields = add(app, f, f, "MemDataSet", "FieldList", &[]);
    let field_src = add(
        app,
        f,
        f,
        "DataSource",
        "FieldListSource",
        &[("DataSet", Value::Ref(Some(fields)))],
    );
    add(
        app,
        f,
        f,
        "DataSetExporter",
        "DataSetExporter1",
        &[("DataSet", Value::Ref(Some(ds)))],
    );
    // Object binding: a list of view models (set in code) as a binding
    // source, a dataset over it for data-aware controls, and a binding of
    // one property to a control.
    let objects = add(app, f, f, "BindingSource", "PeopleObjects", &[]);
    add(
        app,
        f,
        f,
        "ObjectDataSet",
        "PeopleObjectSet",
        &[("BindingSource", Value::Ref(Some(objects)))],
    );
    add(
        app,
        f,
        f,
        "Binding",
        "NameBinding",
        &[
            ("Source", Value::Ref(Some(objects))),
            ("SourcePath", text("Name")),
        ],
    );
    add(app, f, f, "ListBinding", "PeopleListBinding", &[]);
    let w2 = 288;
    let w = w2 - INNER;
    let g = group(
        app,
        f,
        p,
        "DataControlGroup",
        "The current record",
        "alRight",
        w2 + 2 * M,
        LAST,
    );
    set(app, g, "Width", int(w2));
    label(
        app,
        f,
        g,
        "DataEditLabel",
        "Name (a data-aware edit):",
        GX,
        GY,
        w,
    );
    add(
        app,
        f,
        g,
        "Edit",
        "DataEdit",
        &at(
            GX,
            GY + 20,
            w,
            EH,
            &[
                ("DataSource", Value::Ref(Some(src))),
                ("DataField", text("Name")),
            ],
        ),
    );
    let y = GY + 20 + EH + 12;
    label(
        app,
        f,
        g,
        "LookupLabel",
        "Field (a lookup combo box):",
        GX,
        y,
        w,
    );
    add(
        app,
        f,
        g,
        "DBLookupComboBox",
        "DBLookupComboBox1",
        &at(
            GX,
            y + 20,
            w,
            EH,
            &[
                ("DataSource", Value::Ref(Some(src))),
                ("DataField", text("Field")),
                ("ListSource", Value::Ref(Some(field_src))),
                ("KeyField", text("Field")),
                ("ListField", text("Field")),
            ],
        ),
    );
    let y = y + 20 + EH + 12;
    label(
        app,
        f,
        g,
        "LookupListLabel",
        "Field (a lookup list box):",
        GX,
        y,
        w,
    );
    add(
        app,
        f,
        g,
        "DBLookupListBox",
        "DBLookupListBox1",
        &at(
            GX,
            y + 20,
            w,
            112,
            &[
                ("DataSource", Value::Ref(Some(src))),
                ("DataField", text("Field")),
                ("ListSource", Value::Ref(Some(field_src))),
                ("KeyField", text("Field")),
                ("ListField", text("Field")),
            ],
        ),
    );
    let y = y + 20 + 112 + 12;
    label(
        app,
        f,
        g,
        "RadioFieldLabel",
        "Field (a data-aware radio group):",
        GX,
        y,
        w + 8,
    );
    add(
        app,
        f,
        g,
        "DBRadioGroup",
        "DBRadioGroup1",
        &at(
            GX,
            y + 20,
            w,
            120,
            &[
                ("Items", lines(FIELDS)),
                ("Values", lines(FIELDS)),
                ("DataSource", Value::Ref(Some(src))),
                ("DataField", text("Field")),
            ],
        ),
    );
    let g = group(
        app,
        f,
        p,
        "GridGroup",
        "People (a CSV file)",
        "alClient",
        0,
        NEXT,
    );
    let top = strip(app, f, g, "NavigatorRow", "alTop", BH);
    set(app, top, "BorderSpacing.Left", int(8));
    set(app, top, "BorderSpacing.Top", int(GY));
    set(app, top, "BorderSpacing.Right", int(8));
    add(
        app,
        f,
        top,
        "DBNavigator",
        "DBNavigator1",
        &at(0, 0, 260, BH, &[("DataSource", Value::Ref(Some(src)))]),
    );
    add(
        app,
        f,
        g,
        "DBGrid",
        "DBGrid1",
        &al(
            "alClient",
            0,
            FILL,
            &[("DataSource", Value::Ref(Some(src)))],
        ),
    );
}

/// LiveBindings on native controls: `Binding`s of any property to another
/// control or to a dataset's fields, a template, and `ListBinding`s that
/// fill a list box and a list view.  Nothing here is data-aware: the
/// controls are the plain ones of the palette.
fn bindings_page(app: &mut App, f: ComponentId, pages: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "BindingsPage",
        "Bindings tie any property of a plain control to another control or to a dataset's fields; list bindings fill lists. No event handlers.",
    );
    let products = add(app, f, f, "MemDataSet", "Products", &[]);
    let src = add(
        app,
        f,
        f,
        "DataSource",
        "ProductsSource",
        &[("DataSet", Value::Ref(Some(products)))],
    );
    let w = W2 - INNER;
    let lw = 70;
    let cx = GX + lw + 18;
    let cw = w - lw - 18;
    let bottom = GY + BH + 8 + 3 * ROW + 27 + 34;
    let row = strip(app, f, p, "BindingsRow", "alTop", gh(bottom) + M);
    // Any property of any control: a track bar drives a label, a progress
    // bar, and a check box its Enabled.
    let g = group(
        app,
        f,
        row,
        "AnyPropertyGroup",
        "Any property of any control",
        "alLeft",
        COL2,
        NEXT,
    );
    set(app, g, "Width", int(W2));
    label(
        app,
        f,
        g,
        "VolumeTrackLabel",
        "Track bar (drag it):",
        GX,
        GY,
        w,
    );
    let track = add(
        app,
        f,
        g,
        "TrackBar",
        "VolumeTrack",
        &at(
            GX,
            GY + 20,
            w,
            30,
            &[
                ("Max", int(100)),
                ("Position", int(40)),
                ("Frequency", int(10)),
            ],
        ),
    );
    let volume = label(app, f, g, "VolumeLabel", "", GX, GY + 58, w);
    let bar = add(
        app,
        f,
        g,
        "ProgressBar",
        "VolumeBar",
        &at(GX, GY + 78, w, 20, &[("Max", int(100))]),
    );
    let check = add(
        app,
        f,
        g,
        "CheckBox",
        "TrackEnabledCheck",
        &at(
            GX,
            GY + 110,
            w,
            19,
            &[
                ("Caption", text("The track bar is enabled")),
                ("Checked", yes()),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "Label",
        "AnyPropertyNote",
        &at(
            GX,
            GY + 138,
            w,
            34,
            &[
                (
                    "Caption",
                    text(
                        "The label's Caption and the progress bar's Position follow the track bar's Position; its Enabled follows the check box.",
                    ),
                ),
                ("WordWrap", yes()),
                ("Font.Color", rgb(80, 80, 80)),
            ],
        ),
    );
    add(
        app,
        f,
        f,
        "Binding",
        "BindVolumeLabelCaption",
        &[
            ("Source", Value::Ref(Some(track))),
            ("SourcePath", text("Position")),
            ("Target", Value::Ref(Some(volume))),
            ("TargetProperty", text("Caption")),
            ("Mode", ident("bmOneWay")),
            ("FormatString", text("Volume: {0} %")),
        ],
    );
    add(
        app,
        f,
        f,
        "Binding",
        "BindVolumeBarPosition",
        &[
            ("Source", Value::Ref(Some(track))),
            ("SourcePath", text("Position")),
            ("Target", Value::Ref(Some(bar))),
            ("TargetProperty", text("Position")),
            ("Mode", ident("bmOneWay")),
        ],
    );
    add(
        app,
        f,
        f,
        "Binding",
        "BindVolumeTrackEnabled",
        &[
            ("Source", Value::Ref(Some(check))),
            ("SourcePath", text("Checked")),
            ("Target", Value::Ref(Some(track))),
            ("TargetProperty", text("Enabled")),
            ("Mode", ident("bmOneWay")),
        ],
    );
    // Dataset fields: plain controls on a DataSource, a navigator, and a
    // template of three fields.
    let g = group(
        app,
        f,
        row,
        "FieldsGroup",
        "Dataset fields in plain controls",
        "alClient",
        0,
        LAST,
    );
    add(
        app,
        f,
        g,
        "DBNavigator",
        "ProductsNavigator",
        &at(GX, GY, 260, BH, &[("DataSource", Value::Ref(Some(src)))]),
    );
    let y = GY + BH + 8;
    label(app, f, g, "ProductNameLabel", "Name:", GX, y + 4, lw);
    let name = add(
        app,
        f,
        g,
        "Edit",
        "ProductNameEdit",
        &at(cx, y, cw, EH, &[]),
    );
    let y = y + ROW;
    label(
        app,
        f,
        g,
        "ProductQtyLabel",
        "Quantity:",
        GX,
        y + 4,
        lw + 10,
    );
    let qty = add(
        app,
        f,
        g,
        "SpinEdit",
        "ProductQtyEdit",
        &at(cx, y, 80, EH, &[("MaxValue", int(1000))]),
    );
    let y = y + ROW;
    let stock = add(
        app,
        f,
        g,
        "CheckBox",
        "ProductInStockCheck",
        &at(cx, y + 2, cw, 19, &[("Caption", text("In stock"))]),
    );
    let y = y + ROW;
    label(
        app,
        f,
        g,
        "ProductSummaryCaption",
        "Template:",
        GX,
        y,
        lw + 10,
    );
    let summary = add(
        app,
        f,
        g,
        "Label",
        "ProductSummaryLabel",
        &at(
            cx,
            y,
            cw,
            15,
            &[
                ("Caption", text("")),
                ("Font.Style", Value::Set(vec!["fsBold".into()])),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "Label",
        "FieldsNote",
        &at(
            GX,
            y + 27,
            w,
            34,
            &[
                (
                    "Caption",
                    text(
                        "An edit, a spin edit and a check box bound to the fields of a MemDataSet. The name is posted by the navigator; the quantity and the check box post at once (AutoPost).",
                    ),
                ),
                ("WordWrap", yes()),
                ("Font.Color", rgb(80, 80, 80)),
            ],
        ),
    );
    add(
        app,
        f,
        f,
        "Binding",
        "BindProductNameEditText",
        &[
            ("Source", Value::Ref(Some(src))),
            ("SourcePath", text("Name")),
            ("Target", Value::Ref(Some(name))),
            ("TargetProperty", text("Text")),
        ],
    );
    add(
        app,
        f,
        f,
        "Binding",
        "BindProductQtyEditValue",
        &[
            ("Source", Value::Ref(Some(src))),
            ("SourcePath", text("Qty")),
            ("Target", Value::Ref(Some(qty))),
            ("TargetProperty", text("Value")),
            ("AutoPost", yes()),
        ],
    );
    add(
        app,
        f,
        f,
        "Binding",
        "BindProductInStockCheckChecked",
        &[
            ("Source", Value::Ref(Some(src))),
            ("SourcePath", text("InStock")),
            ("Target", Value::Ref(Some(stock))),
            ("TargetProperty", text("Checked")),
            ("UpdateSourceTrigger", ident("ustPropertyChanged")),
            ("AutoPost", yes()),
        ],
    );
    add(
        app,
        f,
        f,
        "Binding",
        "BindProductSummaryLabelCaption",
        &[
            ("Source", Value::Ref(Some(src))),
            ("SourcePath", text("{Name}: {Price:N2} x {Qty}")),
            ("Target", Value::Ref(Some(summary))),
            ("TargetProperty", text("Caption")),
            ("Mode", ident("bmOneWay")),
            ("FallbackValue", text("(no product)")),
        ],
    );
    // List bindings: the same records in a list box and in a list view
    // with columns; selecting a row moves the current record.
    let g = group(
        app,
        f,
        p,
        "ProductListGroup",
        "List binding: a list box (pick a product)",
        "alLeft",
        COL2,
        NEXT,
    );
    set(app, g, "Width", int(W2));
    let list = add(
        app,
        f,
        g,
        "ListBox",
        "ProductList",
        &al("alClient", 0, FILL, &[]),
    );
    let g = group(
        app,
        f,
        p,
        "ProductViewGroup",
        "List binding: a list view with columns",
        "alClient",
        0,
        LAST,
    );
    let view = add(
        app,
        f,
        g,
        "ListView",
        "ProductView",
        &al(
            "alClient",
            0,
            FILL,
            &[
                ("ViewStyle", ident("vsReport")),
                ("RowSelect", yes()),
                ("GridLines", yes()),
            ],
        ),
    );
    add(
        app,
        f,
        f,
        "ListBinding",
        "ProductListBinding",
        &[
            ("Source", Value::Ref(Some(src))),
            ("Target", Value::Ref(Some(list))),
            ("DisplayPath", text("Name")),
            ("ValuePath", text("Name")),
        ],
    );
    add(
        app,
        f,
        f,
        "ListBinding",
        "ProductViewBinding",
        &[
            ("Source", Value::Ref(Some(src))),
            ("Target", Value::Ref(Some(view))),
            (
                "Columns",
                lines(&[
                    "Product=Name",
                    "Price={Price:N2}",
                    "Qty",
                    "In stock=InStock",
                ]),
            ),
        ],
    );
}

const FIELDS: &[&str] = &["Mathematics", "Computing", "Compilers", "Pascal", "Delphi"];

// ---- the code ------------------------------------------------------------------

/// The handlers' bodies.
fn modern_page(app: &mut App, f: ComponentId, pages: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "ModernPage",
        "Web-style controls, drawn by CCL: chips, a badge, avatars, a rating, a stepper, a breadcrumb, skeletons while loading and an empty state. Press Ctrl+Shift+P for the command palette.",
    );
    let w = W2 - INNER;
    let left = strip(app, f, p, "ModernLeft", "alLeft", COL2);
    let right = strip(app, f, p, "ModernRight", "alClient", 0);
    // Chips.
    let g = group(
        app,
        f,
        left,
        "ChipsGroup",
        "Chips",
        "alTop",
        gh(GY + 64 + 8 + 28),
        NEXT,
    );
    let chips = |l: &[(&str, bool, bool)]| {
        Value::Items(
            l.iter()
                .map(|(c, on, close)| {
                    vec![
                        ("Caption".to_string(), text(c)),
                        ("Checked".to_string(), Value::Bool(*on)),
                        ("Closable".to_string(), Value::Bool(*close)),
                    ]
                })
                .collect(),
        )
    };
    add(
        app,
        f,
        g,
        "ChipGroup",
        "ChipGroup1",
        &at(
            GX,
            GY,
            w,
            64,
            &[
                ("SelectionMode", ident("csmMulti")),
                (
                    "Items",
                    chips(&[
                        ("Rust", true, false),
                        ("Nim", false, false),
                        ("Zig", true, false),
                        ("C", false, false),
                        ("Pascal", false, true),
                        ("Python", false, true),
                    ]),
                ),
                ("OnSelectionChange", event("ChipGroup1SelectionChange")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "Chip",
        "Chip1",
        &at(
            GX,
            GY + 72,
            116,
            28,
            &[
                ("AutoSize", Value::Bool(false)),
                ("Caption", text("Starred")),
                ("IconName", text("star")),
                ("Selectable", yes()),
                ("OnChange", event("Chip1Change")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "Chip",
        "Chip2",
        &at(
            GX + 132,
            GY + 72,
            150,
            28,
            &[
                ("AutoSize", Value::Bool(false)),
                ("Caption", text("Closable tag")),
                ("Closable", yes()),
                ("Variant", ident("cvOutlined")),
                ("OnClose", event("Chip2Close")),
            ],
        ),
    );
    // Badge, avatars, rating.
    let g = group(
        app,
        f,
        left,
        "PeopleGroup",
        "Badge, avatars and rating",
        "alTop",
        gh(GY + 40 + 12 + 28),
        NEXT,
    );
    let inbox = add(
        app,
        f,
        g,
        "Button",
        "InboxButton",
        &at(
            GX,
            GY + 8,
            96,
            BH,
            &[
                ("Caption", text("Inbox")),
                ("OnClick", event("InboxButtonClick")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "Badge",
        "Badge1",
        &at(
            GX + 84,
            GY,
            22,
            18,
            &[
                ("Count", int(3)),
                ("Caption", text("unread messages")),
                ("Attached", Value::Ref(Some(inbox))),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "Avatar",
        "Avatar1",
        &at(
            GX + 124,
            GY,
            40,
            40,
            &[
                ("Caption", text("Ada Lovelace")),
                ("Status", ident("astOnline")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "Avatar",
        "Avatar2",
        &at(
            GX + 172,
            GY,
            40,
            40,
            &[
                ("Caption", text("Grace Hopper")),
                ("Status", ident("astBusy")),
            ],
        ),
    );
    let people = [
        "Alan Turing",
        "Edsger Dijkstra",
        "Barbara Liskov",
        "Niklaus Wirth",
        "Margaret Hamilton",
        "Donald Knuth",
    ];
    add(
        app,
        f,
        g,
        "AvatarGroup",
        "AvatarGroup1",
        &at(
            GX + 224,
            GY + 4,
            w - 224,
            32,
            &[
                ("MaxVisible", int(4)),
                (
                    "Items",
                    Value::Items(
                        people
                            .iter()
                            .map(|n| vec![("Name".to_string(), text(n))])
                            .collect(),
                    ),
                ),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "Rating",
        "Rating1",
        &at(
            GX,
            GY + 50,
            132,
            30,
            &[
                ("AllowHalf", yes()),
                ("Value", Value::Float(3.5)),
                ("OnChange", event("Rating1Change")),
            ],
        ),
    );
    label(
        app,
        f,
        g,
        "RatingLabel",
        "Hover, click or use the arrow keys (half stars).",
        GX + 144,
        GY + 56,
        w - 144,
    );
    // Empty state.
    let g = group(
        app,
        f,
        left,
        "EmptyGroup",
        "Empty state",
        "alClient",
        0,
        NEXT,
    );
    add(
        app,
        f,
        g,
        "EmptyState",
        "EmptyState1",
        &al(
            "alClient",
            0,
            FILL,
            &[
                ("Title", text("No messages")),
                (
                    "Text",
                    text("When someone writes to you, their messages show up here."),
                ),
                ("ActionCaption", text("Write a message")),
                ("OnAction", event("EmptyState1Action")),
            ],
        ),
    );
    // Stepper.
    let g = group(
        app,
        f,
        right,
        "StepperGroup",
        "Stepper",
        "alTop",
        gh(GY + 72 + 8 + BH),
        LAST,
    );
    let steps = ["Account", "Details", "Payment", "Confirm"];
    add(
        app,
        f,
        g,
        "Stepper",
        "Stepper1",
        &at(
            GX,
            GY,
            w,
            72,
            &[
                ("Steps", captions("Caption", &steps)),
                ("CurrentStep", int(1)),
                ("OnStepClick", event("Stepper1StepClick")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "Button",
        "StepBackButton",
        &at(
            GX + w - 168,
            GY + 80,
            80,
            BH,
            &[
                ("Caption", text("Back")),
                ("OnClick", event("StepBackButtonClick")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "Button",
        "StepNextButton",
        &at(
            GX + w - 80,
            GY + 80,
            80,
            BH,
            &[
                ("Caption", text("Next")),
                ("OnClick", event("StepNextButtonClick")),
            ],
        ),
    );
    // Breadcrumb.
    let g = group(
        app,
        f,
        right,
        "BreadcrumbGroup",
        "Breadcrumb",
        "alTop",
        gh(GY + 28 + 8 + 15),
        LAST,
    );
    add(
        app,
        f,
        g,
        "Breadcrumb",
        "Breadcrumb1",
        &at(
            GX,
            GY,
            w,
            28,
            &[
                (
                    "Path",
                    text("Home/Documents/Projects/Reports/Quarterly/Summary"),
                ),
                ("AutoNavigate", yes()),
                ("OnItemClick", event("Breadcrumb1ItemClick")),
            ],
        ),
    );
    label(
        app,
        f,
        g,
        "BreadcrumbLabel",
        "Narrow, the middle folds into a menu. A click goes back to that place.",
        GX,
        GY + 36,
        w,
    );
    // Skeleton loading.
    let g = group(
        app,
        f,
        right,
        "SkeletonGroup",
        "Skeleton while loading",
        "alClient",
        0,
        LAST,
    );
    add(
        app,
        f,
        g,
        "Button",
        "ReloadButton",
        &at(
            GX,
            GY,
            110,
            BH,
            &[
                ("Caption", text("Load again")),
                ("OnClick", event("ReloadButtonClick")),
            ],
        ),
    );
    label(
        app,
        f,
        g,
        "SkeletonLabel",
        "The panel shows skeletons for two seconds.",
        GX + 118,
        GY + 5,
        w - 118,
    );
    let sp = add(
        app,
        f,
        g,
        "SkeletonPanel",
        "SkeletonPanel1",
        &at(GX, GY + BH + 8, w, 112, &[]),
    );
    add(
        app,
        f,
        sp,
        "Avatar",
        "Avatar3",
        &at(8, 8, 40, 40, &[("Caption", text("Linus Torvalds"))]),
    );
    add(
        app,
        f,
        sp,
        "Label",
        "PostTitle",
        &at(
            56,
            10,
            w - 72,
            17,
            &[
                ("Caption", text("Release notes are out")),
                ("Font.Style", Value::Set(vec!["fsBold".into()])),
            ],
        ),
    );
    add(
        app,
        f,
        sp,
        "Label",
        "PostDate",
        &at(
            56,
            30,
            w - 72,
            15,
            &[("Caption", text("Posted an hour ago"))],
        ),
    );
    add(
        app,
        f,
        sp,
        "Label",
        "PostText",
        &at(
            8,
            58,
            w - 24,
            46,
            &[
                (
                    "Caption",
                    text(
                        "Skeletons stand in for content that is on its way: the same shapes, shimmering, so the page does not jump when it arrives.",
                    ),
                ),
                ("WordWrap", yes()),
                ("AutoSize", Value::Bool(false)),
            ],
        ),
    );
    let y = GY + BH + 8 + 112 + 10;
    add(
        app,
        f,
        g,
        "Skeleton",
        "Skeleton1",
        &at(GX, y, 36, 36, &[("Shape", ident("sksCircle"))]),
    );
    add(
        app,
        f,
        g,
        "Skeleton",
        "Skeleton2",
        &at(GX + 46, y + 2, w - 46, 34, &[("Lines", int(2))]),
    );
    add(
        app,
        f,
        f,
        "Timer",
        "SkeletonTimer",
        &[
            ("Interval", int(2000)),
            ("Enabled", Value::Bool(false)),
            ("OnTimer", event("SkeletonTimerTimer")),
        ],
    );
    // The command palette over the gallery's menus and actions.
    let cmd = |caption: &str, category: &str, tag: i64, icon: &str| {
        vec![
            ("Caption".to_string(), text(caption)),
            ("Category".to_string(), text(category)),
            ("Tag".to_string(), int(tag)),
            ("IconName".to_string(), text(icon)),
        ]
    };
    let cmds = Value::Items(vec![
        cmd("Load the skeleton demo again", "Demo", 2, "play"),
        cmd("Show the About box", "Help", 3, "info"),
    ]);
    add(
        app,
        f,
        f,
        "CommandPalette",
        "CommandPalette1",
        &[
            ("Items", cmds),
            ("OnExecute", event("CommandPalette1Execute")),
        ],
    );
}

/// The Material controls (the Tool Palette's Material page): a phone-style app bar, navigation bar and the controls
/// between them.
fn material_page(app: &mut App, f: ComponentId, pages: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "MaterialPage",
        "The Material controls of Android-style apps (the Material page of the Tool Palette), drawn by CCL in the Material Light style; right-click the form > Preview as shows a form at phone sizes.",
    );
    let w = 2 * W2 - INNER;
    let g = group(
        app,
        f,
        p,
        "MaterialGroup",
        "Material controls",
        "alClient",
        0,
        LAST,
    );
    let y = GY;
    add(
        app,
        f,
        g,
        "MdAppBar",
        "MdAppBar1",
        &at(
            GX,
            y,
            w,
            48,
            &[
                ("Caption", text("Inbox")),
                ("NavIcon", text("menu")),
                ("Actions", text("search|moon")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "MdSegmented",
        "MdSegmented1",
        &at(
            GX,
            y + 56,
            w,
            40,
            &[("Items", text("Day|Week|Month")), ("Selected", int(1))],
        ),
    );
    add(
        app,
        f,
        g,
        "MdButton",
        "MdButton1",
        &at(
            GX,
            y + 104,
            120,
            40,
            &[("Caption", text("Filled")), ("IconName", text("plus"))],
        ),
    );
    add(
        app,
        f,
        g,
        "MdFab",
        "MdFab1",
        &at(GX + 130, y + 96, 56, 56, &[("IconName", text("pencil"))]),
    );
    add(
        app,
        f,
        g,
        "MdSwitch",
        "MdSwitch1",
        &at(
            GX + 196,
            y + 104,
            130,
            40,
            &[("Caption", text("Wi-Fi")), ("On", yes())],
        ),
    );
    add(
        app,
        f,
        g,
        "MdCheck",
        "MdCheck1",
        &at(
            GX + 336,
            y + 104,
            130,
            40,
            &[("Caption", text("Sync")), ("Checked", yes())],
        ),
    );
    add(
        app,
        f,
        g,
        "MdRadio",
        "MdRadio1",
        &at(
            GX + 476,
            y + 104,
            130,
            40,
            &[("Caption", text("Small")), ("Checked", yes())],
        ),
    );
    add(
        app,
        f,
        g,
        "MdSlider",
        "MdSlider1",
        &at(GX, y + 160, w, 40, &[("Value", Value::Float(40.0))]),
    );
    add(
        app,
        f,
        g,
        "MdProgress",
        "MdProgress1",
        &at(GX, y + 208, w - 80, 8, &[("Value", Value::Float(0.6))]),
    );
    add(
        app,
        f,
        g,
        "MdProgress",
        "MdProgress2",
        &at(
            GX + w - 56,
            y + 200,
            40,
            40,
            &[("Kind", ident("mpkCircular"))],
        ),
    );
    add(
        app,
        f,
        g,
        "MdDivider",
        "MdDivider1",
        &at(GX, y + 232, w - 80, 1, &[]),
    );
    add(
        app,
        f,
        g,
        "MdTextField",
        "MdTextField1",
        &at(
            GX,
            y + 244,
            w,
            76,
            &[
                ("Label", text("Name")),
                ("Supporting", text("As it appears on your ID")),
                ("LeadingIcon", text("user")),
            ],
        ),
    );
    let card = add(
        app,
        f,
        g,
        "MdCard",
        "MdCard1",
        &at(GX, y + 332, w, 80, &[("Kind", ident("mckOutlined"))]),
    );
    add(
        app,
        f,
        card,
        "MdText",
        "MdText1",
        &at(
            16,
            12,
            w - 32,
            28,
            &[("Caption", text("A card")), ("Role", ident("mtrTitle"))],
        ),
    );
    add(
        app,
        f,
        card,
        "MdText",
        "MdText2",
        &at(
            16,
            44,
            w - 32,
            24,
            &[
                ("Caption", text("Cards hold other controls.")),
                ("Secondary", yes()),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "MdListTile",
        "MdListTile1",
        &at(
            GX,
            y + 424,
            w,
            72,
            &[
                ("Caption", text("Ada Lovelace")),
                ("Subtitle", text("Mathematician")),
                ("Leading", text("AL")),
                ("Trailing", text("2 min")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "MdNavBar",
        "MdNavBar1",
        &at(
            GX,
            y + 504,
            w,
            80,
            &[("Items", text("house:Home|search:Search|settings:Settings"))],
        ),
    );
}

/// Markdown and diffs in the code editor: two more grammars.
fn markdown_page(app: &mut App, f: ComponentId, pages: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "MarkdownPage",
        "The code editor highlights Markdown and diffs as well as 35 programming languages; each language is a feature of its own.",
    );
    let g = group(app, f, p, "MarkdownGroup", "Markdown", "alLeft", W2, NEXT);
    set(app, g, "Width", int(W2));
    let md = add(
        app,
        f,
        g,
        "CodeEdit",
        "MarkdownEdit",
        &al(
            "alClient",
            0,
            FILL,
            &[(
                "Lines",
                lines(&[
                    "# A heading",
                    "",
                    "Some *emphasis*, some **strong** text and `code`.",
                    "",
                    "- a list item",
                    "- another, with a [link](https://www.rust-lang.org)",
                    "",
                    "> A quotation.",
                    "",
                    "```rust",
                    "fn main() {}",
                    "```",
                ]),
            )],
        ),
    );
    set(app, md, "Language", ident("clMarkdown"));
    let g = group(app, f, p, "DiffGroup", "Diff", "alClient", 0, LAST);
    let diff = add(
        app,
        f,
        g,
        "CodeEdit",
        "DiffEdit",
        &al(
            "alClient",
            0,
            FILL,
            &[(
                "Lines",
                lines(&[
                    "--- a/greeting.rs",
                    "+++ b/greeting.rs",
                    "@@ -1,5 +1,6 @@",
                    " fn main() {",
                    "-    println!(\"Hello\");",
                    "+    let name = \"Ada\";",
                    "+    println!(\"Hello, {name}!\");",
                    " }",
                    "@@ -10,2 +11,2 @@",
                    "-// the old comment",
                    "+// the new comment",
                ]),
            )],
        ),
    );
    set(app, diff, "Language", ident("clDiff"));
}

/// RichView (RTF) and MarkdownView side by side: read-only documents with
/// links, selection and copy.
fn rendered_page(app: &mut App, f: ComponentId, pages: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "RenderedPage",
        "RichView shows RTF and MarkdownView shows Markdown: read-only, with links, selection and copy.  The text is a property, or loaded from a file or a string while the program runs.",
    );
    let g = group(
        app,
        f,
        p,
        "RichViewGroup",
        "RichView (RTF: fonts, a list, a table, a link)",
        "alLeft",
        W2,
        NEXT,
    );
    set(app, g, "Width", int(W2));
    add(
        app,
        f,
        g,
        "RichView",
        "RichView1",
        &al(
            "alClient",
            0,
            FILL,
            &[
                ("Rtf", text(RENDERED_RTF)),
                ("OnLinkClick", event("RichView1LinkClick")),
            ],
        ),
    );
    let g = group(
        app,
        f,
        p,
        "MarkdownViewGroup",
        "MarkdownView (Markdown: headings, code, a table, a link)",
        "alClient",
        0,
        LAST,
    );
    add(
        app,
        f,
        g,
        "MarkdownView",
        "MarkdownView1",
        &al(
            "alClient",
            0,
            FILL,
            &[
                (
                    "Lines",
                    lines(&[
                        "# A Markdown view",
                        "",
                        "Text with **bold**, *italic*, `code` and a [link](https://www.rust-lang.org).",
                        "",
                        "- a list item",
                        "- [x] a finished task",
                        "",
                        "| Widget | Reads |",
                        "|--------|-------|",
                        "| RichView | RTF |",
                        "| MarkdownView | Markdown |",
                        "",
                        "```rust",
                        "fn main() {",
                        "    println!(\"Hello\");",
                        "}",
                        "```",
                    ]),
                ),
                ("OnLinkClick", event("MarkdownView1LinkClick")),
            ],
        ),
    );
}

/// Actions: commands that menus, buttons and tool buttons share, and the
/// standard ones that find their own target.
fn actions_page(app: &mut App, f: ComponentId, pages: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "ActionsPage",
        "Standard actions do their work on their own: cut and copy on the focused edit, select all on a list, the next tab, a file dialog, a web page.",
    );
    let list = add(app, f, f, "ActionList", "StdActionList", &[]);
    let std_action = |app: &mut App, class: &str| -> ComponentId {
        let a = add(app, f, f, class, &format!("{class}1"), &[]);
        app.with_taken(a, |app, c| c.set_parent_component(app, Some(list)));
        a
    };
    let edit_row = strip(app, f, p, "ActionsTopRow", "alClient", 0);
    let g = group(
        app,
        f,
        edit_row,
        "EditActionsGroup",
        "Edit actions on a tool bar",
        "alLeft",
        COL2,
        NEXT,
    );
    set(app, g, "Width", int(W2));
    let bar = add(
        app,
        f,
        g,
        "ToolBar",
        "EditActionBar",
        &al(
            "alTop",
            28,
            [8, GY, 8, 0],
            &[
                ("ButtonHeight", int(26)),
                ("Flat", yes()),
                ("ShowHint", yes()),
            ],
        ),
    );
    for (i, (class, icon)) in [
        ("EditCut", "scissors"),
        ("EditCopy", "copy"),
        ("EditPaste", "clipboard-paste"),
        ("EditSelectAll", "list-checks"),
        ("EditUndo", "undo-2"),
        ("EditRedo", "redo-2"),
        ("EditDelete", "trash"),
    ]
    .iter()
    .enumerate()
    {
        let a = std_action(app, class);
        add(
            app,
            f,
            bar,
            "ToolButton",
            &format!("EditActionTool{}", i + 1),
            &[("Action", Value::Ref(Some(a))), ("IconName", text(icon))],
        );
    }
    add(
        app,
        f,
        g,
        "Memo",
        "ActionMemo",
        &al(
            "alClient",
            0,
            FILL,
            &[
                (
                    "Lines",
                    lines(&[
                        "Select some of this text, then press a tool button: cut, copy, paste, select all, undo, redo and delete are standard actions.",
                        "",
                        "A tool button never takes the focus, so the action works on this memo, the focused control.",
                    ]),
                ),
                ("WordWrap", yes()),
            ],
        ),
    );
    let g = group(
        app,
        f,
        edit_row,
        "ListActionsGroup",
        "List and tab actions",
        "alClient",
        0,
        LAST,
    );
    let bar = add(
        app,
        f,
        g,
        "ToolBar",
        "ListActionBar",
        &al(
            "alTop",
            28,
            [8, GY, 8, 0],
            &[
                ("ButtonHeight", int(26)),
                ("ShowCaptions", yes()),
                ("List", yes()),
                ("Flat", yes()),
            ],
        ),
    );
    let lb = add(
        app,
        f,
        g,
        "ListBox",
        "ActionListBox",
        &al(
            "alLeft",
            150,
            [8, 8, 0, 8],
            &[
                (
                    "Items",
                    lines(&["Ada", "Alan", "Anders", "Barbara", "Dennis", "Grace", "Ken"]),
                ),
                ("MultiSelect", yes()),
            ],
        ),
    );
    let tabs = add(
        app,
        f,
        g,
        "TabControl",
        "ActionTabs",
        &al(
            "alClient",
            0,
            [8, 8, 8, 8],
            &[("Tabs", lines(&["First", "Second", "Third"]))],
        ),
    );
    for (i, (class, icon)) in [
        ("ListControlSelectAll", "list-checks"),
        ("ListControlCopySelection", "copy"),
        ("ListControlDeleteSelection", "trash"),
        ("PreviousTab", "arrow-left"),
        ("NextTab", "arrow-right"),
    ]
    .iter()
    .enumerate()
    {
        let a = std_action(app, class);
        let target = if class.starts_with("List") {
            ("ListControl", Value::Ref(Some(lb)))
        } else {
            ("TabControl", Value::Ref(Some(tabs)))
        };
        set(app, a, target.0, target.1);
        add(
            app,
            f,
            bar,
            "ToolButton",
            &format!("ListActionTool{}", i + 1),
            &[("Action", Value::Ref(Some(a))), ("IconName", text(icon))],
        );
    }
    // Dialogs, search, the web, and a command with a parameter.
    let g = group(
        app,
        f,
        p,
        "FileActionsGroup",
        "File, search, color, web and command actions",
        "alBottom",
        gh(GY + 28 + 8 + 34),
        LAST,
    );
    let bar = add(
        app,
        f,
        g,
        "ToolBar",
        "FileActionBar",
        &al(
            "alTop",
            28,
            [8, GY, 8, 0],
            &[
                ("ButtonHeight", int(26)),
                ("ShowCaptions", yes()),
                ("List", yes()),
                ("Flat", yes()),
            ],
        ),
    );
    for (i, (class, icon)) in [
        ("FileOpen", "folder-open"),
        ("FileSaveAs", "save"),
        ("SearchFind", "search"),
        ("SearchFindNext", "search-code"),
        ("SearchReplace", "replace"),
        ("ColorSelect", "palette"),
        ("BrowseURL", "globe"),
        ("FileExit", "log-out"),
    ]
    .iter()
    .enumerate()
    {
        let a = std_action(app, class);
        if *class == "BrowseURL" {
            set(app, a, "URL", text("https://www.rust-lang.org"));
        }
        add(
            app,
            f,
            bar,
            "ToolButton",
            &format!("FileActionTool{}", i + 1),
            &[("Action", Value::Ref(Some(a))), ("IconName", text(icon))],
        );
    }
    let say = add(
        app,
        f,
        f,
        "CommandAction",
        "SayCommand",
        &[
            ("Caption", text("&Say hello")),
            ("Parameter", text("hello from a command")),
            ("OnExecute", event("SayCommandExecute")),
        ],
    );
    app.with_taken(say, |app, c| c.set_parent_component(app, Some(list)));
    // The command's button and note fill what the tool bar leaves.
    let say_panel = strip(app, f, g, "SayPanel", "alClient", 0);
    let say_button = add(
        app,
        f,
        say_panel,
        "Button",
        "SayButton",
        &at(GX, GY, 140, BH, &[("Action", Value::Ref(Some(say)))]),
    );
    let say_label = label(
        app,
        f,
        say_panel,
        "SayLabel",
        "A CommandAction has a Parameter; any button, menu item or tool button runs it.",
        GX + 152,
        GY + 5,
        W2 + 150,
    );
    // (They keep the tab order they had in the group, after the tool bar.)
    set(app, say_button, "TabOrder", int(1));
    set(app, say_label, "TabOrder", int(2));
    let g = group(
        app,
        f,
        p,
        "WindowActionsGroup",
        "Window actions",
        "alBottom",
        gh(GY + 34),
        LAST,
    );
    add(
        app,
        f,
        g,
        "Label",
        "WindowActionsNote",
        &al(
            "alClient",
            0,
            TOPROW,
            &[
                (
                    "Caption",
                    text(
                        "WindowClose, WindowCascade, WindowTileHorizontal, WindowTileVertical, WindowArrange and WindowMinimizeAll act on the child windows of an MDI form: File > New > MDI Application shows them.",
                    ),
                ),
                ("WordWrap", yes()),
            ],
        ),
    );
}

/// A SQLite database: a table and a query in data-aware grids.
fn sql_page(app: &mut App, f: ComponentId, pages: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "SqlPage",
        "A SQLite file made when the gallery starts: a table you can edit, and a query of totals per customer that follows it.",
    );
    let db = add(app, f, f, "SQLiteConnection", "GalleryDb", &[]);
    let table = add(
        app,
        f,
        f,
        "SQLiteTable",
        "OrdersTable",
        &[
            ("Connection", Value::Ref(Some(db))),
            ("TableName", text("orders")),
        ],
    );
    let query = add(
        app,
        f,
        f,
        "SQLiteQuery",
        "TotalsQuery",
        &[
            ("Connection", Value::Ref(Some(db))),
            (
                "SQL",
                lines(&[
                    "SELECT customer, COUNT(*) AS orders, ROUND(SUM(total), 2) AS total FROM orders GROUP BY customer ORDER BY total DESC",
                ]),
            ),
        ],
    );
    let table_src = add(
        app,
        f,
        f,
        "DataSource",
        "OrdersSource",
        &[("DataSet", Value::Ref(Some(table)))],
    );
    let query_src = add(
        app,
        f,
        f,
        "DataSource",
        "TotalsSource",
        &[("DataSet", Value::Ref(Some(query)))],
    );
    let g = group(
        app,
        f,
        p,
        "TotalsGroup",
        "Totals per customer (SQLiteQuery)",
        "alRight",
        372 + 2 * M,
        LAST,
    );
    set(app, g, "Width", int(372));
    let top = strip(app, f, g, "TotalsRow", "alTop", BH);
    set(app, top, "BorderSpacing.Left", int(8));
    set(app, top, "BorderSpacing.Top", int(GY));
    set(app, top, "BorderSpacing.Right", int(8));
    add(
        app,
        f,
        top,
        "Button",
        "AddOrderButton",
        &at(
            0,
            0,
            150,
            BH,
            &[
                ("Caption", text("&Add an order")),
                ("OnClick", event("AddOrderButtonClick")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "DBGrid",
        "TotalsGrid",
        &al(
            "alClient",
            0,
            FILL,
            &[("DataSource", Value::Ref(Some(query_src)))],
        ),
    );
    let g = group(
        app,
        f,
        p,
        "OrdersGroup",
        "Orders (SQLiteTable on a SQLiteConnection)",
        "alClient",
        0,
        NEXT,
    );
    let top = strip(app, f, g, "OrdersRow", "alTop", BH);
    set(app, top, "BorderSpacing.Left", int(8));
    set(app, top, "BorderSpacing.Top", int(GY));
    set(app, top, "BorderSpacing.Right", int(8));
    add(
        app,
        f,
        top,
        "DBNavigator",
        "OrdersNavigator",
        &at(
            0,
            0,
            260,
            BH,
            &[("DataSource", Value::Ref(Some(table_src)))],
        ),
    );
    add(
        app,
        f,
        g,
        "DBGrid",
        "OrdersGrid",
        &al(
            "alClient",
            0,
            FILL,
            &[("DataSource", Value::Ref(Some(table_src)))],
        ),
    );
}

/// The styles the theme switcher offers, in its radio group.
const STYLES: &[&str] = &[
    "Native",
    "System",
    "Windows11 Light",
    "Windows11 Dark",
    "Adwaita Light",
    "Adwaita Dark",
    "High contrast (black)",
];

/// A line of sample controls for the style pages: each on its own row.
fn sample_controls(app: &mut App, f: ComponentId, left: ComponentId, right: ComponentId) {
    let row = [8, 8, 8, 0];
    add(
        app,
        f,
        left,
        "Label",
        "ThemeLabel",
        &al(
            "alTop",
            15,
            [8, 8, 8, 0],
            &[("Caption", text("Label, edit and button:"))],
        ),
    );
    add(
        app,
        f,
        left,
        "Edit",
        "ThemeEdit",
        &al("alTop", EH, [8, 4, 8, 0], &[("Text", text("Some text"))]),
    );
    add(
        app,
        f,
        left,
        "Button",
        "ThemeButton",
        &al(
            "alTop",
            BH,
            [8, 8, 8, 0],
            &[
                ("Caption", text("A button")),
                ("OnClick", event("ThemeButtonClick")),
            ],
        ),
    );
    add(
        app,
        f,
        left,
        "CheckBox",
        "ThemeCheck",
        &al(
            "alTop",
            19,
            row,
            &[("Caption", text("A checked box")), ("Checked", yes())],
        ),
    );
    add(
        app,
        f,
        left,
        "CheckBox",
        "ThemeCheckOff",
        &al(
            "alTop",
            19,
            row,
            &[
                ("Caption", text("A disabled box")),
                ("Enabled", Value::Bool(false)),
            ],
        ),
    );
    add(
        app,
        f,
        left,
        "RadioButton",
        "ThemeRadio1",
        &al(
            "alTop",
            19,
            row,
            &[("Caption", text("A radio button")), ("Checked", yes())],
        ),
    );
    add(
        app,
        f,
        left,
        "RadioButton",
        "ThemeRadio2",
        &al("alTop", 19, row, &[("Caption", text("Another one"))]),
    );
    add(
        app,
        f,
        left,
        "ComboBox",
        "ThemeCombo",
        &al(
            "alTop",
            EH,
            row,
            &[
                ("Items", lines(&["Light", "Dark", "High contrast"])),
                ("ItemIndex", int(0)),
                ("Style", ident("csDropDownList")),
            ],
        ),
    );
    add(
        app,
        f,
        right,
        "ProgressBar",
        "ThemeProgress",
        &al(
            "alTop",
            14,
            [8, 8, 8, 0],
            &[("Max", int(100)), ("Position", int(60))],
        ),
    );
    add(
        app,
        f,
        right,
        "TrackBar",
        "ThemeTrack",
        &al(
            "alTop",
            30,
            row,
            &[("Max", int(100)), ("Position", int(40))],
        ),
    );
    add(
        app,
        f,
        right,
        "ToggleSwitch",
        "ThemeSwitch",
        &al("alTop", 24, row, &[]),
    );
    add(
        app,
        f,
        right,
        "ListBox",
        "ThemeList",
        &al(
            "alClient",
            0,
            [8, 8, 8, 8],
            &[
                (
                    "Items",
                    lines(&[
                        "A list box",
                        "with an item",
                        "selected below",
                        "and others",
                        "around it",
                    ]),
                ),
                ("ItemIndex", int(2)),
            ],
        ),
    );
}

/// The Theme Switcher: one choice restyles a form full of controls.
fn theme_page(app: &mut App, f: ComponentId, pages: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "ThemePage",
        "Pick a style and every control on this form (and the form itself) is painted with it: light, dark, Adwaita, high contrast.",
    );
    let g = group(app, f, p, "StyleGroupBox", "Style", "alLeft", 300, NEXT);
    add(
        app,
        f,
        g,
        "RadioGroup",
        "ThemeStyleGroup",
        &al(
            "alTop",
            22 * STYLES.len() as i64 + 28,
            FILL,
            &[
                ("Caption", text("Application style")),
                ("Items", lines(STYLES)),
                ("ItemIndex", int(0)),
                (
                    "OnSelectionChanged",
                    event("ThemeStyleGroupSelectionChanged"),
                ),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "Label",
        "ThemeActive",
        &al(
            "alTop",
            15,
            [8, 8, 8, 0],
            &[
                ("Caption", text("Style in effect: Native")),
                ("Font.Style", Value::Set(vec!["fsBold".into()])),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "Label",
        "ThemeNote",
        &al(
            "alClient",
            0,
            [8, 8, 8, 8],
            &[
                (
                    "Caption",
                    text(
                        "Native and System follow the desktop's light or dark setting. The bundled styles are the same on every platform. The high contrast style is white on black, like the system's. The same style can be given from the command line: --style \"Windows11 Dark\".",
                    ),
                ),
                ("WordWrap", yes()),
                ("Font.Color", Value::Color(Color::GRAY_TEXT)),
            ],
        ),
    );
    let g = group(
        app,
        f,
        p,
        "SampleGroupBox",
        "The same controls, restyled",
        "alClient",
        0,
        LAST,
    );
    let left = strip(app, f, g, "SampleLeft", "alLeft", 260);
    let right = strip(app, f, g, "SampleRight", "alClient", 0);
    sample_controls(app, f, left, right);
}

/// Accessibility and internationalization: names, focus, right-to-left
/// layout, and what a culture does to numbers, money and dates.
fn access_page(app: &mut App, f: ComponentId, pages: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "AccessPage",
        "Names a screen reader says, the focus ring, right-to-left layout (Hebrew and Arabic) and a culture's numbers, money and dates.",
    );
    let w = W2 - INNER;
    let row = strip(
        app,
        f,
        p,
        "AccessTopRow",
        "alTop",
        gh(GY + 4 * ROW + 20) + M,
    );
    let g = group(
        app,
        f,
        row,
        "AccessNamesGroup",
        "Accessible names and the focus ring",
        "alLeft",
        COL2,
        NEXT,
    );
    set(app, g, "Width", int(W2));
    label(
        app,
        f,
        g,
        "AccessNameLabel",
        "Customer name:",
        GX,
        GY + 4,
        150,
    );
    add(
        app,
        f,
        g,
        "Edit",
        "AccessNameEdit",
        &at(
            GX + 156,
            GY,
            w - 156,
            EH,
            &[
                ("Text", text("Ada Lovelace")),
                ("AccessibleName", text("Customer name")),
                (
                    "AccessibleDescription",
                    text("The name printed on the invoice"),
                ),
                ("OnEnter", event("AccessControlEnter")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "Button",
        "AccessSaveButton",
        &at(
            GX,
            GY + ROW,
            150,
            BH,
            &[
                ("Caption", text("&Save")),
                ("AccessibleName", text("Save the invoice")),
                (
                    "AccessibleDescription",
                    text("Saves the invoice and closes the editor"),
                ),
                ("OnEnter", event("AccessControlEnter")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "ToggleSwitch",
        "AccessSwitch",
        &at(
            GX + 156,
            GY + ROW,
            110,
            22,
            &[
                ("AccessibleName", text("Send a copy by mail")),
                ("OnEnter", event("AccessControlEnter")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "CheckBox",
        "AccessCheck",
        &at(
            GX,
            GY + 2 * ROW,
            w,
            19,
            &[
                ("Caption", text("A check box is named by its caption")),
                ("OnEnter", event("AccessControlEnter")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "Label",
        "AccessNote",
        &at(
            GX,
            GY + 3 * ROW,
            w,
            34,
            &[
                (
                    "Caption",
                    text(
                        "Press Tab to move the focus ring through these controls. The status bar says the name a screen reader gives the one that has it.",
                    ),
                ),
                ("WordWrap", yes()),
                ("Font.Color", Value::Color(Color::GRAY_TEXT)),
            ],
        ),
    );
    let g = group(
        app,
        f,
        row,
        "CultureGroup",
        "Culture preview",
        "alClient",
        0,
        LAST,
    );
    label(app, f, g, "CultureLabel", "Culture:", GX, GY + 4, 72);
    add(
        app,
        f,
        g,
        "ComboBox",
        "CultureCombo",
        &at(
            GX + 78,
            GY,
            180,
            EH,
            &[
                ("Items", lines(CULTURES)),
                ("ItemIndex", int(0)),
                ("Style", ident("csDropDownList")),
                ("OnSelect", event("CultureComboSelect")),
            ],
        ),
    );
    for (i, (name, caption)) in [
        ("CultureNumber", "Number:"),
        ("CultureMoney", "Money:"),
        ("CultureDate", "Date:"),
        ("CultureGreeting", "Greeting:"),
    ]
    .into_iter()
    .enumerate()
    {
        let y = GY + (i as i64 + 1) * ROW;
        // (Caption width, value column): each caption is as wide as it needs.
        let (caption_width, value_left) =
            [(64, GX + 70), (60, GX + 66), (60, GX + 66), (80, GX + 86)][i];
        label(
            app,
            f,
            g,
            &format!("{name}Caption"),
            caption,
            GX,
            y,
            caption_width,
        );
        add(
            app,
            f,
            g,
            "Label",
            name,
            &at(
                value_left,
                y,
                W2 - INNER - 66,
                15,
                &[
                    ("Caption", text("")),
                    ("Font.Style", Value::Set(vec!["fsBold".into()])),
                ],
            ),
        );
    }
    // Right to left.
    let rtl = strip(app, f, p, "AccessBottomRow", "alClient", 0);
    let g = group(
        app,
        f,
        rtl,
        "BidiGroup",
        "Right to left (BiDiMode = bdRightToLeft)",
        "alClient",
        0,
        LAST,
    );
    let panel = add(
        app,
        f,
        g,
        "Panel",
        "BidiPanel",
        &al(
            "alClient",
            0,
            FILL,
            &[
                ("Caption", text("")),
                ("BevelOuter", ident("bvNone")),
                ("BiDiMode", ident("bdRightToLeft")),
            ],
        ),
    );
    add(
        app,
        f,
        panel,
        "Label",
        "BidiLabel",
        &al(
            "alTop",
            20,
            [0, 0, 0, 0],
            &[
                (
                    "Caption",
                    text(
                        "\u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{5e2}\u{5d5}\u{5dc}\u{5dd}  -  \u{645}\u{631}\u{62d}\u{628}\u{627} \u{628}\u{627}\u{644}\u{639}\u{627}\u{644}\u{645}",
                    ),
                ),
                ("Alignment", ident("taRightJustify")),
                ("BiDiMode", ident("bdRightToLeft")),
                ("Font.Size", int(12)),
            ],
        ),
    );
    add(
        app,
        f,
        panel,
        "Edit",
        "BidiEdit",
        &al(
            "alTop",
            EH,
            [0, 4, 0, 0],
            &[
                ("Text", text("\u{5d1}\u{5d3}\u{5d9}\u{5e7}\u{5d4} 123 abc")),
                ("BiDiMode", ident("bdRightToLeft")),
            ],
        ),
    );
    add(
        app,
        f,
        panel,
        "CheckBox",
        "BidiCheck",
        &al(
            "alTop",
            19,
            [0, 8, 0, 0],
            &[
                (
                    "Caption",
                    text("\u{5d0}\u{5e4}\u{5e9}\u{5e8} \u{5d1}\u{5d9}\u{5d8}\u{5d5}\u{5dc}"),
                ),
                ("BiDiMode", ident("bdRightToLeft")),
            ],
        ),
    );
    add(
        app,
        f,
        panel,
        "ListBox",
        "BidiList",
        &al(
            "alClient",
            0,
            [0, 8, 0, 0],
            &[
                (
                    "Items",
                    lines(&[
                        "\u{627}\u{644}\u{639}\u{631}\u{628}\u{64a}\u{629}",
                        "\u{5e2}\u{5d1}\u{5e8}\u{5d9}\u{5ea}",
                        "English (left to right)",
                    ]),
                ),
                ("BiDiMode", ident("bdRightToLeft")),
            ],
        ),
    );
}

/// The cultures of the culture preview.
const CULTURES: &[&str] = &["en-US", "de-DE", "fr-FR", "es-ES", "ja-JP", "ar-SA"];

/// The packages' tab: what the Network and Python packages add.
fn packages_page(app: &mut App, f: ComponentId, pages: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "PackagesPage",
        "Component packages add classes to the palette. The Net and Python4Rust packages are not part of this gallery's build; install them to try the classes.",
    );
    let g = group(
        app,
        f,
        p,
        "PackageHowGroup",
        "Using a package",
        "alBottom",
        gh(GY + 34),
        LAST,
    );
    add(
        app,
        f,
        g,
        "Label",
        "PackageHowLabel",
        &al(
            "alClient",
            0,
            FILL,
            &[
                (
                    "Caption",
                    text(
                        "Component > Install Package builds a package into Final Forge: its classes join the palette (Net, Python) and the form designer. A form that uses one gets the package as a dependency in its Cargo.toml when it is saved.",
                    ),
                ),
                ("WordWrap", yes()),
            ],
        ),
    );
    let g = group(
        app,
        f,
        p,
        "PackageClassesGroup",
        "Classes of the Net and Python4Rust packages",
        "alClient",
        0,
        LAST,
    );
    add(
        app,
        f,
        g,
        "ListView",
        "PackageClassesList",
        &al(
            "alClient",
            0,
            FILL,
            &[
                ("ViewStyle", ident("vsReport")),
                ("RowSelect", yes()),
                (
                    "Columns",
                    Value::Items(vec![
                        vec![
                            ("Caption".into(), text("Class")),
                            ("Width".into(), int(190)),
                        ],
                        vec![
                            ("Caption".into(), text("Package")),
                            ("Width".into(), int(110)),
                        ],
                        vec![
                            ("Caption".into(), text("What it does")),
                            ("Width".into(), int(560)),
                        ],
                    ]),
                ),
                ("Items", lines(PACKAGE_CLASSES)),
            ],
        ),
    );
}

const PACKAGE_CLASSES: &[&str] = &[
    "RestClient\tNet\tCalls a REST service: requests, parameters, JSON responses, authentication",
    "AuthProvider\tNet\tBasic, bearer and OAuth2 authentication for a RestClient",
    "Scheduler\tNet\tRuns work at times and intervals (cron-like schedules)",
    "MailSender\tNet\tSends mail over SMTP",
    "SocketClient\tNet\tA TCP client with events for the data that arrives",
    "SocketServer\tNet\tA TCP server that accepts connections",
    "WebSocketClient\tNet\tA WebSocket connection with message events",
    "MessageQueue\tNet\tA queue of messages between threads or programs",
    "PythonEngine\tPython4Rust\tAn embedded Python interpreter: run scripts, evaluate expressions",
    "PythonInputOutput\tPython4Rust\tConnects Python's print and input to a Rust memo or console",
    "PythonGUIInputOutput\tPython4Rust\tPython's output in a form's memo",
    "PythonModule\tPython4Rust\tA Python module made from Rust code",
    "PythonFunction\tPython4Rust\tA Rust event as a function Python can call",
    "PythonRustVar\tPython4Rust\tA variable shared between Rust and Python",
    "PyRustWrapper\tPython4Rust\tExposes a form's components to Python scripts",
    "PythonScript\tPython4Rust\tA script kept in the form, run on demand",
];

/// The frames of a small spinner: a ring of `n` dots, the bright one
/// moving round (an animated picture made in code, so the gallery needs
/// no file).
fn spinner_frames(size: i32, n: usize, rgb: (u8, u8, u8)) -> Vec<ccl::picture::Frame> {
    let (cx, cy) = (f64::from(size) / 2.0, f64::from(size) / 2.0);
    let ring = f64::from(size) * 0.34;
    let dot = f64::from(size) * 0.09;
    (0..n)
        .map(|frame| {
            let mut img = ccl::graphics::Image::new(size, size);
            for y in 0..size {
                for x in 0..size {
                    let (px, py) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
                    let mut alpha = 0.0f64;
                    for i in 0..n {
                        let a = std::f64::consts::TAU * i as f64 / n as f64
                            - std::f64::consts::FRAC_PI_2;
                        let d = ((px - cx - ring * a.cos()).powi(2)
                            + (py - cy - ring * a.sin()).powi(2))
                        .sqrt();
                        let behind = (frame + n - i) % n;
                        let r = dot * (1.0 - behind as f64 * 0.04);
                        let cover = (r + 0.5 - d).clamp(0.0, 1.0);
                        alpha = alpha.max(cover * (0.2 + 0.8 * (1.0 - behind as f64 / n as f64)));
                    }
                    if alpha > 0.0 {
                        let a = (alpha * 255.0).round() as u32;
                        img.set_pixel(
                            x,
                            y,
                            a << 24
                                | u32::from(rgb.0) << 16
                                | u32::from(rgb.1) << 8
                                | u32::from(rgb.2),
                        );
                    }
                }
            }
            ccl::picture::Frame {
                image: img,
                delay_ms: 70,
            }
        })
        .collect()
}

fn media_page(app: &mut App, f: ComponentId, pages: ComponentId) {
    let p = sheet(
        app,
        f,
        pages,
        "MediaPage",
        "Moving pictures: animated PNG and WebP images that play while they are on screen, a Lottie animation drawn crisp at any DPI, and video through the system's media stack.",
    );
    let w = W2 - INNER;
    let left = strip(app, f, p, "MediaLeft", "alLeft", COL2);
    let right = strip(app, f, p, "MediaRight", "alClient", 0);
    // Animated pictures, made here and stored in the form as the files.
    let y = GY + 96 + 8 + 15 + 12;
    let g = group(
        app,
        f,
        left,
        "AnimGroup",
        "Animated pictures",
        "alTop",
        gh(y + BH),
        NEXT,
    );
    let apng = ccl::codecs::png::encode_apng(&spinner_frames(96, 12, (0, 120, 215)), 0);
    let webp = ccl::codecs::webp::encode_animation(&spinner_frames(96, 12, (220, 90, 40)), 0);
    for (i, (name, bytes, caption)) in [
        ("ApngImage", apng, "An animated PNG"),
        ("WebPImage", webp, "An animated WebP"),
    ]
    .into_iter()
    .enumerate()
    {
        let x = GX + i as i64 * 140;
        let pic = ccl::picture::decode(&bytes).ok();
        add(
            app,
            f,
            g,
            "Image",
            name,
            &at(
                x,
                GY,
                96,
                96,
                &[
                    ("Picture", Value::Picture(pic)),
                    ("Animate", yes()),
                    ("Center", yes()),
                ],
            ),
        );
        add(
            app,
            f,
            g,
            "Label",
            &format!("{name}Label"),
            &at(
                x - 10,
                GY + 104,
                if i == 1 { 136 } else { 116 },
                15,
                &[
                    ("Caption", text(caption)),
                    ("Alignment", ident("taCenter")),
                    ("AutoSize", Value::Bool(false)),
                ],
            ),
        );
    }
    add(
        app,
        f,
        g,
        "Button",
        "AnimPauseButton",
        &at(
            GX,
            y,
            110,
            BH,
            &[
                ("Caption", text("Pause")),
                ("OnClick", event("AnimPauseButtonClick")),
            ],
        ),
    );
    label(
        app,
        f,
        g,
        "AnimLabel",
        "They hold still while hidden.",
        GX + 118,
        y + 5,
        w - 118,
    );
    // Lottie.
    let g = group(
        app,
        f,
        left,
        "LottieGroup",
        "Lottie animation",
        "alClient",
        0,
        NEXT,
    );
    add(
        app,
        f,
        g,
        "LottieView",
        "LottieView1",
        &at(
            GX,
            GY,
            140,
            140,
            &[("Animation", text(ccl::lottie::SAMPLE_JSON))],
        ),
    );
    add(
        app,
        f,
        g,
        "Button",
        "LottiePauseButton",
        &at(
            GX,
            GY + 148,
            110,
            BH,
            &[
                ("Caption", text("Pause")),
                ("OnClick", event("LottiePauseButtonClick")),
            ],
        ),
    );
    add(
        app,
        f,
        g,
        "Label",
        "LottieLabel",
        &at(
            GX + 152,
            GY + 8,
            w - 152,
            120,
            &[
                (
                    "Caption",
                    text(
                        "A LottieView plays Bodymovin JSON exported from After Effects or LottieFiles: shapes, gradients, trims and masks, drawn at the screen's resolution.",
                    ),
                ),
                ("WordWrap", yes()),
                ("AutoSize", Value::Bool(false)),
            ],
        ),
    );
    media_player_group(app, f, right);
}

/// The video player: the system's media stack (Media Foundation,
/// GStreamer) plays a two-second clip shipped with the sample.
fn media_player_group(app: &mut App, f: ComponentId, p: ComponentId) {
    let g = group(app, f, p, "VideoGroup", "Video", "alClient", 0, LAST);
    add(
        app,
        f,
        g,
        "Label",
        "VideoLabel",
        &al(
            "alTop",
            15,
            TOPROW,
            &[(
                "Caption",
                text(
                    "A MediaPlayer: Space plays, the arrow keys seek and change the volume, M mutes.",
                ),
            )],
        ),
    );
    add(
        app,
        f,
        g,
        "MediaPlayer",
        "MediaPlayer1",
        &al(
            "alClient",
            0,
            FILL,
            &[
                ("FileName", text("media/clip.mp4")),
                ("Loop", yes()),
                ("OnError", event("MediaPlayer1Error")),
                ("OnStateChange", event("MediaPlayer1StateChange")),
            ],
        ),
    );
}

fn bodies() -> Vec<(&'static str, String)> {
    let glyphs: Vec<String> = GLYPHS.iter().map(|g| format!("{g:?}")).collect();
    let form_create = format!(
        r##"// The image list: the palette's own glyphs (a designer would load
// a bitmap); the toolbar, the menus and the page tree show them.
for name in [{}] {{
    // The first {} are command glyphs, the rest dialog glyphs.
    if name.chars().next().is_some_and(char::is_lowercase) {{
        self.ImageList1().add_command_glyph(name);
    }} else {{
        self.ImageList1().add_class_glyph(name);
    }}
}}
// The grid's cells, the paint box's drawing, the rich text, the print
// preview and the CSV file are set up in code.
let grid = self.StringGrid1();
let days = ["", "Mon", "Tue", "Wed", "Thu", "Fri"];
for (c, d) in days.iter().enumerate() {{
    grid.set_cell(c, 0, *d);
}}
for r in 1..6 {{
    grid.set_cell(0, r, format!("Week {{r}}"));
    for c in 1..6 {{
        grid.set_cell(c, r, (r * c * 3).to_string());
    }}
}}
self.PaintBox1().on_paint = Some(std::rc::Rc::new(|c: &mut dyn Canvas, info: &ccl::controls::PaintInfo| {{
    let r = info.client;
    let bands = 6;
    for i in 0..bands {{
        let color = [Color::Rgb(31, 119, 180), Color::Rgb(255, 127, 14), Color::Rgb(44, 160, 44), Color::Rgb(214, 39, 40), Color::Rgb(148, 103, 189), Color::Rgb(140, 86, 75)][i as usize];
        c.fill_rect(Rect::new(r.left + i * r.width() / bands, r.top, r.left + (i + 1) * r.width() / bands, r.bottom), color);
    }}
    let big = Font {{ size: 18, ..info.font.clone() }}.with_style(FontStyle::Bold);
    c.text_rect(r, "Drawn by OnPaint", &big, Color::WHITE, Alignment::Center, TextLayout::Center);
}}));
self.RichEdit1().load_rtf(SAMPLE_RTF);
// A folder of this run's own: two galleries at once must not replace each other's files.
let dir = std::env::temp_dir().join(format!("ccl-gallery-{{}}", std::process::id()));
let _ = std::fs::create_dir_all(&dir);
let csv = dir.join("people.csv");
let _ = std::fs::write(&csv, "Name,Born,Field\nAda Lovelace,1815,Mathematics\nAlan Turing,1912,Computing\nGrace Hopper,1906,Compilers\nNiklaus Wirth,1934,Pascal\nAnders Hejlsberg,1960,Delphi\n");
let people = self.controls().People;
let _ = self.People().set_prop("FileName", Value::Str(csv.display().to_string()));
if let Err(e) = self.open_data_set(people) {{
    self.status(&format!("The data page could not open its CSV file: {{e}}"));
}}
// The SQL page: a SQLite file with some orders, a table and a query on it.
let orders_db = dir.join("orders.db");
let _ = std::fs::remove_file(&orders_db);
let _ = self.GalleryDb().set_prop("DatabaseName", Value::Str(orders_db.display().to_string()));
let seed = "CREATE TABLE orders (id INTEGER PRIMARY KEY, customer TEXT, product TEXT, total REAL); INSERT INTO orders (customer, product, total) VALUES ('Harbor Foods', 'Tea', 42.5), ('Bluewater Traders', 'Coffee', 88.0), ('Harbor Foods', 'Sugar', 19.75), ('Cedar Ridge Co', 'Tea', 64.2), ('Juniper Supply', 'Cocoa', 31.0), ('Bluewater Traders', 'Tea', 27.4);";
match self.GalleryDb().execute(seed) {{
    Ok(_) => {{
        let (table, query) = (self.controls().OrdersTable, self.controls().TotalsQuery);
        let _ = self.open_data_set(table);
        let _ = self.open_data_set(query);
    }}
    Err(e) => self.status(&format!("The SQL page could not make its database: {{e}}")),
}}
// The lookup list: a MemDataSet loaded from JSON.
let json = dir.join("ccl-gallery-fields.json");
let _ = std::fs::write(&json, r#"[{{"Field":"Mathematics"}},{{"Field":"Computing"}},{{"Field":"Compilers"}},{{"Field":"Pascal"}},{{"Field":"Delphi"}}]"#);
let fields = self.controls().FieldList;
let _ = self.FieldList().set_prop("FileName", Value::Str(json.display().to_string()));
let _ = self.open_data_set(fields);
// The bindings page: products in a MemDataSet loaded from JSON; the
// bindings and list bindings show them in plain controls.
let json = dir.join("ccl-gallery-products.json");
let _ = std::fs::write(&json, r#"[{{"Name":"Keyboard","Price":49.5,"Qty":12,"InStock":true}},{{"Name":"Mouse","Price":19.25,"Qty":40,"InStock":true}},{{"Name":"Monitor","Price":219.0,"Qty":0,"InStock":false}},{{"Name":"Docking station","Price":129.9,"Qty":5,"InStock":true}},{{"Name":"Webcam","Price":64.75,"Qty":0,"InStock":false}}]"#);
let products = self.controls().Products;
let _ = self.Products().set_prop("FileName", Value::Str(json.display().to_string()));
let _ = self.open_data_set(products);
// The string grid extras: prices, links and progress.
for (r, (price, site, done)) in [("1234.5", "rust-lang.org", "10"), ("99", "lazarus-ide.org", "4"), ("15.25", "nim-lang.org", "7"), ("420", "ziglang.org", "2")].iter().enumerate() {{
    let g = self.StringGrid2();
    g.set_cell(0, r + 1, &format!("Item {{}}", r + 1));
    g.set_cell(1, r + 1, *price);
    g.set_cell(2, r + 1, *site);
    g.set_cell(3, r + 1, *done);
}}
// The log view: a few records.
let log = self.controls().LogView1;
self.with_taken_as::<ccl::logview::LogView, _>(log, |app, l| {{
    use ccl::logview::LogLevel;
    l.add(app, LogLevel::Info, "gallery", "The gallery started");
    l.add(app, LogLevel::Debug, "gallery", "Pages built");
    l.add(app, LogLevel::Warning, "data", "The data page reads a CSV file from the temporary folder");
    l.add(app, LogLevel::Error, "demo", "An error record, to show its color");
}});
// The page to start on: the first, or `--page N`; `--theme NAME` starts
// in one of the theme switcher's styles.
if let Some(theme) = std::env::args().skip_while(|a| a != "--theme").nth(1) {{
    let sb = self.controls().StatusBar1;
    self.with_taken_as::<ccl::comctrls::StatusBar, _>(sb, |app, _| set_gallery_style(app, &theme));
}}
let start = std::env::args().skip_while(|a| a != "--page").nth(1).and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
self.show_page(PAGES.get(start).unwrap_or(&PAGES[0]).1);
self.show_culture(0);
self.status("Welcome to the CCL component gallery.");"##,
        glyphs.join(", "),
        GLYPHS.len()
    );
    let mut v: Vec<(&'static str, String)> = vec![("FormCreate", form_create)];
    v.extend(BODIES.iter().map(|(n, b)| (*n, b.to_string())));
    v
}

const BODIES: &[(&str, &str)] = &[
    (
        "KpiCardClick",
        "let title = sender.title().to_string();\nself.status(&format!(\"KPI card: {title}\"));",
    ),
    (
        "OrdersHeatMapCellClick",
        "let text = sender.cell_text(args.row.max(0) as usize, args.col.max(0) as usize);\nself.status(&format!(\"Heat map: {text}\"));",
    ),
    (
        "ReleasePlanTaskChange",
        "let name = sender.task_text(args.index.max(0) as usize);\nself.status(&format!(\"Gantt: {name} now runs {} to {}\", args.start, args.finish));",
    ),
    (
        "DomainUpDown1SelectedItemChanged",
        "let t = sender.text().to_string();\nself.status(&format!(\"Domain up-down: {t}\"));",
    ),
    (
        "StringGrid2GetCellText",
        "let _ = (sender, canvas);\nif args.col == 1 && args.row > 0 && let Ok(v) = args.value.parse::<f64>() {\n    args.text = format!(\"${v:.2}\");\n}",
    ),
    (
        "StringGrid2LinkClick",
        "let site = sender.cell(args.col, args.row).to_string();\nself.status(&format!(\"Link: {site}\"));",
    ),
    (
        "RichView1LinkClick",
        "let _ = sender;\nself.status(&format!(\"RichView link: {}\", args.url));",
    ),
    (
        "MarkdownView1LinkClick",
        "let _ = sender;\nself.status(&format!(\"MarkdownView link: {} ({})\", args.url, args.kind_name()));",
    ),
    (
        "LogView1RecordDblClick",
        "let _ = sender;\nself.status(&format!(\"Log view: {}\", args.message));",
    ),
    (
        "ToastButtonClick",
        "let toast = self.controls().Toast1;\nlet shown = self.with_taken_as::<ccl::toast::Toast, _>(toast, |app, t| t.show(app)).unwrap_or(false);\nself.status(if shown { \"Toast: shown by the system.\" } else { \"Toast: the system did not show it.\" });",
    ),
    (
        "Toast1Activated",
        "let _ = (sender, args);\nself.status(\"Toast: clicked.\");",
    ),
    (
        "SayCommandExecute",
        "let p = ccl::commands::parameter(sender).to_text();\nself.status(&format!(\"Command: {p}\"));",
    ),
    (
        "AddOrderButtonClick",
        "let customers = [\"Harbor Foods\", \"Bluewater Traders\", \"Cedar Ridge Co\", \"Juniper Supply\"];\nlet secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);\nlet c = customers[(secs % 4) as usize];\nlet sql = format!(\"INSERT INTO orders (customer, product, total) VALUES ('{c}', 'Tea', 10 + abs(random()) % 90)\");\nmatch self.GalleryDb().execute(&sql) {\n    Ok(_) => {\n        let (table, query) = (self.controls().OrdersTable, self.controls().TotalsQuery);\n        self.with_taken_as::<ccl::db::sqlite::SQLiteTable, _>(table, |_, t| t.set_active(false));\n        self.with_taken_as::<ccl::db::sqlite::SQLiteQuery, _>(query, |_, q| q.set_active(false));\n        let _ = self.open_data_set(table);\n        let _ = self.open_data_set(query);\n        self.status(&format!(\"An order for {c} was added: the table and the totals follow.\"));\n    }\n    Err(e) => self.status(&format!(\"The order was not added: {e}\")),\n}",
    ),
    (
        "KindBtnClick",
        "let t = sender.get_prop(\"Caption\").map(|v| v.to_text().replace('&', \"\")).unwrap_or_default();\nself.status(&format!(\"Button kind: {t}\"));",
    ),
    (
        "StateControlClick",
        "let t = sender.get_prop(\"Caption\").map(|v| v.to_text().replace('&', \"\")).unwrap_or_default();\nself.status(&format!(\"{t}: clicked\"));",
    ),
    ("PagesChange", "self.page_changed();"),
    ("SubPagesChange", "self.page_changed();"),
    (
        "GallerySearchInvokeSearch",
        "let q = sender.get_prop(\"Text\").map(|v| v.to_text()).unwrap_or_default();\nlet q = q.trim();\nif q.is_empty() {\n    return;\n}\nif let Some(page) = find_in_gallery(q) {\n    self.show_page(page);\n    self.status(&format!(\"{q}: on the {page} page.\"));\n} else {\n    self.status(&format!(\"Nothing in the gallery is called {q:?}.\"));\n}",
    ),
    (
        "ThemeStyleGroupSelectionChanged",
        "let i = match sender.get_prop(\"ItemIndex\") {\n    Some(Value::Int(i)) => i.max(0) as usize,\n    _ => 0,\n};\nlet name = STYLE_NAMES[i.min(STYLE_NAMES.len() - 1)];\nlet sb = self.controls().StatusBar1;\nlet ok = self.with_taken_as::<ccl::comctrls::StatusBar, _>(sb, |app, _| set_gallery_style(app, name)).unwrap_or(false);\nself.ThemeActive().set_caption(format!(\"Style in effect: {name}\"));\nself.status(&if ok { format!(\"Style: {name}.\") } else { format!(\"Style {name} is not available.\") });",
    ),
    (
        "ThemeButtonClick",
        "self.status(\"Button: clicked, in the style you picked.\");",
    ),
    (
        "AccessControlEnter",
        "let mut name = sender.get_prop(\"AccessibleName\").map(|v| v.to_text()).unwrap_or_default();\nif name.is_empty() {\n    name = sender.get_prop(\"Caption\").map(|v| v.to_text().replace('&', \"\")).unwrap_or_default();\n}\nself.status(&format!(\"Focus: a screen reader says {name:?}.\"));",
    ),
    (
        "CultureComboSelect",
        "let i = sender.item_index().max(0) as usize;\nself.show_culture(i);",
    ),
    (
        "GreetActionExecute",
        "let name = self.NameEdit().text().to_string();\nself.show_message(&format!(\"Hello, {name}! (An action, run by a button.)\"));",
    ),
    (
        "NameEditChange",
        "let t = sender.text().to_string();\nself.status(&format!(\"Edit: {t}\"));",
    ),
    (
        "ClearMemoItemClick",
        "self.Memo1().set_text(\"\");\nself.status(\"Popup menu: the memo is cleared.\");",
    ),
    (
        "ResetMemoItemClick",
        "self.Memo1().set_text(&MEMO_TEXT.join(\"\\n\"));\nself.status(\"Popup menu: the memo's text is back.\");",
    ),
    (
        "ToggleBox1Click",
        "let down = matches!(sender.get_prop(\"Checked\"), Some(Value::Bool(true)));\nself.status(if down { \"Toggle box: down.\" } else { \"Toggle box: up.\" });",
    ),
    (
        "CheckBox1Click",
        "let on = sender.checked();\nlet _ = self.Memo1().set_prop(\"WordWrap\", Value::Bool(on));\nself.status(if on { \"Check box: the memo wraps its lines.\" } else { \"Check box: the memo scrolls sideways.\" });",
    ),
    (
        "RadioButtonClick",
        "let t = match sender.get_prop(\"Caption\") {\n    Some(Value::Str(s)) => s.replace('&', \"\"),\n    _ => String::new(),\n};\nself.status(&format!(\"Radio button: {t}\"));",
    ),
    (
        "RadioGroup1SelectionChanged",
        "let t = match sender.get_prop(\"ItemIndex\") {\n    Some(Value::Int(i)) => [\"Red\", \"Green\", \"Blue\"].get(i as usize).copied().unwrap_or(\"none\"),\n    _ => \"none\",\n};\nself.status(&format!(\"Radio group: {t}\"));",
    ),
    (
        "CheckGroup1ItemClick",
        "self.status(&format!(\"Check group: item {} changed.\", args.index + 1));",
    ),
    (
        "ListBox1Click",
        "let t = sender.selected_text().unwrap_or_default().to_string();\nself.status(&format!(\"List box: {t}\"));",
    ),
    (
        "ComboBox1Select",
        "let t = sender.selected_text().unwrap_or_default().to_string();\nself.status(&format!(\"Combo box: {t}\"));",
    ),
    (
        "ScrollBar1Change",
        "let p = sender.position();\nself.ScrollLabel().set_caption(format!(\"Scroll bar: {p}\"));\nself.status(&format!(\"Scroll bar: {p}\"));",
    ),
    (
        "BitBtn1Click",
        "self.status(\"A bitmap button: Kind = bkOK gives the glyph and the caption.\");",
    ),
    (
        "BitBtn2Click",
        "self.status(\"A bitmap button: Kind = bkCancel.\");",
    ),
    (
        "SpeedButton1Click",
        "self.status(\"A flat speed button: no focus, a frame when the mouse is over it.\");",
    ),
    (
        "PhoneEditChange",
        "let t = sender.edit_text();\nlet done = if sender.is_complete() { \" (complete)\" } else { \"\" };\nself.status(&format!(\"Phone: {t}{done}\"));",
    ),
    (
        "CheckListBox1ClickCheck",
        "self.status(\"Check list box: an item was checked or cleared.\");",
    ),
    (
        "ColorBox1Change",
        "let c = sender.selected();\nlet _ = self.ColorPreview().set_prop(\"BrushColor\", Value::Color(c));\nself.status(&format!(\"Color box: {}\", c.to_rfm()));",
    ),
    (
        "ColorListBox1Change",
        "let c = sender.selected();\nlet _ = self.ColorPreview().set_prop(\"BrushColor\", Value::Color(c));\nself.status(&format!(\"Color list box: {}\", c.to_rfm()));",
    ),
    (
        "TrackBar1Change",
        "let p = sender.position();\nself.ProgressBar1().set_position(p);\nself.ProgressLabel().set_caption(format!(\"Progress bar: {p} %\"));\nself.status(&format!(\"Track bar: {p}\"));",
    ),
    (
        "TreeView1Change",
        "let t = args.node.and_then(|n| sender.items().get(n).map(|n| n.text.clone())).unwrap_or_default();\nself.status(&format!(\"Tree view: {t}\"));",
    ),
    (
        "ListView1Click",
        "let t = sender.selected().map(|i| format!(\"row {}\", i + 1)).unwrap_or_default();\nself.status(&format!(\"List view: {t}\"));",
    ),
    (
        "HeaderControl1SectionClick",
        "let t = sender.sections().get(args.section).map(|s| s.text.clone()).unwrap_or_default();\nself.status(&format!(\"Header section: {t}\"));",
    ),
    (
        "TabControl1Change",
        "let i = sender.tab_index();\nlet name = [\"General\", \"Layout\", \"Colors\"].get(i as usize).copied().unwrap_or(\"\");\nself.TabLabel().set_caption(format!(\"One control, several tabs: the program changes what it shows. This is {name}.\"));\nself.status(&format!(\"Tab control: {name}\"));",
    ),
    (
        "DateTimePicker1Change",
        "let d = sender.date();\nself.MonthCalendar1().set_date(d);\nself.status(&format!(\"Date: {d}\"));",
    ),
    (
        "MonthCalendar1Change",
        "let d = sender.date();\nself.DateTimePicker1().set_date(d);\nself.status(&format!(\"Month calendar: {d}\"));",
    ),
    (
        "WebView1Message",
        "self.status(&format!(\"The page says: {}\", args.message));",
    ),
    (
        "RedrawPreviewButtonClick",
        "self.redraw_preview();\nself.status(\"Print preview: the page was drawn again.\");",
    ),
    (
        "OpenButtonClick",
        "let d = self.controls().OpenDialog1;\nif self.with_taken_as::<OpenDialog, _>(d, |app, x| x.execute(app)).unwrap_or(false) {\n    let f = self.OpenDialog1().file_name().to_string();\n    self.result(&format!(\"Open: {f}\"));\n}",
    ),
    (
        "SaveButtonClick",
        "let d = self.controls().SaveDialog1;\nif self.with_taken_as::<SaveDialog, _>(d, |app, x| x.execute(app)).unwrap_or(false) {\n    let f = self.SaveDialog1().file_name().to_string();\n    self.result(&format!(\"Save: {f}\"));\n}",
    ),
    (
        "FolderButtonClick",
        "let d = self.controls().SelectDirectoryDialog1;\nif self.with_taken_as::<ccl::dialogs::SelectDirectoryDialog, _>(d, |app, x| x.execute(app)).unwrap_or(false) {\n    let f = self.SelectDirectoryDialog1().file_name().to_string();\n    self.result(&format!(\"Folder: {f}\"));\n}",
    ),
    (
        "ColorButtonClick",
        "let d = self.controls().ColorDialog1;\nif self.with_taken_as::<ColorDialog, _>(d, |app, x| x.execute(app)).unwrap_or(false) {\n    let c = self.ColorDialog1().color();\n    self.ColorBox1().set_selected(c);\n    let _ = self.ColorPreview().set_prop(\"BrushColor\", Value::Color(c));\n    self.result(&format!(\"Color: {}\", c.to_rfm()));\n}",
    ),
    (
        "FontButtonClick",
        "let font = self.DialogMemo().ctl().font().clone();\nself.FontDialog1().set_font(font);\nlet d = self.controls().FontDialog1;\nif self.with_taken_as::<ccl::extdlgs::FontDialog, _>(d, |app, x| x.execute(app)).unwrap_or(false) {\n    let f = self.FontDialog1().font().clone();\n    self.result(&format!(\"Font: {} {}\", f.name, f.size));\n    self.DialogMemo().ctl_mut().set_font(f);\n}",
    ),
    (
        "FindButtonClick",
        "let d = self.controls().FindDialog1;\nself.with_taken_as::<ccl::extdlgs::FindDialog, _>(d, |app, x| x.execute(app));",
    ),
    (
        "ReplaceButtonClick",
        "let d = self.controls().ReplaceDialog1;\nself.with_taken_as::<ccl::extdlgs::ReplaceDialog, _>(d, |app, x| x.execute(app));",
    ),
    (
        "FindDialog1Find",
        "let (what, case) = (sender.find_text.clone(), sender.options.contains(ccl::extdlgs::FindOption::MatchCase));\nlet text = self.DialogMemo().text();\nlet found = if case { text.find(&what) } else { text.to_lowercase().find(&what.to_lowercase()) };\nmatch found {\n    Some(at) => self.result(&format!(\"Found \\\"{what}\\\" at {at}.\")),\n    None => self.result(&format!(\"\\\"{what}\\\" is not there.\")),\n}",
    ),
    (
        "ReplaceDialog1Replace",
        "let (what, with) = (sender.dlg.find_text.clone(), sender.dlg.replace_text.clone());\nlet all = sender.dlg.options.contains(ccl::extdlgs::FindOption::ReplaceAll);\nlet text = self.DialogMemo().text();\nlet n = text.matches(&what).count();\nlet new = if all { text.replace(&what, &with) } else { text.replacen(&what, &with, 1) };\nself.DialogMemo().set_text(&new);\nself.result(&format!(\"Replaced {} of {n}.\", if all { n } else { n.min(1) }));",
    ),
    (
        "PrintButtonClick",
        "let d = self.controls().PrintDialog1;\nif self.with_taken_as::<ccl::extdlgs::PrintDialog, _>(d, |app, x| x.execute(app)).unwrap_or(false) {\n    self.print_page();\n    match ccl::printers::printer(|p| p.end_doc()) {\n        Ok(()) => self.result(\"Printed.\"),\n        Err(e) => self.result(&format!(\"Not printed: {e}\")),\n    }\n}",
    ),
    (
        "PrintDocButtonClick",
        "let d = self.controls().PrintDocument1;\nmatch ccl::printdoc::preview(self, d) {\n    Ok(choice) => self.result(&format!(\"PrintDocument preview: {choice:?}\")),\n    Err(e) => self.result(&format!(\"Not printed: {e}\")),\n}",
    ),
    (
        "PreviewButtonClick",
        "self.print_page();\nmatch ccl::printers::preview_and_print(self) {\n    Ok(choice) => self.result(&format!(\"Preview: {choice:?}\")),\n    Err(e) => self.result(&format!(\"Not printed: {e}\")),\n}",
    ),
    (
        "PrinterSetupButtonClick",
        "let d = self.controls().PrinterSetupDialog1;\nif self.with_taken_as::<ccl::extdlgs::PrinterSetupDialog, _>(d, |app, x| x.execute(app)).unwrap_or(false) {\n    let (name, w, h) = ccl::printers::printer(|p| (p.printer_name().unwrap_or_default(), p.page_width(), p.page_height()));\n    self.result(&format!(\"Printer: {name}, page {w} x {h} points\"));\n}",
    ),
    (
        "PageSetupButtonClick",
        "let d = self.controls().PageSetupDialog1;\nif self.with_taken_as::<ccl::extdlgs::PageSetupDialog, _>(d, |app, x| x.execute(app)).unwrap_or(false) {\n    let r = self.PageSetupDialog1().page_rect();\n    self.result(&format!(\"The printable area: {r:?} (points)\"));\n}",
    ),
    (
        "TaskButtonClick",
        "{\n    let t = self.TaskDialog1();\n    t.title = \"Save the changes to the gallery?\".into();\n    t.text = \"A task dialog: a main instruction, text, choices and buttons.\".into();\n    t.expanded_text = \"Show details reveals this text.\".into();\n    t.footer_text = \"The footer, in gray.\".into();\n    t.verification_text = \"Do not ask again\".into();\n    t.main_icon = ccl::extdlgs::TaskDialogIcon::Question;\n    t.common_buttons = ccl::extdlgs::TaskDialogCommonButtons::of(&[ccl::extdlgs::TaskDialogCommonButton::Yes, ccl::extdlgs::TaskDialogCommonButton::No, ccl::extdlgs::TaskDialogCommonButton::Cancel]);\n    if t.radio_buttons_mut().is_empty() {\n        t.radio_buttons_mut().add().caption = \"Keep a backup\".into();\n        t.radio_buttons_mut().add().caption = \"No backup\".into();\n    }\n}\nlet d = self.controls().TaskDialog1;\nself.with_taken_as::<ccl::extdlgs::TaskDialog, _>(d, |app, x| x.execute(app));\nlet t = self.TaskDialog1();\nlet (r, choice, again) = (t.modal_result, t.radio_button, t.verification_checked);\nself.result(&format!(\"Task dialog: result {r}, choice {choice}, do not ask again: {again}\"));",
    ),
    (
        "MessageButtonClick",
        "let r = self.message_dlg(\"CCL Gallery\", \"A message dialog. Ask for a name next?\", MsgDlgType::Confirmation, MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]));\nif r == ModalResult::Yes {\n    let mut name = String::from(\"Ada\");\n    if ccl::dialogs::input_query(self, \"CCL Gallery\", \"Your name:\", &mut name) {\n        self.result(&format!(\"Input query: {name}\"));\n    }\n}",
    ),
    (
        "Timer1Timer",
        "let now = ccl::datetime::DateTime::now();\nself.ClockLabel().set_caption(ccl::datetime::format(\"dddd, d mmmm yyyy  hh:nn:ss\", now));",
    ),
    (
        "TrayCheckChange",
        "let on = sender.checked();\nlet tray = self.controls().TrayIcon1;\nself.with_taken_as::<ccl::trayicon::TrayIcon, _>(tray, |app, t| {\n    t.set_visible(on);\n    if on {\n        t.show_balloon_hint(app);\n    }\n});\nself.status(if on { \"Tray icon: shown.\" } else { \"Tray icon: hidden.\" });",
    ),
    (
        "EditButton1ButtonClick",
        "let t = sender.text().to_string();\nself.show_message(&format!(\"The edit button's text: {t}\"));",
    ),
    (
        "ValidateButtonClick",
        "let v = self.controls().Validators1;\nlet ok = self.with_taken_as::<ccl::extra::Validators, _>(v, |app, x| x.validate(app, None)).unwrap_or(false);\nlet text = if ok { \"Valid.\".to_string() } else { self.ValidationSummary1().summaries().as_slice().join(\" \") };\nself.ValidationLabel().set_caption(text.clone());\nself.status(&format!(\"Validators: {text}\"));",
    ),
    (
        "ColorButton1ColorChanged",
        "let c = sender.get_prop(\"ButtonColor\");\nself.status(&format!(\"Color button: {c:?}\"));",
    ),
    (
        "ToggleSwitch1Change",
        "let on = matches!(sender.get_prop(\"State\"), Some(Value::Ident(s)) if s == \"tssOn\");\nlet _ = self.ActivityIndicator1().set_prop(\"Animate\", Value::Bool(on));\nself.status(if on { \"Toggle switch: on; the indicator spins.\" } else { \"Toggle switch: off.\" });",
    ),
    (
        "LinkLabel1LinkClick",
        "self.status(\"A link of the link label was clicked.\");",
    ),
    (
        "NumberBox1ChangeValue",
        "let v = sender.get_prop(\"Value\");\nself.status(&format!(\"Number box: {v:?}\"));",
    ),
    (
        "SearchBox1InvokeSearch",
        "let t = sender.get_prop(\"Text\");\nself.status(&format!(\"Search for {t:?}\"));",
    ),
    (
        "DrawGrid1DrawCell",
        "// A paint-time handler: it draws the cell on the grid's canvas.\nif args.row > 0 && args.col > 0 {\n    let c = [Color::Rgb(31, 119, 180), Color::Rgb(255, 127, 14), Color::Rgb(44, 160, 44), Color::Rgb(214, 39, 40), Color::Rgb(148, 103, 189), Color::Rgb(140, 86, 75)][((args.col + args.row) % 6) as usize];\n    canvas.fill_rect(args.rect.inflate(-3, -3), c);\n    args.handled = true;\n}",
    ),
    (
        "SplitViewButtonClick",
        "let open = matches!(self.SplitView1().get_prop(\"Opened\"), Some(Value::Bool(true)));\nlet _ = self.SplitView1().set_prop(\"Opened\", Value::Bool(!open));\nself.status(if open { \"Split view: closed.\" } else { \"Split view: opened.\" });",
    ),
    (
        "CardPanel1CardChange",
        "self.status(\"The card panel shows another card.\");",
    ),
    (
        "BackdropGroupSelectionChanged",
        "let (b, name) = match sender.get_prop(\"ItemIndex\") {\n    Some(Value::Int(1)) => (ccl::forms::Backdrop::Mica, \"Mica\"),\n    Some(Value::Int(2)) => (ccl::forms::Backdrop::MicaAlt, \"Mica Alt\"),\n    Some(Value::Int(3)) => (ccl::forms::Backdrop::Acrylic, \"Acrylic\"),\n    _ => (ccl::forms::Backdrop::None, \"none\"),\n};\nlet f = self.controls().form;\nif let Some(form) = self.form_mut(f) {\n    form.form_mut().set_backdrop(b);\n}\nself.status(&format!(\"Backdrop: {name} (Windows 11; solid elsewhere and in high contrast).\"));",
    ),
    (
        "TitleBarGroupSelectionChanged",
        "use ccl::forms::TitleBarTheme;\nlet t = match sender.get_prop(\"ItemIndex\") {\n    Some(Value::Int(1)) => TitleBarTheme::System,\n    Some(Value::Int(2)) => TitleBarTheme::Light,\n    Some(Value::Int(3)) => TitleBarTheme::Dark,\n    _ => TitleBarTheme::Default,\n};\nlet f = self.controls().form;\nif let Some(form) = self.form_mut(f) {\n    form.form_mut().set_title_bar_theme(t);\n}\nself.status(\"The title bar follows the choice.\");",
    ),
    (
        "AccentCaptionCheckClick",
        "let c = if sender.checked() { Color::ACCENT } else { Color::DEFAULT };\nlet f = self.controls().form;\nif let Some(form) = self.form_mut(f) {\n    form.form_mut().set_border_color(c);\n}\nself.status(\"The window's border: the accent color, or the system's.\");",
    ),
    (
        "AccentButtonClick",
        "let f = self.controls().form;\nlet on = self.form(f).is_some_and(|x| x.form().caption_color() == Color::ACCENT);\nif let Some(form) = self.form_mut(f) {\n    form.form_mut().set_caption_color(if on { Color::DEFAULT } else { Color::ACCENT });\n}\nself.status(if on { \"The title bar has the system's color again.\" } else { \"The title bar has the accent color.\" });",
    ),
    (
        "CornersComboSelect",
        "use ccl::forms::WindowCorners;\nlet c = match sender.item_index() {\n    1 => WindowCorners::Round,\n    2 => WindowCorners::RoundSmall,\n    3 => WindowCorners::Square,\n    _ => WindowCorners::Default,\n};\nlet f = self.controls().form;\nif let Some(form) = self.form_mut(f) {\n    form.form_mut().set_corners(c);\n}\nself.status(\"The window's corners changed.\");",
    ),
    (
        "TransitionComboSelect",
        "use ccl::transition::Transition;\nlet t = [Transition::None, Transition::Fade, Transition::SlideLeft, Transition::SlideRight, Transition::SlideUp, Transition::SlideDown, Transition::Zoom];\nlet i = sender.item_index().clamp(0, 6) as usize;\nself.LookCards().set_transition(t[i]);\nself.status(\"Press Next card to see the transition.\");",
    ),
    (
        "LookNextButtonClick",
        "let c = self.controls().LookCards;\nself.with_taken_as::<ccl::cardpanel::CardPanel, _>(c, |app, x| x.next_card(app));",
    ),
    (
        "NextCardButtonClick",
        "let c = self.controls().CardPanel1;\nself.with_taken_as::<ccl::cardpanel::CardPanel, _>(c, |app, x| x.next_card(app));",
    ),
    (
        "NextPageButtonClick",
        "let i = match self.Notebook1().get_prop(\"PageIndex\") {\n    Some(Value::Int(i)) => i,\n    _ => 0,\n};\nlet _ = self.Notebook1().set_prop(\"PageIndex\", Value::Int((i + 1) % 2));\nself.status(&format!(\"Notebook: page {}\", (i + 1) % 2 + 1));",
    ),
    (
        "CategoryPanelExpand",
        "self.status(\"A category panel opened.\");",
    ),
    (
        "CaptionPanel1ButtonClick",
        "let _ = self.CaptionPanel1().set_prop(\"Visible\", Value::Bool(false));\nself.status(\"The caption panel's close button hid it.\");",
    ),
    (
        "ShowCaptionPanelButtonClick",
        "let _ = self.CaptionPanel1().set_prop(\"Visible\", Value::Bool(true));\nself.status(\"The caption panel is back.\");",
    ),
    (
        "ControlList1BeforeDrawItem",
        "self.ItemLabel().set_caption(format!(\"Row {} of the control list\", args.index + 1));",
    ),
    (
        "TabBar1Change",
        "let i = sender.get_prop(\"TabIndex\");\nlet name = match i { Some(Value::Int(i)) => [\"Home\", \"Insert\", \"View\"].get(i as usize).copied().unwrap_or(\"\"), _ => \"\" };\nself.TabBarLabel().set_caption(format!(\"The {name} tab is chosen.\"));\nself.status(&format!(\"Tab bar: {name}\"));",
    ),
    (
        "TabSet1Change",
        "let i = sender.get_prop(\"TabIndex\");\nlet n = match i { Some(Value::Int(i)) => i + 1, _ => 1 };\nself.TabSetLabel().set_caption(format!(\"Sheet{n} is chosen.\"));\nself.status(&format!(\"Tab set: Sheet{n}\"));",
    ),
    (
        "ButtonGroup1ButtonClicked",
        "self.status(\"A button of the button group was clicked.\");",
    ),
    (
        "CategoryButtons1ButtonClicked",
        "self.status(\"A category button was clicked.\");",
    ),
    (
        "NavigationPane1Change",
        "self.status(\"The navigation pane shows another page.\");",
    ),
    (
        "PageList1Change",
        "self.status(\"The page list shows another page.\");",
    ),
    (
        "Wizard1FinishButtonClick",
        "self.status(\"The wizard is finished.\");",
    ),
    (
        "ButtonPanel1ButtonClick",
        "self.status(\"A button of the button panel was clicked.\");",
    ),
    (
        "CalendarButtonClick",
        "let d = self.controls().CalendarDialog1;\nif self.with_taken_as::<ccl::dateedit::CalendarDialog, _>(d, |app, x| x.execute(app)).unwrap_or(false) {\n    let v = self.CalendarDialog1().get_prop(\"Date\");\n    self.result(&format!(\"Calendar: {v:?}\"));\n}",
    ),
    (
        "CalculatorButtonClick",
        "let d = self.controls().CalculatorDialog1;\nif self.with_taken_as::<ccl::calcedit::CalculatorDialog, _>(d, |app, x| x.execute(app)).unwrap_or(false) {\n    let v = self.CalculatorDialog1().get_prop(\"Value\");\n    self.result(&format!(\"Calculator: {v:?}\"));\n}",
    ),
    (
        "ProgressButtonClick",
        "let d = self.controls().ProgressDialog1;\nlet done = self.with_taken_as::<ccl::extra::ProgressDialog, _>(d, |app, x| x.execute(app)).unwrap_or(false);\nself.result(if done { \"Progress: done.\" } else { \"Progress: canceled.\" });",
    ),
    (
        "ProgressDialog1Progress",
        "args.position += 2;\nargs.continue_ = args.position < 100;",
    ),
    (
        "DSAButtonClick",
        "let d = self.controls().DSADialog1;\nlet r = self.with_taken_as::<ccl::extra::DSADialog, _>(d, |app, x| x.execute(app));\nself.result(&format!(\"Don't show again: {r:?}\"));",
    ),
    (
        "LoginButtonClick",
        "let d = self.controls().LoginDialog1;\nif self.with_taken_as::<ccl::extra::LoginDialog, _>(d, |app, x| x.execute(app)).unwrap_or(false) {\n    let u = self.LoginDialog1().get_prop(\"UserName\");\n    self.result(&format!(\"Logged in: {u:?}\"));\n}",
    ),
    (
        "DualListButtonClick",
        "let d = self.controls().DualListDialog1;\nif self.with_taken_as::<ccl::extra::DualListDialog, _>(d, |app, x| x.execute(app)).unwrap_or(false) {\n    let v = self.DualListDialog1().get_prop(\"List2\");\n    self.result(&format!(\"Chosen: {v:?}\"));\n}",
    ),
    (
        "IdleTimer1Timer",
        "let now = ccl::datetime::format(\"hh:nn:ss\", ccl::datetime::DateTime::now());\nself.IdleLabel().set_caption(format!(\"The idle timer fired at {now}: nothing happened for 3 s.\"));",
    ),
    (
        "BalloonButtonClick",
        "let b = self.controls().BalloonHint1;\nlet at = self.controls().BalloonButton.id();\nself.with_taken_as::<ccl::balloonhint::BalloonHint, _>(b, |app, x| x.show_hint(app, at));",
    ),
    (
        "AlertButtonClick",
        "let a = self.controls().DesktopAlert1;\nself.with_taken_as::<ccl::notifier::DesktopAlert, _>(a, |app, x| x.execute(app));",
    ),
    (
        "NotifierButtonClick",
        "let n = self.controls().PopupNotifier1;\nself.with_taken_as::<ccl::notifier::PopupNotifier, _>(n, |app, x| x.show(app));",
    ),
    (
        "ApplicationEvents1Activate",
        "self.status(\"The application is active again (ApplicationEvents.OnActivate).\");",
    ),
    (
        "ClipboardMonitor1Change",
        "self.status(\"The clipboard changed (ClipboardMonitor).\");",
    ),
    (
        "DateEdit1AcceptDate",
        "self.status(\"Date edit: a date was picked.\");",
    ),
    (
        "CalcEdit1AcceptValue",
        "self.status(\"Calc edit: a value was accepted.\");",
    ),
    (
        "CheckComboBox1ItemChange",
        "self.status(\"Check combo box: an item was checked or cleared.\");",
    ),
    (
        "EvenCheckValidate",
        "args.valid = args.value.to_string().trim().parse::<i64>().is_ok_and(|n| n % 2 == 0);",
    ),
    (
        "ExitItemClick",
        "let form = self.controls().form;\nself.close_form(form);",
    ),
    (
        "ChipGroup1SelectionChange",
        "self.status(&format!(\"Chips: {}\", sender.checked_captions().join(\", \")));",
    ),
    (
        "Chip1Change",
        "let on = matches!(sender.get_prop(\"Checked\"), Some(Value::Bool(true)));\nself.status(if on { \"Filter chip: on.\" } else { \"Filter chip: off.\" });",
    ),
    (
        "Chip2Close",
        "let _ = (sender, args);\nself.status(\"The chip was closed.\");",
    ),
    (
        "InboxButtonClick",
        "let n = match self.Badge1().get_prop(\"Count\") {\n    Some(Value::Int(n)) => n,\n    _ => 0,\n};\nlet _ = self.Badge1().set_prop(\"Count\", Value::Int(n + 1));\nself.status(&format!(\"Badge: {} unread messages\", n + 1));",
    ),
    (
        "Rating1Change",
        "self.status(&format!(\"Rating: {}\", sender.value_text()));",
    ),
    (
        "EmptyState1Action",
        "let _ = sender;\nself.status(\"Empty state: write a message.\");",
    ),
    (
        "Stepper1StepClick",
        "let _ = sender;\nself.status(&format!(\"Stepper: step {}\", args.index + 1));",
    ),
    (
        "StepBackButtonClick",
        "let i = match self.Stepper1().get_prop(\"CurrentStep\") {\n    Some(Value::Int(i)) => i,\n    _ => 0,\n};\nlet _ = self.Stepper1().set_prop(\"CurrentStep\", Value::Int((i - 1).max(0)));",
    ),
    (
        "StepNextButtonClick",
        "let i = match self.Stepper1().get_prop(\"CurrentStep\") {\n    Some(Value::Int(i)) => i,\n    _ => 0,\n};\nlet _ = self.Stepper1().set_prop(\"CurrentStep\", Value::Int((i + 1).min(4)));",
    ),
    (
        "Breadcrumb1ItemClick",
        "let _ = sender;\nself.status(&format!(\"Breadcrumb: item {}\", args.index + 1));",
    ),
    (
        "ReloadButtonClick",
        "let _ = self.SkeletonPanel1().set_prop(\"Loading\", Value::Bool(true));\nlet _ = self.SkeletonTimer().set_prop(\"Enabled\", Value::Bool(true));\nself.status(\"Loading...\");",
    ),
    (
        "SkeletonTimerTimer",
        "let _ = self.SkeletonTimer().set_prop(\"Enabled\", Value::Bool(false));\nlet _ = self.SkeletonPanel1().set_prop(\"Loading\", Value::Bool(false));\nself.status(\"Loaded.\");",
    ),
    (
        "CommandPalette1Execute",
        "let _ = sender;\nmatch args.tag {\n    2 => {\n        let _ = self.SkeletonPanel1().set_prop(\"Loading\", Value::Bool(true));\n        let _ = self.SkeletonTimer().set_prop(\"Enabled\", Value::Bool(true));\n    }\n    3 => self.show_message(\"The CCL Component Gallery\\n\\nEvery component of the Common Component Library on one form, made with Final Forge.\"),\n    _ => self.status(&format!(\"Command palette: {}\", args.caption)),\n}",
    ),
    (
        "AnimPauseButtonClick",
        "let on = matches!(self.ApngImage().get_prop(\"Animate\"), Some(Value::Bool(true)));\nlet _ = self.ApngImage().set_prop(\"Animate\", Value::Bool(!on));\nlet _ = self.WebPImage().set_prop(\"Animate\", Value::Bool(!on));\nself.AnimPauseButton().set_caption(if on { \"Play\" } else { \"Pause\" });",
    ),
    (
        "LottiePauseButtonClick",
        "let lv = self.controls().LottieView1;\nlet playing = self.with_taken_as::<ccl::lottie::LottieView, _>(lv, |_, v| {\n    if v.playing() {\n        v.pause();\n    } else {\n        v.play();\n    }\n    v.playing()\n}).unwrap_or(false);\nself.LottiePauseButton().set_caption(if playing { \"Pause\" } else { \"Play\" });",
    ),
    (
        "MediaPlayer1Error",
        "let _ = sender;\nself.status(&format!(\"Media player: {}\", args.message));",
    ),
    (
        "MediaPlayer1StateChange",
        "if let Some(Value::Ident(state)) = sender.get_prop(\"State\") {\n    let state = state.trim_start_matches(\"ms\").to_lowercase();\n    if state != \"opening\" {\n        self.status(&format!(\"Media player: {state}\"));\n    }\n}",
    ),
    (
        "AboutItemClick",
        "self.show_message(\"The CCL Component Gallery\\n\\nEvery component of the Common Component Library on one form, made with Final Forge.\");",
    ),
];

/// The gallery's own code.
fn helpers() -> String {
    let pages: Vec<String> = NAV
        .iter()
        .enumerate()
        .flat_map(|(c, (_, p))| p.iter().map(move |p| format!("({c}, {:?})", p.0)))
        .collect();
    let categories: Vec<String> = NAV.iter().map(|(c, _)| format!("{c:?}")).collect();
    let memo: Vec<String> = MEMO_TEXT.iter().map(|l| format!("{l:?}")).collect();
    // Every class, with the first page that has one (for the search box).
    let mut index: Vec<(String, &'static str)> = Vec::new();
    TRACK.with(|t| {
        for (page, class) in &t.borrow().made {
            if !page.is_empty() && !index.iter().any(|(c, _)| c == class) {
                index.push((class.clone(), page_by_name(page)));
            }
        }
    });
    let index: Vec<String> = index
        .iter()
        .map(|(c, p)| format!("({c:?}, {p:?})"))
        .collect();
    let subs: Vec<String> = (0..NAV.len())
        .map(|i| format!("{i} => c.SubPages{i}.into(),"))
        .collect();
    let styles: Vec<String> = STYLES.iter().map(|s| format!("{s:?}")).collect();
    let cultures: Vec<String> = CULTURES.iter().map(|s| format!("{s:?}")).collect();
    let helpers = HELPERS.replace("@STYLES@", &styles.join(", "));
    format!(
        r#"
/// The categories, the tabs of the page control.
const CATEGORIES: &[&str] = &[{}];

/// The pages: their category's index and their caption, in the order of
/// the tabs (and of `--page N`).
const PAGES: &[(usize, &str)] = &[{}];

/// The classes on the pages, for the search box: a class and the caption
/// of the first page that has one.
const INDEX: &[(&str, &str)] = &[{}];

/// The cultures of the culture preview.
const CULTURES: &[&str] = &[{}];

/// The memo's text, for its popup menu's "Put the text back".
const MEMO_TEXT: &[&str] = &[{}];

impl GalleryForm {{
    /// The page control of category `category`.
    fn sub_pages(&self, category: usize) -> ComponentId {{
        let c = self.controls();
        match category {{
            {}
            _ => c.SubPages0.into(),
        }}
    }}
}}
{}"#,
        categories.join(", "),
        pages.join(", "),
        index.join(", "),
        cultures.join(", "),
        memo.join(", "),
        subs.join("\n            "),
        helpers
    )
}

/// The RTF the RichView shows.
const RENDERED_RTF: &str = r#"{\rtf1\ansi\deff0{\fonttbl{\f0 Segoe UI;}{\f1 Consolas;}}{\colortbl ;\red5\green99\blue193;\red200\green0\blue0;}\pard\sa120{\fs32\b A rich view}\par\pard\sa120{\fs20 Read-only RTF with }{\fs20\b bold}{\fs20 , }{\fs20\i italic}{\fs20 , }{\fs20\cf2 color}{\fs20 , }{\f1\fs20 another font}{\fs20  and a }{\field{\*\fldinst HYPERLINK \"https://www.rust-lang.org\"}{\fldrslt{\fs20\cf1\ul link}}}{\fs20 .}\par\pard\li360\fi-360{\pntext\'b7\tab}{\*\pn\pnlvlblt}{\fs20 A bulleted item}\par\pard\li360\fi-360{\pntext 2.\tab}{\*\pn\pnlvlbody\pndec}{\fs20 and a numbered one}\par\pard\sa120\par\trowd\clbrdrt\brdrs\clbrdrl\brdrs\clbrdrb\brdrs\clbrdrr\brdrs\cellx2400\clbrdrt\brdrs\clbrdrl\brdrs\clbrdrb\brdrs\clbrdrr\brdrs\cellx4800\pard\intbl{\fs20\b Widget}\cell{\fs20\b Shows}\cell\row\trowd\clbrdrt\brdrs\clbrdrl\brdrs\clbrdrb\brdrs\clbrdrr\brdrs\cellx2400\clbrdrt\brdrs\clbrdrl\brdrs\clbrdrb\brdrs\clbrdrr\brdrs\cellx4800\pard\intbl{\fs20 RichView}\cell{\fs20 RTF}\cell\row\pard\qr{\fs20\i Right aligned.}\par}"#;

const HELPERS: &str = r##"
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
const STYLE_NAMES: &[&str] = &[@STYLES@];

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
                S::BtnText | S::WindowText | S::MenuText | S::InfoText | S::CaptionText | S::InactiveCaptionText => 0xFFFFFF,
                S::BtnShadow | S::BtnHighlight | S::WindowFrame | S::ActiveBorder | S::InactiveBorder | S::DkShadow3D | S::Light3D => 0xFFFFFF,
                _ => 0x000000,
            };
            st.set_color(*s, Some(Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)));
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
    let by = |test: &dyn Fn(&str) -> bool| INDEX.iter().find(|(class, _)| test(&class.to_lowercase())).map(|(_, page)| *page);
    by(&|c| c == q)
        .or_else(|| by(&|c| c.starts_with(&q)))
        .or_else(|| by(&|c| c.contains(&q)))
        .or_else(|| PAGES.iter().find(|(_, page)| page.to_lowercase().contains(&q)).map(|(_, page)| *page))
}

// Not handlers: the form's own methods.
impl GalleryForm {
    /// Shows the page whose caption is `caption`: its category's tab, then
    /// the page in that tab.
    fn show_page(&mut self, caption: &str) -> bool {
        let Some(&(category, _)) = PAGES.iter().find(|p| p.1 == caption) else { return false };
        let top = self.controls().Pages;
        self.with_taken_as::<PageControl, _>(top, |app, p| p.select_page_index(app, category));
        let sub = self.sub_pages(category);
        self.with_taken_as::<PageControl, _>(sub, |app, p| {
            let i = p.pages(app).iter().position(|id| app.get::<TabSheet>(*id).is_some_and(|s| s.ctl.caption() == caption));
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
        let Some(category) = self.with_taken_as::<PageControl, _>(top, |app, p| p.active_page_index(app)).flatten() else { return };
        let sub = self.sub_pages(category);
        let page = self
            .with_taken_as::<PageControl, _>(sub, |app, p| p.active_page_index(app).and_then(|i| p.pages(app).get(i).copied()).and_then(|id| app.get::<TabSheet>(id).map(|s| s.ctl.caption().to_string())))
            .flatten()
            .unwrap_or_default();
        let name = CATEGORIES[category.min(CATEGORIES.len() - 1)];
        self.StatusBar1().set_panel_text(0, &if name == page { page.clone() } else { format!("{name} > {page}") });
        // The preview draws the page for the printer, laid out by now.
        if page == "Web and Print Preview" {
            self.redraw_preview();
        }
    }
    /// The culture preview: a culture's number, money, date and greeting.
    fn show_culture(&mut self, i: usize) {
        let i = i.min(CULTURES.len() - 1);
        let Some(fs) = ccl::i18n::FormatSettings::for_culture(CULTURES[i]) else { return };
        let now = ccl::datetime::DateTime::now();
        self.CultureNumber().set_caption(fs.format_float("#,##0.00", 1234567.891));
        self.CultureMoney().set_caption(fs.format_currency(1234.5));
        self.CultureDate().set_caption(fs.format_date_time("dddd, d mmmm yyyy", now));
        self.CultureGreeting().set_caption(GREETINGS[i]);
        self.status(&format!("Culture {}: numbers, money and dates follow its settings.", CULTURES[i]));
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
            let heading = Font { name: "Arial".into(), size: 20, ..Font::default() }.with_style(FontStyle::Bold);
            c.text_out(Point::new(72, 72), "The CCL Component Gallery", &heading, Color::BLACK);
            let body = Font { name: "Arial".into(), size: 11, ..Font::default() };
            c.text_out(Point::new(72, 110), "Printed with ccl::printers: the same canvas as the screen.", &body, Color::Rgb(60, 60, 60));
            c.line(Point::new(72, 130), Point::new(523, 130), Color::Rgb(0, 102, 204), ccl::graphics::PenStyle::Solid);
        });
        // The chart's data, drawn as bars.
        let quarters = ["Q1", "Q2", "Q3", "Q4"];
        let years = [("2025", [12, 18, 15, 22]), ("2026", [14, 21, 19, 27])];
        ccl::printers::printer(|p| {
            let c = p.canvas();
            let font = Font { name: "Arial".into(), size: 10, ..Font::default() };
            let base = 420;
            c.text_out(Point::new(72, 160), "Sales by quarter (units)", &Font { size: 13, ..font.clone() }.with_style(FontStyle::Bold), Color::BLACK);
            for (q, name) in quarters.iter().enumerate() {
                let x = 90 + q as i32 * 110;
                for (k, (_, values)) in years.iter().enumerate() {
                    let h = values[q] * 8;
                    c.fill_rect(Rect::new(x + k as i32 * 40, base - h, x + k as i32 * 40 + 34, base), GALLERY_PALETTE[k]);
                }
                c.text_out(Point::new(x + 26, base + 8), name, &font, Color::BLACK);
            }
            c.line(Point::new(80, base), Point::new(523, base), Color::Rgb(90, 90, 90), ccl::graphics::PenStyle::Solid);
            for (k, (year, _)) in years.iter().enumerate() {
                let y = base + 36 + k as i32 * 18;
                c.fill_rect(Rect::new(90, y, 102, y + 12), GALLERY_PALETTE[k]);
                c.text_out(Point::new(110, y), year, &font, Color::BLACK);
            }
        });
    }
}
"##;

/* test support, used by the language crates' tests */
/// A project whose form holds every palette class (and the classes
/// their parents and editors make, and a standard action) with every
/// event bound, its unit's handler stubs written as the designer
/// writes them.  Returns the project's features too.
#[doc(hidden)]
pub fn every_class_project(dir: &Path, bind_events: bool) -> (PathBuf, Vec<&'static str>) {
    let mut app = App::headless();
    let f = app.create_form::<ccl::forms::Form>().id();
    app.get_dyn_mut(f)
        .unwrap()
        .base_mut()
        .set_name("EveryClassForm");
    // Children go into the parent their class needs.
    let parent_class = |class: &str| match class {
        "Card" => Some("CardPanel"),
        "Page" => Some("Notebook"),
        "CategoryPanel" | "RollOut" => Some("CategoryPanelGroup"),
        "TabSheet" => Some("PageControl"),
        "ToolButton" => Some("ToolBar"),
        "NavPanePage" => Some("NavigationPane"),
        "WizardPage" => Some("Wizard"),
        _ => None,
    };
    let mut classes = super::shared::palette_classes();
    classes.extend(["NavPanePage", "WizardPage", "GroupHeader", "RollOut"].map(String::from));
    let mut made: Vec<(String, ComponentId)> = Vec::new();
    for class in &classes {
        let parent = parent_class(class)
            .and_then(|p| made.iter().find(|(c, _)| c == p).map(|(_, id)| *id))
            .unwrap_or(f);
        let name = format!("{}1", class);
        let id = add(&mut app, f, parent, class, &name, &[]);
        made.push((class.clone(), id));
    }
    // A standard action in the action list.
    let list = made.iter().find(|(c, _)| c == "ActionList").unwrap().1;
    let copy = add(&mut app, f, f, "EditCopy", "EditCopy1", &[]);
    app.with_taken(copy, |app, c| c.set_parent_component(app, Some(list)));
    // An SVG picture.
    let svg = b"<svg xmlns='http://www.w3.org/2000/svg' width='16' height='16'><rect width='16' height='16' fill='red'/></svg>";
    let image = made.iter().find(|(c, _)| c == "Image").unwrap().1;
    set(
        &mut app,
        image,
        "Picture",
        Value::Picture(Some(
            ccl::graphics::Image::from_data(svg).expect("an SVG decoder"),
        )),
    );
    // Every event of every component bound to a handler of its own.
    let ids: Vec<ComponentId> = std::iter::once(f).chain(app.registry.owned_by(f)).collect();
    for id in ids.into_iter().filter(|_| bind_events) {
        let (name, events) = {
            let c = app.get_dyn(id).unwrap();
            (
                c.name().to_string(),
                c.prop_list()
                    .into_iter()
                    .filter(|p| p.kind == ccl::reflect::PropKind::Event)
                    .map(|p| p.name)
                    .collect::<Vec<_>>(),
            )
        };
        for e in events {
            set(
                &mut app,
                id,
                e,
                event(&format!("{name}{}", e.strip_prefix("On").unwrap_or(e))),
            );
        }
    }
    let unit = unit_files(&app, f, "every_class", "", &[], true).unwrap();
    let mut features = super::codegen::features_for_form(&unit.rfm);
    features.sort();
    let rfm = write_project(dir, &[unit]).unwrap();
    (rfm, features)
}

#[cfg(test)]
mod tests {
    use super::*;

    // `gallery_builds` lives in `final-forge`'s suite (tests/suite/rust_builds.rs): the
    // Rust code generation that writes the Cargo.toml is registered there, not here.

    /// The bindings page works without a line of code: loaded back, the
    /// track bar drives its label and the products show in the plain
    /// controls, the template and both lists.
    #[test]
    fn the_gallery_bindings_page_works() {
        let dir = std::env::temp_dir().join(format!("ccl-gallery-bindings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let rfm = gallery_sample(&dir).unwrap();
        let form_text = std::fs::read_to_string(&rfm).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        let mut app = App::headless();
        let root = ccl::rfm::load(&mut app, &form_text).unwrap().root.unwrap();
        let find = |app: &App, name: &str| {
            app.find_component(root, name)
                .unwrap_or_else(|| panic!("no {name}"))
        };
        let prop = |app: &App, name: &str, p: &str| {
            app.get_dyn(find(app, name))
                .and_then(|c| c.get_prop(p))
                .unwrap_or_else(|| panic!("{name}.{p}"))
        };
        app.idle();
        assert_eq!(prop(&app, "VolumeLabel", "Caption"), text("Volume: 40 %"));
        assert_eq!(prop(&app, "VolumeBar", "Position"), int(40));
        let track = find(&app, "VolumeTrack");
        app.get_dyn_mut(track)
            .unwrap()
            .set_prop("Position", int(75))
            .unwrap();
        let check = find(&app, "TrackEnabledCheck");
        app.get_dyn_mut(check)
            .unwrap()
            .set_prop("Checked", Value::Bool(false))
            .unwrap();
        app.idle();
        assert_eq!(prop(&app, "VolumeLabel", "Caption"), text("Volume: 75 %"));
        assert_eq!(prop(&app, "VolumeBar", "Position"), int(75));
        assert_eq!(prop(&app, "VolumeTrack", "Enabled"), Value::Bool(false));
        // No products yet: the template's fallback.
        assert_eq!(
            prop(&app, "ProductSummaryLabel", "Caption"),
            text("(no product)")
        );
        let products = find(&app, "Products");
        app.with_taken_as::<ccl::db::MemDataSet, _>(products, |_, m| m.load_from_json(r#"[{"Name":"Keyboard","Price":49.5,"Qty":12,"InStock":true},{"Name":"Mouse","Price":19.25,"Qty":40,"InStock":false}]"#)).unwrap().unwrap();
        app.idle();
        assert_eq!(prop(&app, "ProductNameEdit", "Text"), text("Keyboard"));
        assert_eq!(prop(&app, "ProductQtyEdit", "Value"), int(12));
        assert_eq!(
            prop(&app, "ProductInStockCheck", "Checked"),
            Value::Bool(true)
        );
        assert_eq!(
            prop(&app, "ProductSummaryLabel", "Caption"),
            text("Keyboard: 49.50 x 12")
        );
        let list = app
            .get::<ccl::stdctrls::ListBox>(find(&app, "ProductList"))
            .unwrap();
        assert_eq!(list.items().as_slice(), ["Keyboard", "Mouse"]);
        let view = app
            .get::<ccl::comctrls::ListView>(find(&app, "ProductView"))
            .unwrap();
        assert_eq!(view.items().len(), 2);
        assert_eq!(view.items()[1].sub_items, ["19.25", "40", "False"]);
    }

    /// The classes of an `.rfm` (`object Name: Class`).
    fn classes_of(rfm: &str) -> std::collections::BTreeSet<String> {
        rfm.lines()
            .filter_map(|l| {
                l.trim_start()
                    .split_once(':')
                    .filter(|(head, _)| {
                        ["object", "inherited", "inline"]
                            .iter()
                            .any(|k| head.trim_start().starts_with(k))
                    })
                    .map(|(_, c)| {
                        c.trim()
                            .split(['[', ' '])
                            .next()
                            .unwrap_or_default()
                            .to_string()
                    })
            })
            .collect()
    }

    /// The registered classes the gallery does not show, and why not: the
    /// ones with no face of their own that a form never holds, classes
    /// of another platform, and base classes.  Anything else registered
    /// must be on a page (the class line of each page names them).
    const NOT_SHOWN: &[(&str, &str)] = &[
        (
            "Ribbon",
            "Its tabs, groups and buttons are filled in from code (the IDE builds them from its command registry); the designer has no editor for them yet.",
        ),
        (
            "OverlayPanel",
            "The translucent drop preview a DockHost (and the IDE's tab groups) shows while a tab is dragged; made by DropOverlay, never placed by hand.",
        ),
        (
            "DataModule",
            "A design-time container for data components (File > New > Data Module); a form never holds one.",
        ),
        (
            "Frame",
            "A reusable form fragment placed through inline frames, not a component dropped on a page (the Command Panels page shows an EmbeddedFormPanel hosting a form).",
        ),
        (
            "RollOut",
            "The JVCL name of CategoryPanel: the same class, saved as CategoryPanel (shown on the Containers page).",
        ),
        (
            "GroupHeader",
            "The JVCL name of DividerBevel: the same class, saved as DividerBevel (shown on the Containers page).",
        ),
        (
            "ErrorControl",
            "The marker an ErrorIndicator makes for each invalid control (the Validation page shows it at work); never placed by hand.",
        ),
        (
            "WindowClose",
            "Acts on the child windows of an MDI form; the gallery is not an MDI application (the Actions page says where to see them).",
        ),
        (
            "WindowCascade",
            "Acts on the child windows of an MDI form; the gallery is not an MDI application.",
        ),
        (
            "WindowTileHorizontal",
            "Acts on the child windows of an MDI form; the gallery is not an MDI application.",
        ),
        (
            "WindowTileVertical",
            "Acts on the child windows of an MDI form; the gallery is not an MDI application.",
        ),
        (
            "WindowArrange",
            "Acts on the child windows of an MDI form; the gallery is not an MDI application.",
        ),
        (
            "WindowMinimizeAll",
            "Acts on the child windows of an MDI form; the gallery is not an MDI application.",
        ),
        (
            "ParquetDataSet",
            "Needs the Parquet and Arrow engine (feature db-parquet, a large dependency); the sample links CSV and SQLite only.",
        ),
        (
            "PostgreSQLConnection",
            "Needs a running PostgreSQL server; works like SQLiteConnection.",
        ),
        (
            "PostgreSQLTable",
            "Needs a running PostgreSQL server; works like SQLiteTable.",
        ),
        (
            "PostgreSQLQuery",
            "Needs a running PostgreSQL server; works like SQLiteQuery.",
        ),
        (
            "MySQLConnection",
            "Needs a running MySQL server; works like SQLiteConnection.",
        ),
        (
            "MySQLTable",
            "Needs a running MySQL server; works like SQLiteTable.",
        ),
        (
            "MySQLQuery",
            "Needs a running MySQL server; works like SQLiteQuery.",
        ),
        (
            "ODBCConnection",
            "Needs an ODBC driver manager and a data source on the machine; works like SQLiteConnection.",
        ),
        (
            "ODBCTable",
            "Needs an ODBC driver manager and a data source; works like SQLiteTable.",
        ),
        (
            "ODBCQuery",
            "Needs an ODBC driver manager and a data source; works like SQLiteQuery.",
        ),
        (
            "StoredProc",
            "Calls a server's stored procedure; SQLite has none, so it needs a PostgreSQL or MySQL server.",
        ),
        (
            "EventAlerter",
            "Listens for a server's notifications (PostgreSQL LISTEN); needs a server.",
        ),
        (
            "SQLTransaction",
            "A non-visual helper of SQL connections (transactions, isolation); no face of its own, configured in the designer: see docs for the data package.",
        ),
        (
            "SQLScript",
            "A non-visual helper that runs a SQL script on a connection; no face of its own, configured in the designer.",
        ),
        (
            "UpdateSQL",
            "A non-visual helper that holds the INSERT, UPDATE and DELETE statements of a query; no face of its own.",
        ),
        (
            "MetaInfoQuery",
            "A non-visual query over a connection's schema (tables, columns, indexes); the SQL tools of Final Forge use it.",
        ),
        (
            "SchemaAdapter",
            "A non-visual helper that maps schema changes between datasets; no face of its own.",
        ),
        (
            "BatchMove",
            "A non-visual helper that copies records between datasets; no face of its own.",
        ),
        (
            "LocalSQL",
            "A non-visual engine that runs SQL over datasets in memory; no face of its own.",
        ),
        (
            "LocalSQLQuery",
            "A non-visual query on a LocalSQL engine; no face of its own.",
        ),
        (
            "TraceFile",
            "A non-visual logger of a connection's SQL statements to a file; no face of its own.",
        ),
    ];

    /// Every registered class is on a page of the gallery, or in
    /// [`NOT_SHOWN`] with a reason, so the gallery stays complete when a
    /// component is added.  (`docs/gallery-coverage.md` lists them all:
    /// `cargo test -p final-forge --lib write_gallery_coverage -- --ignored`.)
    #[test]
    fn every_registered_class_is_in_the_gallery_or_justified() {
        let dir = std::env::temp_dir().join(format!("ccl-gallery-coverage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let rfm = gallery_sample(&dir).unwrap();
        let text = std::fs::read_to_string(&rfm).unwrap();
        let shown = classes_of(&text);
        let _ = std::fs::remove_dir_all(&dir);
        let mut app = App::headless();
        // The gallery loads, and the only warnings are about classes this build does not register.
        let r = ccl::rfm::load(&mut app, &text).unwrap();
        assert!(
            r.warnings.iter().all(|w| w.contains("is not registered")),
            "{:?}",
            r.warnings
        );
        let missing: Vec<&String> = app
            .classes
            .names()
            .iter()
            .filter(|c| {
                !shown.contains(c.as_str())
                    && !NOT_SHOWN.iter().any(|(n, _)| n.eq_ignore_ascii_case(c))
            })
            .collect();
        assert!(
            missing.is_empty(),
            "registered classes that are neither on a gallery page nor in NOT_SHOWN (add a demo to crates/final-forge/src/designer/gallery.rs, or a reason to NOT_SHOWN): {missing:?}"
        );
        for (class, why) in NOT_SHOWN {
            assert!(!why.trim().is_empty(), "{class}: the reason is empty");
            assert!(
                app.classes.contains(class),
                "{class} is in NOT_SHOWN but is not a registered class (any more)"
            );
            assert!(
                !shown.contains(*class),
                "{class} is in NOT_SHOWN but the gallery shows it: remove it from the list"
            );
        }
    }

    /// `docs/gallery-coverage.md`: every registered class, the gallery
    /// page that shows it or why none does.
    #[test]
    #[ignore = "tool: writes docs/gallery-coverage.md"]
    fn write_gallery_coverage() {
        let dir =
            std::env::temp_dir().join(format!("ccl-gallery-coverage-doc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let rfm = gallery_sample(&dir).unwrap();
        let shown = classes_of(&std::fs::read_to_string(&rfm).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
        let made = TRACK.with(|t| t.borrow().made.clone());
        let page_of = |class: &str| -> Option<String> {
            let (page, _) = made
                .iter()
                .find(|(p, c)| !p.is_empty() && c == class)
                .map(|(p, c)| (p.clone(), c.clone()))?;
            let cat = NAV[category_of(&page)].0;
            Some(format!("{cat} > {}", page_by_name(&page)))
        };
        let app = App::headless();
        let mut names: Vec<String> = app.classes.names().to_vec();
        names.sort_by_key(|n| n.to_lowercase());
        let mut out = String::from(
            "# Component Gallery coverage\n\nEvery class CCL registers (with the features Final Forge is built with), the gallery tab and page that shows it, or the reason it is not shown.  Generated by `cargo test -p final-forge --lib write_gallery_coverage -- --ignored`; the test `every_registered_class_is_in_the_gallery_or_justified` fails when a registered class is in neither column.\n\n",
        );
        let n_shown = names.iter().filter(|n| shown.contains(n.as_str())).count();
        out.push_str(&format!("{} classes registered: {} shown in the gallery, {} not shown (with a reason below).\n\n| Class | Tab > page | Shown | Reason if not |\n|---|---|---|---|\n", names.len(), n_shown, names.len() - n_shown));
        for n in &names {
            if shown.contains(n.as_str()) {
                out.push_str(&format!(
                    "| {n} | {} | yes | |\n",
                    page_of(n).unwrap_or_else(|| "(the frame)".into())
                ));
            } else {
                let why = NOT_SHOWN
                    .iter()
                    .find(|(c, _)| c.eq_ignore_ascii_case(n))
                    .map(|(_, w)| *w)
                    .unwrap_or("MISSING");
                out.push_str(&format!("| {n} | | no | {why} |\n"));
            }
        }
        out.push_str("\n## Package classes\n\nClasses of component packages are not registered in a plain build (a package is installed into Final Forge or added to a project), so the gallery does not instantiate them: its Packages tab lists the Net and Python4Rust classes, and its Charts tab says the Chart classes come from the Charts package (packages/charts) until a project has it.\n\n| Class | Package | Shown | Reason |\n|---|---|---|---|\n");
        for line in PACKAGE_CLASSES {
            let mut c = line.split('\t');
            let (class, package) = (c.next().unwrap_or(""), c.next().unwrap_or(""));
            out.push_str(&format!("| {class} | {package} | listed (Packages > Network and Python) | needs the package installed; the sample does not depend on it |\n"));
        }
        std::fs::write(
            Path::new(ccl::SOURCE_DIR)
                .join("docs")
                .join("gallery-coverage.md"),
            out,
        )
        .unwrap();
    }
}
