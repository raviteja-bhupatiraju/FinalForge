//! The CCL application templates of File > New Items (Applications page):
//! small, complete programs to start from, each one form (or two) built
//! in a headless application and streamed, with its handlers filled in,
//! like the other wizards' (see [`wizards`](super::wizards)).

use std::path::{Path, PathBuf};

use super::wizards::{UnitFiles, unit_files, write_project};
use ccl::app::App;
use ccl::component::ComponentId;
use ccl::reflect::Value;

/// An application template.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppTemplate {
    TextEditor,
    Calculator,
    Stopwatch,
    Paint,
    TicTacToe,
    UnitConverter,
    FileExplorer,
    WebBrowser,
    CsvEditor,
    Snake,
    AddressBook,
    Pomodoro,
    ChartDashboard,
    SetupWizard,
}

impl AppTemplate {
    pub const ALL: [AppTemplate; 14] = [
        AppTemplate::TextEditor,
        AppTemplate::CsvEditor,
        AppTemplate::FileExplorer,
        AppTemplate::WebBrowser,
        AppTemplate::AddressBook,
        AppTemplate::ChartDashboard,
        AppTemplate::SetupWizard,
        AppTemplate::Calculator,
        AppTemplate::UnitConverter,
        AppTemplate::Stopwatch,
        AppTemplate::Pomodoro,
        AppTemplate::Paint,
        AppTemplate::TicTacToe,
        AppTemplate::Snake,
    ];

    pub fn title(self) -> &'static str {
        match self {
            AppTemplate::TextEditor => "Text Editor",
            AppTemplate::Calculator => "Calculator",
            AppTemplate::Stopwatch => "Stopwatch",
            AppTemplate::Paint => "Paint",
            AppTemplate::TicTacToe => "Game: Tic-Tac-Toe",
            AppTemplate::UnitConverter => "Unit Converter",
            AppTemplate::FileExplorer => "File Explorer",
            AppTemplate::WebBrowser => "Web Browser",
            AppTemplate::CsvEditor => "CSV Editor (Spreadsheet)",
            AppTemplate::Snake => "Game: Snake",
            AppTemplate::AddressBook => "Address Book",
            AppTemplate::Pomodoro => "Pomodoro Timer",
            AppTemplate::ChartDashboard => "Chart Dashboard",
            AppTemplate::SetupWizard => "Setup Wizard",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            AppTemplate::TextEditor => {
                "A Notepad: a memo with File (New, Open, Save, Save As), Edit (Cut, Copy, Paste, Select All, Find) and Format (Word Wrap, Font) menus, a status bar with the line count, and a question before unsaved changes are lost."
            }
            AppTemplate::Calculator => {
                "A pocket calculator: digit and operator buttons sharing two handlers, a display, the keyboard working too, and the arithmetic in plain Rust beside the form."
            }
            AppTemplate::Stopwatch => {
                "A stopwatch: a timer drives a big display; Start, Stop, Lap and Reset buttons, and the lap times in a list."
            }
            AppTemplate::Paint => {
                "A drawing program: draw with the mouse on a paint box, pick the color and the pen width, undo, clear; the strokes are drawn by the paint box's own code."
            }
            AppTemplate::TicTacToe => {
                "Noughts and crosses against the computer: nine buttons, a computer player that wins when it can and blocks when it must, and the score in the status bar."
            }
            AppTemplate::UnitConverter => {
                "Converts lengths, weights, temperatures, volumes and speeds as you type: combo boxes for the units, the result at once."
            }
            AppTemplate::FileExplorer => {
                "Folders in a tree (read as they open) beside their files in a list view with size, date and type; sort by a column, double-click to open, an address bar and Up."
            }
            AppTemplate::WebBrowser => {
                "A browser on the WebView component: back, forward, reload, home, and an address bar that takes a URL, a host name or a search."
            }
            AppTemplate::CsvEditor => {
                "A spreadsheet on a string grid: open, edit and save CSV files, add and delete rows and columns, sort by a column, and the column's sum and average in the status bar."
            }
            AppTemplate::Snake => {
                "The snake game: a paint box drawn by the program, a timer moving the snake, the arrow keys steering it (KeyPreview), pause and the score."
            }
            AppTemplate::AddressBook => {
                "Contacts with name, email, phone, birthday and notes: a searchable list beside the card, new, save and delete, kept in a file between runs."
            }
            AppTemplate::Pomodoro => {
                "A work and break timer: the time left, a progress bar, minutes you choose, and a tray icon that tells you when to stop and start."
            }
            AppTemplate::ChartDashboard => {
                "Monthly sales and costs in an editable grid beside a chart that follows every edit (bars, lines, areas or points) and a pie of the profit by quarter."
            }
            AppTemplate::SetupWizard => {
                "A step-by-step wizard: hidden-tab pages (welcome, license, options, folder, summary), Back, Next and Finish, and the steps listed on the left."
            }
        }
    }

    /// Its name for the assistant's and MCP's `new_project` tool.
    pub fn key(self) -> &'static str {
        match self {
            AppTemplate::TextEditor => "text_editor_app",
            AppTemplate::Calculator => "calculator_app",
            AppTemplate::Stopwatch => "stopwatch_app",
            AppTemplate::Paint => "paint_app",
            AppTemplate::TicTacToe => "tic_tac_toe_app",
            AppTemplate::UnitConverter => "unit_converter_app",
            AppTemplate::FileExplorer => "file_explorer_app",
            AppTemplate::WebBrowser => "web_browser_app",
            AppTemplate::CsvEditor => "csv_editor_app",
            AppTemplate::Snake => "snake_app",
            AppTemplate::AddressBook => "address_book_app",
            AppTemplate::Pomodoro => "pomodoro_app",
            AppTemplate::ChartDashboard => "chart_dashboard_app",
            AppTemplate::SetupWizard => "setup_wizard_app",
        }
    }
}

/// Makes the template's project in `dir`: the path of its main form.
pub fn create(kind: AppTemplate, dir: &Path) -> std::io::Result<PathBuf> {
    let units = match kind {
        AppTemplate::TextEditor => vec![text_editor()?],
        AppTemplate::Calculator => vec![calculator()?],
        AppTemplate::Stopwatch => vec![stopwatch()?],
        AppTemplate::Paint => vec![paint()?],
        AppTemplate::TicTacToe => vec![tic_tac_toe()?],
        AppTemplate::UnitConverter => vec![unit_converter()?],
        AppTemplate::FileExplorer => vec![file_explorer()?],
        AppTemplate::WebBrowser => vec![web_browser()?],
        AppTemplate::CsvEditor => vec![csv_editor()?],
        AppTemplate::Snake => vec![snake()?],
        AppTemplate::AddressBook => vec![address_book()?],
        AppTemplate::Pomodoro => vec![pomodoro()?],
        AppTemplate::ChartDashboard => vec![chart_dashboard()?],
        AppTemplate::SetupWizard => vec![setup_wizard()?],
    };
    let rfm = write_project(dir, &units)?;
    std::fs::write(dir.join(".gitignore"), "/target\n")?;
    if kind == AppTemplate::ChartDashboard {
        use_charts_package(dir)?;
    }
    Ok(rfm)
}

/// The Chart Dashboard is made with a stand-in for the Charts package's `Chart` (the package is not loaded here): the project
/// names the real classes and depends on the package (`packages/charts` of this CCL).
fn use_charts_package(dir: &Path) -> std::io::Result<()> {
    let stand_in = "forge_core::designer::apps::ChartStandIn";
    let unit = dir.join("src").join("main_form.rs");
    let code = std::fs::read_to_string(&unit)?;
    let code = code
        .replace(
            &format!("sender: &mut {stand_in})"),
            "sender: &mut ccl_charts::Chart, args: &mut ccl_charts::ChartPointArgs)",
        )
        .replace(stand_in, "ccl_charts::Chart");
    std::fs::write(&unit, code)?;
    let charts = Path::new(&super::codegen::ccl_path())
        .join("packages")
        .join("charts")
        .display()
        .to_string()
        .replace('\\', "/");
    let toml = dir.join("Cargo.toml");
    let mut manifest = std::fs::read_to_string(&toml)?;
    let at = manifest
        .find("\n# Debug builds")
        .or_else(|| manifest.find("\n[profile"))
        .unwrap_or(manifest.len());
    manifest.insert_str(at, &format!("ccl-charts = {{ path = \"{charts}\" }}\n"));
    std::fs::write(&toml, manifest)
}

// ---- building forms ---------------------------------------------------------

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
fn bool(v: bool) -> Value {
    Value::Bool(v)
}
fn lines(l: &[&str]) -> Value {
    Value::List(l.iter().map(|s| s.to_string()).collect())
}
fn anchors(a: &[&str]) -> Value {
    Value::Set(a.iter().map(|s| s.to_string()).collect())
}

/// `props` plus bounds.
fn at(
    x: i64,
    y: i64,
    w: i64,
    h: i64,
    props: &[(&'static str, Value)],
) -> Vec<(&'static str, Value)> {
    [
        ("Left", int(x)),
        ("Top", int(y)),
        ("Width", int(w)),
        ("Height", int(h)),
    ]
    .into_iter()
    .chain(props.iter().cloned())
    .collect()
}

/// A headless application with the main form `name`: the application
/// and the form.
fn form(name: &str, caption: &str, w: i32, h: i32, props: &[(&str, Value)]) -> (App, ComponentId) {
    let mut app = App::headless();
    let root = app.create_form::<ccl::forms::Form>().id();
    if let Some(f) = app.get_mut::<ccl::forms::Form>(root) {
        f.form.ctl.base.set_name(name);
        f.form.set_caption(caption);
        f.form.ctl.set_bounds(200, 120, w, h);
        f.form.set_position(ccl::types::Position::ScreenCenter);
    }
    for (p, v) in props {
        set(&mut app, root, p, v.clone());
    }
    (app, root)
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

/// A menu item under `parent` (a menu or an item); `-` is a separator.
fn item(
    app: &mut App,
    root: ComponentId,
    parent: ComponentId,
    name: &str,
    caption: &str,
    shortcut: &str,
    handler: &str,
) -> ComponentId {
    let i = app.create_menu_item(Some(root), parent, caption).id();
    if let Some(m) = app.get_mut::<ccl::menus::MenuItem>(i) {
        m.base.set_name(name);
        if let Some(s) = ccl::types::ShortCut::parse(shortcut) {
            m.set_shortcut(s);
        }
    }
    if !handler.is_empty() {
        set(app, i, "OnClick", event(handler));
    }
    i
}

/// The control the label's accelerator (`&Name:`) focuses.
fn focus(app: &mut App, label: ComponentId, target: ComponentId) {
    set(app, label, "FocusControl", Value::Ref(Some(target)));
}

/// The form's main menu.
fn main_menu(app: &mut App, root: ComponentId) -> ComponentId {
    let menu = add(app, root, root, "MainMenu", "MainMenu1", &[]);
    set(app, root, "Menu", Value::Ref(Some(menu)));
    menu
}

/// The unit `main_form` of the form, with its handlers and the code that
/// goes after them.
fn unit(
    app: &mut App,
    root: ComponentId,
    imports: &str,
    bodies: &[(&str, &str)],
    helpers: &str,
) -> std::io::Result<UnitFiles> {
    super::place_non_visual(app, root);
    let mut u = unit_files(app, root, "main_form", imports, bodies, true)?;
    u.code.push_str(helpers);
    Ok(u)
}

const NONE: fn() -> Value = || ident("bvNone");

// ---- Text Editor ------------------------------------------------------------

fn text_editor() -> std::io::Result<UnitFiles> {
    let (mut app, f) = form(
        "MainForm",
        "Untitled - Text Editor",
        760,
        540,
        &[
            ("OnCreate", event("FormCreate")),
            ("OnCloseQuery", event("FormCloseQuery")),
        ],
    );
    let app = &mut app;
    let menu = main_menu(app, f);
    let file = item(app, f, menu, "FileMenu", "&File", "", "");
    item(app, f, file, "NewItem", "&New", "Ctrl+N", "NewItemClick");
    item(
        app,
        f,
        file,
        "OpenItem",
        "&Open...",
        "Ctrl+O",
        "OpenItemClick",
    );
    item(app, f, file, "SaveItem", "&Save", "Ctrl+S", "SaveItemClick");
    item(
        app,
        f,
        file,
        "SaveAsItem",
        "Save &As...",
        "Ctrl+Shift+S",
        "SaveAsItemClick",
    );
    item(app, f, file, "FileSep", "-", "", "");
    item(app, f, file, "ExitItem", "E&xit", "", "ExitItemClick");
    let edit = item(app, f, menu, "EditMenu", "&Edit", "", "");
    item(
        app,
        f,
        edit,
        "CopyAllItem",
        "&Copy All",
        "Ctrl+Shift+C",
        "CopyAllItemClick",
    );
    item(
        app,
        f,
        edit,
        "PasteItem",
        "&Paste at the End",
        "Ctrl+Shift+V",
        "PasteItemClick",
    );
    item(app, f, edit, "EditSep", "-", "", "");
    item(
        app,
        f,
        edit,
        "FindItem",
        "&Find...",
        "Ctrl+F",
        "FindItemClick",
    );
    item(
        app,
        f,
        edit,
        "ReplaceItem",
        "&Replace...",
        "Ctrl+H",
        "ReplaceItemClick",
    );
    item(app, f, edit, "EditSep2", "-", "", "");
    item(
        app,
        f,
        edit,
        "TimeItem",
        "Time/&Date",
        "F5",
        "TimeItemClick",
    );
    let format = item(app, f, menu, "FormatMenu", "F&ormat", "", "");
    let wrap = item(
        app,
        f,
        format,
        "WrapItem",
        "&Word Wrap",
        "",
        "WrapItemClick",
    );
    set(app, wrap, "Checked", bool(true));
    item(app, f, format, "FontItem", "&Font...", "", "FontItemClick");
    let help = item(app, f, menu, "HelpMenu", "&Help", "", "");
    item(app, f, help, "AboutItem", "&About...", "", "AboutItemClick");
    add(
        app,
        f,
        f,
        "StatusBar",
        "StatusBar1",
        &[("SimplePanel", bool(true))],
    );
    add(
        app,
        f,
        f,
        "Memo",
        "Editor",
        &[
            ("Align", ident("alClient")),
            ("ScrollBars", ident("ssBoth")),
            ("WantTabs", bool(true)),
            ("OnChange", event("EditorChange")),
        ],
    );
    add(
        app,
        f,
        f,
        "OpenDialog",
        "OpenDialog1",
        &[(
            "Filter",
            text("Text files (*.txt)|*.txt|All files (*.*)|*.*"),
        )],
    );
    add(
        app,
        f,
        f,
        "SaveDialog",
        "SaveDialog1",
        &[
            (
                "Filter",
                text("Text files (*.txt)|*.txt|All files (*.*)|*.*"),
            ),
            ("DefaultExt", text("txt")),
        ],
    );
    add(app, f, f, "FontDialog", "FontDialog1", &[]);
    add(
        app,
        f,
        f,
        "FindDialog",
        "FindDialog1",
        &[("OnFind", event("FindDialog1Find"))],
    );
    add(
        app,
        f,
        f,
        "ReplaceDialog",
        "ReplaceDialog1",
        &[("OnReplace", event("ReplaceDialog1Replace"))],
    );
    unit(
        app,
        f,
        "",
        &[
            (
                "FormCreate",
                "self.Editor().ctl_mut().set_font(Font { name: \"Consolas\".into(), size: 11, ..Font::default() });\nself.show_state();",
            ),
            ("FormCloseQuery", "args.can_close = self.may_discard();"),
            (
                "EditorChange",
                "DOC.with_borrow_mut(|d| d.modified = true);\nlet n = sender.lines().count();\nself.show_lines(n);",
            ),
            (
                "NewItemClick",
                "if self.may_discard() {\n    self.Editor().clear();\n    DOC.with_borrow_mut(|d| *d = Doc::default());\n    self.show_state();\n}",
            ),
            (
                "OpenItemClick",
                "if !self.may_discard() {\n    return;\n}\nlet d = self.controls().OpenDialog1;\nif self.with_taken_as::<OpenDialog, _>(d, |app, x| x.execute(app)).unwrap_or(false) {\n    let path = std::path::PathBuf::from(self.OpenDialog1().file_name());\n    match std::fs::read_to_string(&path) {\n        Ok(text) => {\n            self.Editor().set_text(&text);\n            DOC.with_borrow_mut(|d| *d = Doc { path: Some(path), modified: false });\n            self.show_state();\n        }\n        Err(e) => self.show_message(&format!(\"Could not open {}: {e}\", path.display())),\n    }\n}",
            ),
            ("SaveItemClick", "self.save(false);"),
            ("SaveAsItemClick", "self.save(true);"),
            (
                "ExitItemClick",
                "let form = self.controls().form;\nself.close_form(form);",
            ),
            (
                "CopyAllItemClick",
                "let text = self.Editor().text();\nself.set_clipboard_text(&text);\nself.StatusBar1().set_simple_text(\"Copied the text.\");",
            ),
            (
                "PasteItemClick",
                "let text = self.clipboard_text();\nfor line in text.lines() {\n    self.Editor().append(line);\n}",
            ),
            (
                "FindItemClick",
                "let d = self.controls().FindDialog1;\nself.with_taken_as::<ccl::extdlgs::FindDialog, _>(d, |app, x| x.execute(app));",
            ),
            (
                "ReplaceItemClick",
                "let d = self.controls().ReplaceDialog1;\nself.with_taken_as::<ccl::extdlgs::ReplaceDialog, _>(d, |app, x| x.execute(app));",
            ),
            (
                "FindDialog1Find",
                "let (what, case) = (sender.find_text.clone(), sender.options.contains(ccl::extdlgs::FindOption::MatchCase));\nlet text = self.Editor().text();\n// Lower case may change a text's length: the place is counted in the text searched.\nlet hay = if case { text.to_string() } else { text.to_lowercase() };\nlet found = if case { hay.find(&what) } else { hay.find(&what.to_lowercase()) };\nlet status = match found {\n    Some(at) => format!(\"\\\"{what}\\\" is on line {}.\", hay[..at].lines().count().max(1)),\n    None => format!(\"\\\"{what}\\\" is not there.\"),\n};\nself.StatusBar1().set_simple_text(&status);",
            ),
            (
                "ReplaceDialog1Replace",
                "let (what, with) = (sender.dlg.find_text.clone(), sender.dlg.replace_text.clone());\nif what.is_empty() {\n    return;\n}\nlet all = sender.dlg.options.contains(ccl::extdlgs::FindOption::ReplaceAll);\nlet text = self.Editor().text();\nlet n = text.matches(&what).count();\nlet new = if all { text.replace(&what, &with) } else { text.replacen(&what, &with, 1) };\nself.Editor().set_text(&new);\nlet done = if all { n } else { n.min(1) };\nself.StatusBar1().set_simple_text(&format!(\"Replaced {done} of {n}.\"));",
            ),
            (
                "TimeItemClick",
                "let now = ccl::datetime::DateTime::now();\nself.Editor().append(ccl::datetime::format(\"hh:nn d/m/yyyy\", now));",
            ),
            (
                "WrapItemClick",
                "let on = !sender.checked();\nsender.set_checked(on);\nself.Editor().set_word_wrap(on);",
            ),
            (
                "FontItemClick",
                "let font = self.Editor().ctl().font().clone();\nself.FontDialog1().set_font(font);\nlet d = self.controls().FontDialog1;\nif self.with_taken_as::<ccl::extdlgs::FontDialog, _>(d, |app, x| x.execute(app)).unwrap_or(false) {\n    let f = self.FontDialog1().font().clone();\n    self.Editor().ctl_mut().set_font(f);\n}",
            ),
            (
                "AboutItemClick",
                "self.show_message(\"Text Editor\\n\\nMade with Final Forge.\");",
            ),
        ],
        TEXT_EDITOR_HELPERS,
    )
}

const TEXT_EDITOR_HELPERS: &str = r#"
/// The document: its file, and whether it changed since it was saved.
#[derive(Default)]
struct Doc {
    path: Option<std::path::PathBuf>,
    modified: bool,
}

thread_local! {
    static DOC: std::cell::RefCell<Doc> = std::cell::RefCell::new(Doc::default());
}

// Not handlers: the form's own methods.
impl MainForm {
    /// The caption and the status bar after the document changed hands.
    fn show_state(&mut self) {
        let name = DOC.with_borrow(|d| d.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned())).unwrap_or_else(|| "Untitled".into());
        let form = self.controls().form;
        if let Some(f) = self.form_mut(form) {
            f.set_caption(format!("{name} - Text Editor"));
        }
        let n = self.Editor().lines().count();
        self.show_lines(n);
    }

    fn show_lines(&mut self, n: usize) {
        let modified = DOC.with_borrow(|d| d.modified);
        self.StatusBar1().set_simple_text(&format!("{n} line(s){}", if modified { "  (modified)" } else { "" }));
    }

    /// Saves the text (asking where when it has no file yet, or `ask`):
    /// whether it was saved.
    fn save(&mut self, ask: bool) -> bool {
        let mut path = DOC.with_borrow(|d| d.path.clone());
        if ask || path.is_none() {
            let d = self.controls().SaveDialog1;
            if !self.with_taken_as::<SaveDialog, _>(d, |app, x| x.execute(app)).unwrap_or(false) {
                return false;
            }
            path = Some(std::path::PathBuf::from(self.SaveDialog1().file_name()));
        }
        let Some(path) = path else { return false };
        let text = self.Editor().text();
        match std::fs::write(&path, text) {
            Ok(()) => {
                DOC.with_borrow_mut(|d| *d = Doc { path: Some(path), modified: false });
                self.show_state();
                true
            }
            Err(e) => {
                self.show_message(&format!("Could not save {}: {e}", path.display()));
                false
            }
        }
    }

    /// Whether the text may go: saved, unchanged, or the user says so.
    fn may_discard(&mut self) -> bool {
        if !DOC.with_borrow(|d| d.modified) {
            return true;
        }
        match self.message_dlg("Text Editor", "Save the changes?", MsgDlgType::Confirmation, MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No, MsgDlgBtn::Cancel])) {
            ModalResult::Yes => self.save(false),
            ModalResult::No => true,
            _ => false,
        }
    }
}
"#;

// ---- Calculator -------------------------------------------------------------

fn calculator() -> std::io::Result<UnitFiles> {
    let (mut app, f) = form(
        "MainForm",
        "Calculator",
        300,
        400,
        &[
            ("BorderStyle", ident("bsSingle")),
            ("KeyPreview", bool(true)),
            ("OnKeyPress", event("FormKeyPress")),
        ],
    );
    let app = &mut app;
    add(
        app,
        f,
        f,
        "Panel",
        "Display",
        &at(
            12,
            12,
            260,
            56,
            &[
                ("Caption", text("0")),
                ("Alignment", ident("taRightJustify")),
                ("BevelOuter", ident("bvLowered")),
                ("Font.Name", text("Segoe UI")),
                ("Font.Size", int(20)),
                ("Color", ident("clWindow")),
                ("ParentColor", bool(false)),
            ],
        ),
    );
    let keys = [
        ["C", "CE", "%", "/"],
        ["7", "8", "9", "*"],
        ["4", "5", "6", "-"],
        ["1", "2", "3", "+"],
        ["+/-", "0", ".", "="],
    ];
    for (r, row) in keys.iter().enumerate() {
        for (c, k) in row.iter().enumerate() {
            let name = match *k {
                "C" => "ClearButton".to_string(),
                "CE" => "ClearEntryButton".to_string(),
                "%" => "PercentButton".to_string(),
                "/" => "DivideButton".to_string(),
                "*" => "MultiplyButton".to_string(),
                "-" => "SubtractButton".to_string(),
                "+" => "AddButton".to_string(),
                "+/-" => "SignButton".to_string(),
                "." => "PointButton".to_string(),
                "=" => "EqualsButton".to_string(),
                d => format!("Digit{d}Button"),
            };
            let handler = if k.len() == 1 && k.chars().all(|c| c.is_ascii_digit() || c == '.') {
                "DigitClick"
            } else {
                "OperatorClick"
            };
            add(
                app,
                f,
                f,
                "Button",
                &name,
                &at(
                    12 + c as i64 * 66,
                    80 + r as i64 * 56,
                    62,
                    52,
                    &[
                        ("Caption", text(k)),
                        ("Font.Size", int(14)),
                        ("OnClick", event(handler)),
                    ],
                ),
            );
        }
    }
    unit(
        app,
        f,
        "",
        &[
            (
                "DigitClick",
                "let key = sender.ctl.caption().to_string();\nself.press(&key);",
            ),
            (
                "OperatorClick",
                "let key = sender.ctl.caption().to_string();\nself.press(&key);",
            ),
            (
                "FormKeyPress",
                "let Some(ch) = args.ch else { return };\nlet key = match ch {\n    '\\r' => \"=\".to_string(),\n    '\\u{1b}' => \"C\".to_string(),\n    ',' => \".\".to_string(),\n    c if c.is_ascii_digit() || \"+-*/.%=\".contains(c) => c.to_string(),\n    _ => return,\n};\nargs.ch = None;\nself.press(&key);",
            ),
        ],
        CALCULATOR_HELPERS,
    )
}

const CALCULATOR_HELPERS: &str = r#"
/// The calculator: what is shown, what is kept, and what comes next.
#[derive(Default)]
struct Calc {
    entry: String,
    acc: Option<f64>,
    op: Option<char>,
    error: bool,
}

impl Calc {
    fn value(&self) -> f64 {
        self.entry.parse().unwrap_or(self.acc.unwrap_or(0.0))
    }

    fn apply(&mut self) {
        let x = self.value();
        let r = match (self.acc, self.op) {
            (Some(a), Some('+')) => a + x,
            (Some(a), Some('-')) => a - x,
            (Some(a), Some('*')) => a * x,
            (Some(a), Some('/')) => a / x,
            _ => x,
        };
        self.error = !r.is_finite();
        self.acc = Some(r);
        self.entry.clear();
    }

    /// One key: a digit, `.`, an operator, `=`, `%`, `+/-`, `C` or `CE`.
    fn press(&mut self, key: &str) {
        if self.error && key != "C" {
            return;
        }
        match key {
            "C" => *self = Calc::default(),
            "CE" => self.entry.clear(),
            "." if self.entry.contains('.') => {}
            "." if self.entry.is_empty() => self.entry.push_str("0."),
            "+/-" => {
                if let Some(rest) = self.entry.strip_prefix('-') {
                    self.entry = rest.to_string();
                } else if !self.entry.is_empty() {
                    self.entry.insert(0, '-');
                } else if let Some(a) = self.acc {
                    self.acc = Some(-a);
                }
            }
            "%" => self.entry = format!("{}", self.acc.unwrap_or(0.0) * self.value() / 100.0),
            "=" => {
                if self.op.is_some() {
                    self.apply();
                    self.op = None;
                }
            }
            "+" | "-" | "*" | "/" => {
                if self.entry.is_empty() && self.acc.is_some() {
                    // A second operator in a row replaces the first.
                } else if self.op.is_some() {
                    self.apply();
                } else {
                    self.acc = Some(self.value());
                    self.entry.clear();
                }
                self.op = key.chars().next();
            }
            d => self.entry.push_str(d),
        }
    }

    fn display(&self) -> String {
        if self.error {
            return "Error".into();
        }
        if !self.entry.is_empty() {
            return self.entry.clone();
        }
        let v = self.acc.unwrap_or(0.0);
        if v == v.trunc() && v.abs() < 1e15 { format!("{}", v as i64) } else { format!("{v}") }
    }
}

thread_local! {
    static CALC: std::cell::RefCell<Calc> = std::cell::RefCell::new(Calc::default());
}

// Not handlers: the form's own methods.
impl MainForm {
    fn press(&mut self, key: &str) {
        let shown = CALC.with_borrow_mut(|c| {
            c.press(key);
            c.display()
        });
        self.Display().set_caption(shown);
    }
}

#[cfg(test)]
mod tests {
    use super::Calc;

    fn run(keys: &[&str]) -> String {
        let mut c = Calc::default();
        for k in keys {
            c.press(k);
        }
        c.display()
    }

    #[test]
    fn calculator_chains_operations_and_shows_error_on_division_by_zero() {
        assert_eq!(run(&["1", "2", "+", "3", "="]), "15");
        assert_eq!(run(&["2", "+", "3", "*", "4", "="]), "20");
        assert_eq!(run(&["1", "/", "0", "="]), "Error");
        assert_eq!(run(&["1", ".", "5", "*", "2", "="]), "3");
    }
}
"#;

// ---- Stopwatch --------------------------------------------------------------

fn stopwatch() -> std::io::Result<UnitFiles> {
    let (mut app, f) = form(
        "MainForm",
        "Stopwatch",
        380,
        420,
        &[("OnCreate", event("FormCreate"))],
    );
    let app = &mut app;
    add(
        app,
        f,
        f,
        "Label",
        "TimeLabel",
        &at(
            16,
            12,
            340,
            64,
            &[
                ("Caption", text("00:00.00")),
                ("Alignment", ident("taCenter")),
                ("AutoSize", bool(false)),
                ("Font.Name", text("Consolas")),
                ("Font.Size", int(36)),
            ],
        ),
    );
    for (i, (name, caption, handler)) in [
        ("StartButton", "&Start", "StartButtonClick"),
        ("LapButton", "&Lap", "LapButtonClick"),
        ("ResetButton", "&Reset", "ResetButtonClick"),
    ]
    .into_iter()
    .enumerate()
    {
        add(
            app,
            f,
            f,
            "Button",
            name,
            &at(
                16 + i as i64 * 116,
                88,
                108,
                32,
                &[("Caption", text(caption)), ("OnClick", event(handler))],
            ),
        );
    }
    add(
        app,
        f,
        f,
        "ListBox",
        "LapList",
        &at(
            16,
            132,
            340,
            230,
            &[(
                "Anchors",
                anchors(&["akLeft", "akTop", "akRight", "akBottom"]),
            )],
        ),
    );
    add(
        app,
        f,
        f,
        "Timer",
        "Timer1",
        &[
            ("Interval", int(30)),
            ("Enabled", bool(false)),
            ("OnTimer", event("Timer1Timer")),
        ],
    );
    unit(
        app,
        f,
        "",
        &[
            ("FormCreate", "self.show_time();"),
            (
                "StartButtonClick",
                "let running = WATCH.with_borrow_mut(|w| {\n    if let Some(t) = w.started.take() {\n        w.before += t.elapsed();\n        false\n    } else {\n        w.started = Some(std::time::Instant::now());\n        true\n    }\n});\nself.Timer1().set_enabled(running);\nsender.ctl.set_caption(if running { \"&Stop\" } else { \"&Start\" });\nself.show_time();",
            ),
            (
                "LapButtonClick",
                "let t = WATCH.with_borrow(|w| w.elapsed());\nlet list = self.LapList();\nlet n = list.items().count() + 1;\nlist.items_mut().add(format!(\"Lap {n}:  {}\", clock(t)));",
            ),
            (
                "ResetButtonClick",
                "WATCH.with_borrow_mut(|w| *w = Watch::default());\nself.Timer1().set_enabled(false);\nself.StartButton().ctl.set_caption(\"&Start\");\nself.LapList().items_mut().clear();\nself.show_time();",
            ),
            ("Timer1Timer", "self.show_time();"),
        ],
        STOPWATCH_HELPERS,
    )
}

const STOPWATCH_HELPERS: &str = r#"
use std::time::{Duration, Instant};

/// The time measured: before the last start, and since it.
#[derive(Default)]
struct Watch {
    before: Duration,
    started: Option<Instant>,
}

impl Watch {
    fn elapsed(&self) -> Duration {
        self.before + self.started.map_or(Duration::ZERO, |s| s.elapsed())
    }
}

thread_local! {
    static WATCH: std::cell::RefCell<Watch> = std::cell::RefCell::new(Watch::default());
}

/// `mm:ss.hh` (and hours when there are some).
fn clock(t: Duration) -> String {
    let cs = t.as_millis() / 10;
    let (h, m, s, c) = (cs / 360_000, cs / 6000 % 60, cs / 100 % 60, cs % 100);
    if h > 0 { format!("{h}:{m:02}:{s:02}.{c:02}") } else { format!("{m:02}:{s:02}.{c:02}") }
}

// Not handlers: the form's own methods.
impl MainForm {
    fn show_time(&mut self) {
        let t = WATCH.with_borrow(|w| w.elapsed());
        self.TimeLabel().set_caption(clock(t));
    }
}
"#;

// ---- Paint ------------------------------------------------------------------

fn paint() -> std::io::Result<UnitFiles> {
    let (mut app, f) = form(
        "MainForm",
        "Paint",
        800,
        560,
        &[("OnCreate", event("FormCreate"))],
    );
    let app = &mut app;
    let menu = main_menu(app, f);
    let file = item(app, f, menu, "FileMenu", "&File", "", "");
    item(
        app,
        f,
        file,
        "ClearItem",
        "&New Picture",
        "Ctrl+N",
        "ClearClick",
    );
    item(app, f, file, "FileSep", "-", "", "");
    item(app, f, file, "ExitItem", "E&xit", "", "ExitItemClick");
    let edit = item(app, f, menu, "EditMenu", "&Edit", "", "");
    item(app, f, edit, "UndoItem", "&Undo", "Ctrl+Z", "UndoClick");
    let tools = add(
        app,
        f,
        f,
        "Panel",
        "ToolPanel",
        &[
            ("Align", ident("alTop")),
            ("Height", int(40)),
            ("BevelOuter", NONE()),
            ("Caption", text("")),
        ],
    );
    add(
        app,
        f,
        tools,
        "Label",
        "ColorLabel",
        &at(8, 12, 50, 17, &[("Caption", text("Color:"))]),
    );
    add(
        app,
        f,
        tools,
        "ColorBox",
        "ColorBox1",
        &at(60, 8, 130, 23, &[("OnChange", event("ColorBox1Change"))]),
    );
    add(
        app,
        f,
        tools,
        "Label",
        "WidthLabel",
        &at(204, 12, 40, 17, &[("Caption", text("Width:"))]),
    );
    add(
        app,
        f,
        tools,
        "TrackBar",
        "WidthBar",
        &at(
            246,
            6,
            140,
            28,
            &[
                ("Min", int(1)),
                ("Max", int(20)),
                ("Position", int(3)),
                ("OnChange", event("WidthBarChange")),
            ],
        ),
    );
    add(
        app,
        f,
        tools,
        "Button",
        "UndoButton",
        &at(
            400,
            7,
            80,
            26,
            &[("Caption", text("&Undo")), ("OnClick", event("UndoClick"))],
        ),
    );
    add(
        app,
        f,
        tools,
        "Button",
        "ClearButton",
        &at(
            488,
            7,
            80,
            26,
            &[
                ("Caption", text("&Clear")),
                ("OnClick", event("ClearClick")),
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
            ("SimplePanel", bool(true)),
            ("SimpleText", text("Draw with the left mouse button.")),
        ],
    );
    add(
        app,
        f,
        f,
        "PaintBox",
        "Canvas1",
        &[
            ("Align", ident("alClient")),
            ("Color", ident("clWhite")),
            ("ParentColor", bool(false)),
            ("OnMouseDown", event("Canvas1MouseDown")),
            ("OnMouseMove", event("Canvas1MouseMove")),
            ("OnMouseUp", event("Canvas1MouseUp")),
        ],
    );
    unit(
        app,
        f,
        "",
        &[
            (
                "FormCreate",
                "// The paint box draws the strokes kept below.\nself.Canvas1().on_paint = Some(std::rc::Rc::new(|c, _| draw(c)));",
            ),
            (
                "Canvas1MouseDown",
                "if args.button == MouseButton::Left {\n    PICTURE.with_borrow_mut(|p| {\n        let (color, width) = (p.color, p.width);\n        p.strokes.push(Stroke { color, width, points: vec![Point::new(args.x, args.y)] });\n        p.drawing = true;\n    });\n}",
            ),
            (
                "Canvas1MouseMove",
                "let drawn = PICTURE.with_borrow_mut(|p| {\n    if !p.drawing {\n        return false;\n    }\n    if let Some(s) = p.strokes.last_mut() {\n        s.points.push(Point::new(args.x, args.y));\n    }\n    true\n});\nif drawn {\n    sender.ctl_mut().invalidate();\n}\nself.StatusBar1().set_simple_text(&format!(\"{}, {}\", args.x, args.y));",
            ),
            (
                "Canvas1MouseUp",
                "PICTURE.with_borrow_mut(|p| p.drawing = false);\nsender.ctl_mut().invalidate();",
            ),
            (
                "ColorBox1Change",
                "let c = sender.selected();\nPICTURE.with_borrow_mut(|p| p.color = c);",
            ),
            (
                "WidthBarChange",
                "let w = sender.position();\nPICTURE.with_borrow_mut(|p| p.width = w);",
            ),
            (
                "UndoClick",
                "PICTURE.with_borrow_mut(|p| p.strokes.pop());\nself.Canvas1().ctl_mut().invalidate();",
            ),
            (
                "ClearClick",
                "PICTURE.with_borrow_mut(|p| p.strokes.clear());\nself.Canvas1().ctl_mut().invalidate();",
            ),
            (
                "ExitItemClick",
                "let form = self.controls().form;\nself.close_form(form);",
            ),
        ],
        PAINT_HELPERS,
    )
}

const PAINT_HELPERS: &str = r#"
/// One line drawn with the mouse.
struct Stroke {
    color: Color,
    width: i32,
    points: Vec<Point>,
}

/// The picture: its strokes, and the pen for the next one.
struct Picture {
    strokes: Vec<Stroke>,
    color: Color,
    width: i32,
    drawing: bool,
}

thread_local! {
    static PICTURE: std::cell::RefCell<Picture> = std::cell::RefCell::new(Picture { strokes: Vec::new(), color: Color::BLACK, width: 3, drawing: false });
}

/// Draws the strokes: a wide pen is several lines side by side.
fn draw(c: &mut dyn ccl::graphics::Canvas) {
    PICTURE.with_borrow(|p| {
        for s in &p.strokes {
            let half = s.width / 2;
            if let [only] = s.points.as_slice() {
                c.fill_rect(Rect::new(only.x - half, only.y - half, only.x - half + s.width, only.y - half + s.width), s.color);
            }
            for pair in s.points.windows(2) {
                for d in -half..=(s.width - 1 - half) {
                    let (dx, dy) = if (pair[1].x - pair[0].x).abs() > (pair[1].y - pair[0].y).abs() { (0, d) } else { (d, 0) };
                    c.line(Point::new(pair[0].x + dx, pair[0].y + dy), Point::new(pair[1].x + dx, pair[1].y + dy), s.color, ccl::graphics::PenStyle::Solid);
                }
            }
        }
    });
}
"#;

// ---- Tic-Tac-Toe ------------------------------------------------------------

fn tic_tac_toe() -> std::io::Result<UnitFiles> {
    let (mut app, f) = form(
        "MainForm",
        "Tic-Tac-Toe",
        320,
        400,
        &[
            ("BorderStyle", ident("bsSingle")),
            ("OnCreate", event("FormCreate")),
        ],
    );
    let app = &mut app;
    let menu = main_menu(app, f);
    let game = item(app, f, menu, "GameMenu", "&Game", "", "");
    item(
        app,
        f,
        game,
        "NewGameItem",
        "&New Game",
        "F2",
        "NewGameClick",
    );
    item(app, f, game, "GameSep", "-", "", "");
    item(app, f, game, "ExitItem", "E&xit", "", "ExitItemClick");
    for i in 0..9 {
        let (r, c) = (i / 3, i % 3);
        add(
            app,
            f,
            f,
            "Button",
            &format!("Cell{i}"),
            &at(
                16 + c * 92,
                16 + r * 92,
                88,
                88,
                &[
                    ("Caption", text("")),
                    ("Font.Size", int(28)),
                    ("Tag", int(i)),
                    ("OnClick", event("CellClick")),
                ],
            ),
        );
    }
    add(
        app,
        f,
        f,
        "Button",
        "NewGameButton",
        &at(
            16,
            300,
            272,
            30,
            &[
                ("Caption", text("&New Game")),
                ("OnClick", event("NewGameClick")),
            ],
        ),
    );
    add(
        app,
        f,
        f,
        "StatusBar",
        "StatusBar1",
        &[("SimplePanel", bool(true))],
    );
    unit(
        app,
        f,
        "",
        &[
            ("FormCreate", "self.new_game();"),
            ("NewGameClick", "self.new_game();"),
            (
                "ExitItemClick",
                "let form = self.controls().form;\nself.close_form(form);",
            ),
            (
                "CellClick",
                "let i = sender.ctl.tag as usize;\nlet played = GAME.with_borrow_mut(|g| {\n    if g.over() || g.board[i] != ' ' {\n        return false;\n    }\n    g.board[i] = 'X';\n    if !g.over() {\n        let m = best_move(&g.board);\n        g.board[m] = 'O';\n    }\n    true\n});\nif played {\n    // The sender is out of the form while its event runs: it shows its X here.\n    sender.ctl.set_caption(\"X\");\n    self.show_board(Some(i));\n}",
            ),
        ],
        TIC_TAC_TOE_HELPERS,
    )
}

const TIC_TAC_TOE_HELPERS: &str = r#"
const LINES: [[usize; 3]; 8] = [[0, 1, 2], [3, 4, 5], [6, 7, 8], [0, 3, 6], [1, 4, 7], [2, 5, 8], [0, 4, 8], [2, 4, 6]];

/// The board (`' '`, `'X'` or `'O'`) and the score.
struct Game {
    board: [char; 9],
    wins: u32,
    losses: u32,
    draws: u32,
}

impl Game {
    fn over(&self) -> bool {
        winner(&self.board).is_some() || !self.board.contains(&' ')
    }
}

thread_local! {
    static GAME: std::cell::RefCell<Game> = const { std::cell::RefCell::new(Game { board: [' '; 9], wins: 0, losses: 0, draws: 0 }) };
}

fn winner(b: &[char; 9]) -> Option<char> {
    LINES.iter().find(|l| b[l[0]] != ' ' && b[l[0]] == b[l[1]] && b[l[1]] == b[l[2]]).map(|l| b[l[0]])
}

/// The computer's move (it plays O): win, block, the center, a corner,
/// or any square.
fn best_move(b: &[char; 9]) -> usize {
    let free: Vec<usize> = (0..9).filter(|i| b[*i] == ' ').collect();
    for who in ['O', 'X'] {
        for &i in &free {
            let mut t = *b;
            t[i] = who;
            if winner(&t) == Some(who) {
                return i;
            }
        }
    }
    [4, 0, 2, 6, 8, 1, 3, 5, 7].into_iter().find(|i| free.contains(i)).unwrap_or(free[0])
}

// Not handlers: the form's own methods.
impl MainForm {
    fn new_game(&mut self) {
        GAME.with_borrow_mut(|g| g.board = [' '; 9]);
        self.show_board(None);
    }

    /// The squares and the status; `skip` is a square whose button is the
    /// sender of the running event.
    fn show_board(&mut self, skip: Option<usize>) {
        let (board, status) = GAME.with_borrow_mut(|g| {
            let result = match winner(&g.board) {
                Some('X') => Some((&mut g.wins, "You win!")),
                Some(_) => Some((&mut g.losses, "The computer wins.")),
                None if !g.board.contains(&' ') => Some((&mut g.draws, "A draw.")),
                None => None,
            };
            let said = match result {
                Some((n, said)) => {
                    *n += 1;
                    said
                }
                None => "Your move: you are X.",
            };
            (g.board, format!("{said}   Won {}, lost {}, drawn {}.", g.wins, g.losses, g.draws))
        });
        let cells = {
            let c = self.controls();
            [c.Cell0, c.Cell1, c.Cell2, c.Cell3, c.Cell4, c.Cell5, c.Cell6, c.Cell7, c.Cell8]
        };
        for (i, cell) in cells.into_iter().enumerate() {
            if Some(i) != skip
                && let Some(b) = self.get_mut::<Button>(cell)
            {
                b.ctl.set_caption(board[i].to_string().trim());
            }
        }
        self.StatusBar1().set_simple_text(&status);
    }
}
"#;

// ---- Unit Converter ---------------------------------------------------------

fn unit_converter() -> std::io::Result<UnitFiles> {
    let (mut app, f) = form(
        "MainForm",
        "Unit Converter",
        460,
        250,
        &[
            ("BorderStyle", ident("bsSingle")),
            ("OnCreate", event("FormCreate")),
        ],
    );
    let app = &mut app;
    let list = || ident("csDropDownList");
    let kind_label = add(
        app,
        f,
        f,
        "Label",
        "KindLabel",
        &at(16, 20, 80, 17, &[("Caption", text("&Quantity:"))]),
    );
    let kind_box = add(
        app,
        f,
        f,
        "ComboBox",
        "KindBox",
        &at(
            110,
            16,
            320,
            23,
            &[("Style", list()), ("OnSelect", event("KindBoxSelect"))],
        ),
    );
    let from_label = add(
        app,
        f,
        f,
        "Label",
        "FromLabel",
        &at(16, 64, 80, 17, &[("Caption", text("&From:"))]),
    );
    let from_edit = add(
        app,
        f,
        f,
        "Edit",
        "FromEdit",
        &at(
            110,
            60,
            150,
            23,
            &[("Text", text("1")), ("OnChange", event("ConvertChange"))],
        ),
    );
    add(
        app,
        f,
        f,
        "ComboBox",
        "FromUnit",
        &at(
            270,
            60,
            160,
            23,
            &[("Style", list()), ("OnSelect", event("ConvertChange"))],
        ),
    );
    let to_label = add(
        app,
        f,
        f,
        "Label",
        "ToLabel",
        &at(16, 104, 80, 17, &[("Caption", text("&To:"))]),
    );
    add(
        app,
        f,
        f,
        "Edit",
        "ToEdit",
        &at(110, 100, 150, 23, &[("ReadOnly", bool(true))]),
    );
    let to_unit = add(
        app,
        f,
        f,
        "ComboBox",
        "ToUnit",
        &at(
            270,
            100,
            160,
            23,
            &[("Style", list()), ("OnSelect", event("ConvertChange"))],
        ),
    );
    for (label, target) in [
        (kind_label, kind_box),
        (from_label, from_edit),
        (to_label, to_unit),
    ] {
        focus(app, label, target);
    }
    add(
        app,
        f,
        f,
        "Button",
        "SwapButton",
        &at(
            110,
            140,
            150,
            28,
            &[
                ("Caption", text("&Swap the units")),
                ("OnClick", event("SwapButtonClick")),
            ],
        ),
    );
    add(
        app,
        f,
        f,
        "StatusBar",
        "StatusBar1",
        &[("SimplePanel", bool(true))],
    );
    unit(
        app,
        f,
        "",
        &[
            (
                "FormCreate",
                "let kinds: Vec<String> = KINDS.iter().map(|k| k.name.to_string()).collect();\nself.KindBox().items_mut().set_from_vec(kinds);\nself.KindBox().set_item_index(0);\nself.fill_units();",
            ),
            ("KindBoxSelect", "self.fill_units();"),
            ("ConvertChange", "self.convert();"),
            (
                "SwapButtonClick",
                "let (a, b) = (self.FromUnit().item_index(), self.ToUnit().item_index());\nself.FromUnit().set_item_index(b);\nself.ToUnit().set_item_index(a);\nself.convert();",
            ),
        ],
        UNIT_CONVERTER_HELPERS,
    )
}

const UNIT_CONVERTER_HELPERS: &str = r#"
/// A unit: its name, and how its values become the base unit's and back.
struct Unit {
    name: &'static str,
    to_base: fn(f64) -> f64,
    from_base: fn(f64) -> f64,
}

/// A quantity and its units (the first is the base unit).
struct Kind {
    name: &'static str,
    units: &'static [Unit],
}

/// A unit that is `f` base units.
macro_rules! unit {
    ($name:expr, $f:expr) => {
        Unit { name: $name, to_base: |v| v * $f, from_base: |v| v / $f }
    };
}

const KINDS: &[Kind] = &[
    Kind { name: "Length", units: &[unit!("meters", 1.0), unit!("kilometres", 1000.0), unit!("centimetres", 0.01), unit!("millimetres", 0.001), unit!("miles", 1609.344), unit!("yards", 0.9144), unit!("feet", 0.3048), unit!("inches", 0.0254)] },
    Kind { name: "Weight", units: &[unit!("kilograms", 1.0), unit!("grams", 0.001), unit!("tonnes", 1000.0), unit!("pounds", 0.45359237), unit!("ounces", 0.028349523125), unit!("stones", 6.35029318)] },
    Kind {
        name: "Temperature",
        units: &[
            Unit { name: "Celsius", to_base: |v| v, from_base: |v| v },
            Unit { name: "Fahrenheit", to_base: |v| (v - 32.0) * 5.0 / 9.0, from_base: |v| v * 9.0 / 5.0 + 32.0 },
            Unit { name: "Kelvin", to_base: |v| v - 273.15, from_base: |v| v + 273.15 },
        ],
    },
    Kind { name: "Volume", units: &[unit!("liters", 1.0), unit!("millilitres", 0.001), unit!("cubic meters", 1000.0), unit!("US gallons", 3.785411784), unit!("UK gallons", 4.54609), unit!("US cups", 0.2365882365)] },
    Kind { name: "Speed", units: &[unit!("km/h", 1.0), unit!("m/s", 3.6), unit!("mph", 1.609344), unit!("knots", 1.852)] },
];

/// `v` in `from` as `to` (indexes of `kind`'s units).
fn convert(kind: &Kind, v: f64, from: usize, to: usize) -> f64 {
    (kind.units[to].from_base)((kind.units[from].to_base)(v))
}

// Not handlers: the form's own methods.
impl MainForm {
    fn kind(&mut self) -> &'static Kind {
        &KINDS[usize::try_from(self.KindBox().item_index()).unwrap_or(0).min(KINDS.len() - 1)]
    }

    fn fill_units(&mut self) {
        let kind = self.kind();
        let names: Vec<String> = kind.units.iter().map(|u| u.name.to_string()).collect();
        self.FromUnit().items_mut().set_from_vec(names.clone());
        self.FromUnit().set_item_index(0);
        self.ToUnit().items_mut().set_from_vec(names);
        self.ToUnit().set_item_index(1);
        self.convert();
    }

    fn convert(&mut self) {
        let kind = self.kind();
        let (from, to) = (self.FromUnit().item_index(), self.ToUnit().item_index());
        let (Ok(from), Ok(to)) = (usize::try_from(from), usize::try_from(to)) else { return };
        let input = self.FromEdit().text().trim().replace(',', ".");
        match input.parse::<f64>() {
            Ok(v) => {
                let r = convert(kind, v, from, to);
                self.ToEdit().set_text(&format!("{}", (r * 1e9).round() / 1e9));
                self.StatusBar1().set_simple_text(&format!("{v} {} = {} {}", kind.units[from].name, (r * 1e9).round() / 1e9, kind.units[to].name));
            }
            Err(_) => {
                self.ToEdit().set_text("");
                self.StatusBar1().set_simple_text("Type a number.");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_conversion_covers_length_and_celsius_fahrenheit_kelvin() {
        assert!((convert(&KINDS[0], 1.0, 4, 1) - 1.609344).abs() < 1e-9);
        assert!((convert(&KINDS[2], 100.0, 0, 1) - 212.0).abs() < 1e-9);
        assert!((convert(&KINDS[2], 0.0, 2, 0) + 273.15).abs() < 1e-9);
    }
}
"#;

// ---- File Explorer ----------------------------------------------------------

fn file_explorer() -> std::io::Result<UnitFiles> {
    let (mut app, f) = form(
        "MainForm",
        "File Explorer",
        900,
        600,
        &[("OnCreate", event("FormCreate"))],
    );
    let app = &mut app;
    let top = add(
        app,
        f,
        f,
        "Panel",
        "AddressPanel",
        &[
            ("Align", ident("alTop")),
            ("Height", int(36)),
            ("BevelOuter", NONE()),
            ("Caption", text("")),
        ],
    );
    add(
        app,
        f,
        top,
        "Button",
        "UpButton",
        &at(
            6,
            6,
            60,
            25,
            &[
                ("Caption", text("&Up")),
                ("OnClick", event("UpButtonClick")),
            ],
        ),
    );
    add(
        app,
        f,
        top,
        "Edit",
        "PathEdit",
        &at(
            72,
            7,
            812,
            23,
            &[
                ("Anchors", anchors(&["akLeft", "akTop", "akRight"])),
                ("OnKeyPress", event("PathEditKeyPress")),
            ],
        ),
    );
    add(
        app,
        f,
        f,
        "StatusBar",
        "StatusBar1",
        &[("SimplePanel", bool(true))],
    );
    add(
        app,
        f,
        f,
        "TreeView",
        "Folders",
        &[
            ("Align", ident("alLeft")),
            ("Width", int(250)),
            ("ReadOnly", Value::Bool(true)),
            ("OnExpanding", event("FoldersExpanding")),
            ("OnChange", event("FoldersChange")),
        ],
    );
    add(
        app,
        f,
        f,
        "Splitter",
        "Splitter1",
        &[("Align", ident("alLeft")), ("Left", int(250))],
    );
    add(
        app,
        f,
        f,
        "ListView",
        "Files",
        &[
            ("Align", ident("alClient")),
            ("ViewStyle", ident("vsReport")),
            ("OnDblClick", event("FilesDblClick")),
            ("OnColumnClick", event("FilesColumnClick")),
        ],
    );
    unit(
        app,
        f,
        "",
        &[
            (
                "FormCreate",
                "{\n    let files = self.Files();\n    files.add_column(\"Name\", 320);\n    files.add_column(\"Size\", 100);\n    files.add_column(\"Modified\", 160);\n    files.add_column(\"Type\", 100);\n}\nlet tree = &mut self.Folders().items;\nfor root in roots() {\n    add_folder(tree, None, root);\n}\nlet home = std::env::var_os(\"USERPROFILE\").or_else(|| std::env::var_os(\"HOME\")).map(PathBuf::from);\nif let Some(home) = home {\n    self.show_folder(&home);\n}",
            ),
            (
                "FoldersExpanding",
                "// Folders are read when first opened: a placeholder child until then.\nlet node = args.node;\nlet Some(path) = PATHS.with_borrow(|p| sender.items.get(node).and_then(|n| p.get(n.data as usize).cloned())) else { return };\nlet placeholder = sender.items.get(node).map(|n| n.children().to_vec()).unwrap_or_default();\nif placeholder.len() == 1 && sender.items.get(placeholder[0]).is_some_and(|n| n.data == u64::MAX) {\n    sender.items.delete(placeholder[0]);\n    for sub in subfolders(&path) {\n        add_folder(&mut sender.items, Some(node), sub);\n    }\n}",
            ),
            (
                "FoldersChange",
                "let path = args.node.and_then(|n| sender.items.get(n)).and_then(|n| PATHS.with_borrow(|p| p.get(n.data as usize).cloned()));\nif let Some(path) = path {\n    self.list_files(&path);\n}",
            ),
            (
                "FilesDblClick",
                "let Some(i) = sender.selected() else { return };\nlet name = sender.items()[i].caption.clone();\nlet path = PathBuf::from(self.PathEdit().text()).join(&name);\nif path.is_dir() {\n    self.show_folder(&path);\n} else if let Err(e) = open_with_system(&path) {\n    self.show_message(&format!(\"Could not open {}: {e}\", path.display()));\n}",
            ),
            (
                "FilesColumnClick",
                "// A second click on the column sorts the other way.\nlet col = args.column;\nlet dir = if sender.sort_column() == Some(col) && sender.sort_direction() == SortDirection::Ascending { SortDirection::Descending } else { SortDirection::Ascending };\nsender.sort(col, dir);",
            ),
            (
                "UpButtonClick",
                "let path = PathBuf::from(self.PathEdit().text());\nif let Some(up) = path.parent() {\n    self.show_folder(up);\n}",
            ),
            (
                "PathEditKeyPress",
                "if args.ch == Some('\\r') {\n    args.ch = None;\n    let path = PathBuf::from(sender.text().trim());\n    if path.is_dir() {\n        self.list_files(&path);\n    } else {\n        self.StatusBar1().set_simple_text(&format!(\"{} is not a folder.\", path.display()));\n    }\n}",
            ),
        ],
        FILE_EXPLORER_HELPERS,
    )
}

const FILE_EXPLORER_HELPERS: &str = r#"
use std::path::{Path, PathBuf};

use ccl::comctrls::SortDirection;

thread_local! {
    /// The folder of each tree node (its `data` is the index here).
    static PATHS: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The drives (Windows) or `/`, and the home folder.
fn roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = if cfg!(windows) { (b'A'..=b'Z').map(|d| PathBuf::from(format!("{}:\\", d as char))).filter(|p| p.exists()).collect() } else { vec![PathBuf::from("/")] };
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        roots.insert(0, PathBuf::from(home));
    }
    roots
}

/// The folders in `dir`, sorted, without hidden ones.
fn subfolders(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).map(|d| d.flatten().map(|e| e.path()).filter(|p| p.is_dir() && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).collect()).unwrap_or_default();
    v.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    v
}

/// A tree node for `path` under `parent`, with a placeholder child (it
/// may have folders: they are read when it opens).
fn add_folder(tree: &mut TreeNodes, parent: Option<NodeId>, path: PathBuf) {
    let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
    let node = tree.add(parent, name);
    let i = PATHS.with_borrow_mut(|p| {
        p.push(path);
        p.len() - 1
    });
    if let Some(n) = tree.get_mut(node) {
        n.data = i as u64;
    }
    let placeholder = tree.add(Some(node), "...");
    if let Some(n) = tree.get_mut(placeholder) {
        n.data = u64::MAX;
    }
}

/// A file time as local time.
fn local_time(t: std::time::SystemTime) -> ccl::datetime::DateTime {
    let age = std::time::SystemTime::now().duration_since(t).unwrap_or_default();
    ccl::datetime::DateTime::from_delphi(ccl::datetime::DateTime::now().to_delphi() - age.as_secs_f64() / 86_400.0)
}

/// `1.5 MB` and the like.
fn size_text(n: u64) -> String {
    let units = ["bytes", "KB", "MB", "GB", "TB"];
    let (mut v, mut u) = (n as f64, 0);
    while v >= 1024.0 && u < units.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 { format!("{n} bytes") } else { format!("{v:.1} {}", units[u]) }
}

/// Opens a file with the program the system has for it.
fn open_with_system(path: &Path) -> std::io::Result<()> {
    // Not `cmd /C start`: cmd would read a name's `&` or `|` as a command of its own.
    let mut cmd = if cfg!(windows) {
        std::process::Command::new("explorer")
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else {
        std::process::Command::new("xdg-open")
    };
    cmd.arg(path).spawn().map(|_| ())
}

// Not handlers: the form's own methods.
impl MainForm {
    /// Lists the folder's entries: folders first, then files.
    fn list_files(&mut self, dir: &Path) {
        self.PathEdit().set_text(&dir.display().to_string());
        let mut entries: Vec<(bool, String, Option<std::fs::Metadata>)> = match std::fs::read_dir(dir) {
            Ok(d) => d.flatten().map(|e| (e.path().is_dir(), e.file_name().to_string_lossy().into_owned(), e.metadata().ok())).collect(),
            Err(e) => {
                self.StatusBar1().set_simple_text(&format!("{}: {e}", dir.display()));
                return;
            }
        };
        entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase())));
        let (mut folders, mut files, mut bytes) = (0, 0, 0u64);
        let list = self.Files();
        list.clear();
        for (is_dir, name, meta) in entries {
            let modified = meta.as_ref().and_then(|m| m.modified().ok()).map(|t| ccl::datetime::format("yyyy-mm-dd hh:nn", local_time(t))).unwrap_or_default();
            let (size, kind) = if is_dir {
                folders += 1;
                (String::new(), "Folder".to_string())
            } else {
                files += 1;
                let n = meta.as_ref().map_or(0, |m| m.len());
                bytes += n;
                (size_text(n), Path::new(&name).extension().map_or_else(|| "File".into(), |e| format!("{} file", e.to_string_lossy().to_uppercase())))
            };
            list.add_item(ccl::comctrls::ListItem::new(name, &[&size, &modified, &kind]));
        }
        self.StatusBar1().set_simple_text(&format!("{folders} folder(s), {files} file(s), {}", size_text(bytes)));
    }

    /// Lists `dir` (the tree stays where it is).
    fn show_folder(&mut self, dir: &Path) {
        self.list_files(dir);
    }
}
"#;

// ---- Web Browser ------------------------------------------------------------

fn web_browser() -> std::io::Result<UnitFiles> {
    let (mut app, f) = form(
        "MainForm",
        "Web Browser",
        1000,
        700,
        &[("OnCreate", event("FormCreate"))],
    );
    let app = &mut app;
    let top = add(
        app,
        f,
        f,
        "Panel",
        "NavPanel",
        &[
            ("Align", ident("alTop")),
            ("Height", int(36)),
            ("BevelOuter", NONE()),
            ("Caption", text("")),
        ],
    );
    for (i, (name, caption, handler)) in [
        ("BackButton", "<", "BackButtonClick"),
        ("ForwardButton", ">", "ForwardButtonClick"),
        ("ReloadButton", "Reload", "ReloadButtonClick"),
        ("HomeButton", "Home", "HomeButtonClick"),
    ]
    .into_iter()
    .enumerate()
    {
        add(
            app,
            f,
            top,
            "Button",
            name,
            &at(
                6 + i as i64 * 64,
                6,
                60,
                25,
                &[("Caption", text(caption)), ("OnClick", event(handler))],
            ),
        );
    }
    add(
        app,
        f,
        top,
        "Edit",
        "AddressEdit",
        &at(
            266,
            7,
            650,
            23,
            &[
                ("Anchors", anchors(&["akLeft", "akTop", "akRight"])),
                ("TextHint", text("Type an address or search")),
                ("OnKeyPress", event("AddressEditKeyPress")),
            ],
        ),
    );
    add(
        app,
        f,
        top,
        "Button",
        "GoButton",
        &at(
            924,
            6,
            64,
            25,
            &[
                ("Anchors", anchors(&["akTop", "akRight"])),
                ("Caption", text("&Go")),
                ("OnClick", event("GoButtonClick")),
            ],
        ),
    );
    add(
        app,
        f,
        f,
        "StatusBar",
        "StatusBar1",
        &[("SimplePanel", bool(true))],
    );
    add(
        app,
        f,
        f,
        "WebView",
        "Browser",
        &[
            ("Align", ident("alClient")),
            ("OnMessage", event("BrowserMessage")),
        ],
    );
    unit(
        app,
        f,
        "",
        &[
            ("FormCreate", "self.go(HOME);"),
            (
                "BackButtonClick",
                "self.Browser().execute_script(\"history.back()\");",
            ),
            (
                "ForwardButtonClick",
                "self.Browser().execute_script(\"history.forward()\");",
            ),
            (
                "ReloadButtonClick",
                "self.Browser().execute_script(\"location.reload()\");",
            ),
            ("HomeButtonClick", "self.go(HOME);"),
            (
                "GoButtonClick",
                "let text = self.AddressEdit().text().to_string();\nself.go(&text);",
            ),
            (
                "AddressEditKeyPress",
                "if args.ch == Some('\\r') {\n    args.ch = None;\n    let text = sender.text().to_string();\n    self.go(&text);\n}",
            ),
            (
                "BrowserMessage",
                "// The page talks with window.chrome.webview.postMessage(...).\nself.StatusBar1().set_simple_text(&args.message);",
            ),
        ],
        WEB_BROWSER_HELPERS,
    )
}

const WEB_BROWSER_HELPERS: &str = r#"
const HOME: &str = "https://www.rust-lang.org/";

/// What was typed as an address: a URL, a host name, or a search.
fn address_of(text: &str) -> String {
    let t = text.trim();
    if t.contains("://") || t.starts_with("about:") {
        t.to_string()
    } else if !t.contains(' ') && t.contains('.') {
        format!("https://{t}")
    } else {
        let q: String = t.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else if b == b' ' { "+".into() } else { format!("%{b:02X}") }).collect();
        format!("https://duckduckgo.com/?q={q}")
    }
}

// Not handlers: the form's own methods.
impl MainForm {
    fn go(&mut self, text: &str) {
        let url = address_of(text);
        self.AddressEdit().set_text(&url);
        self.Browser().navigate(url.clone());
        self.StatusBar1().set_simple_text(&url);
    }
}

#[cfg(test)]
mod tests {
    use super::address_of;

    #[test]
    fn addresses() {
        assert_eq!(address_of("example.com"), "https://example.com");
        assert_eq!(address_of("http://x.org/a"), "http://x.org/a");
        assert_eq!(address_of("rust gui"), "https://duckduckgo.com/?q=rust+gui");
    }
}
"#;

// ---- CSV Editor -------------------------------------------------------------

fn csv_editor() -> std::io::Result<UnitFiles> {
    let (mut app, f) = form(
        "MainForm",
        "Untitled - CSV Editor",
        900,
        600,
        &[("OnCreate", event("FormCreate"))],
    );
    let app = &mut app;
    let menu = main_menu(app, f);
    let file = item(app, f, menu, "FileMenu", "&File", "", "");
    item(app, f, file, "NewItem", "&New", "Ctrl+N", "NewItemClick");
    item(
        app,
        f,
        file,
        "OpenItem",
        "&Open...",
        "Ctrl+O",
        "OpenItemClick",
    );
    item(app, f, file, "SaveItem", "&Save", "Ctrl+S", "SaveItemClick");
    item(
        app,
        f,
        file,
        "SaveAsItem",
        "Save &As...",
        "",
        "SaveAsItemClick",
    );
    item(app, f, file, "FileSep", "-", "", "");
    item(app, f, file, "ExitItem", "E&xit", "", "ExitItemClick");
    let edit = item(app, f, menu, "EditMenu", "&Edit", "", "");
    item(
        app,
        f,
        edit,
        "AddRowItem",
        "Add &Row",
        "Ctrl+R",
        "AddRowClick",
    );
    item(
        app,
        f,
        edit,
        "DeleteRowItem",
        "&Delete Row",
        "Ctrl+Shift+R",
        "DeleteRowClick",
    );
    item(
        app,
        f,
        edit,
        "AddColumnItem",
        "Add &Column",
        "Ctrl+L",
        "AddColumnClick",
    );
    item(app, f, edit, "EditSep", "-", "", "");
    item(
        app,
        f,
        edit,
        "SortItem",
        "&Sort by This Column",
        "",
        "SortClick",
    );
    let bar = add(
        app,
        f,
        f,
        "Panel",
        "ButtonPanel",
        &[
            ("Align", ident("alTop")),
            ("Height", int(36)),
            ("BevelOuter", NONE()),
            ("Caption", text("")),
        ],
    );
    for (i, (name, caption, handler)) in [
        ("AddRowButton", "Add &Row", "AddRowClick"),
        ("DeleteRowButton", "&Delete Row", "DeleteRowClick"),
        ("AddColumnButton", "Add &Column", "AddColumnClick"),
        ("SortButton", "&Sort", "SortClick"),
    ]
    .into_iter()
    .enumerate()
    {
        add(
            app,
            f,
            bar,
            "Button",
            name,
            &at(
                6 + i as i64 * 100,
                6,
                94,
                25,
                &[("Caption", text(caption)), ("OnClick", event(handler))],
            ),
        );
    }
    add(
        app,
        f,
        f,
        "StatusBar",
        "StatusBar1",
        &[("SimplePanel", bool(true))],
    );
    add(
        app,
        f,
        f,
        "StringGrid",
        "Grid",
        &[
            ("Align", ident("alClient")),
            (
                "Options",
                Value::Set(
                    [
                        "goFixedVertLine",
                        "goFixedHorzLine",
                        "goVertLine",
                        "goHorzLine",
                        "goRangeSelect",
                        "goEditing",
                        "goTabs",
                        "goColSizing",
                    ]
                    .map(String::from)
                    .to_vec(),
                ),
            ),
            ("OnSelectCell", event("GridSelectCell")),
            ("OnSetEditText", event("GridSetEditText")),
        ],
    );
    add(
        app,
        f,
        f,
        "OpenDialog",
        "OpenDialog1",
        &[(
            "Filter",
            text("CSV files (*.csv)|*.csv|Text files (*.txt)|*.txt|All files (*.*)|*.*"),
        )],
    );
    add(
        app,
        f,
        f,
        "SaveDialog",
        "SaveDialog1",
        &[
            (
                "Filter",
                text("CSV files (*.csv)|*.csv|All files (*.*)|*.*"),
            ),
            ("DefaultExt", text("csv")),
        ],
    );
    unit(
        app,
        f,
        "",
        &[
            (
                "FormCreate",
                "let rows = vec![vec![\"Name\".to_string(), \"Quantity\".into(), \"Price\".into()], vec![\"Apples\".into(), \"3\".into(), \"0.50\".into()], vec![\"Pears\".into(), \"2\".into(), \"0.75\".into()]];\nself.show_rows(&rows);",
            ),
            (
                "NewItemClick",
                "self.show_rows(&[vec![\"A\".to_string(), \"B\".into(), \"C\".into()], vec![String::new(); 3]]);\nFILE.with_borrow_mut(|f| *f = None);\nSEP.set(',');\nself.show_title();",
            ),
            (
                "OpenItemClick",
                "let d = self.controls().OpenDialog1;\nif self.with_taken_as::<OpenDialog, _>(d, |app, x| x.execute(app)).unwrap_or(false) {\n    let path = std::path::PathBuf::from(self.OpenDialog1().file_name());\n    match std::fs::read_to_string(&path) {\n        Ok(text) => {\n            SEP.set(sniff_sep(&text));\n            self.show_rows(&parse_csv(&text));\n            FILE.with_borrow_mut(|f| *f = Some(path));\n            self.show_title();\n        }\n        Err(e) => self.show_message(&format!(\"Could not open {}: {e}\", path.display())),\n    }\n}",
            ),
            ("SaveItemClick", "self.save(false);"),
            ("SaveAsItemClick", "self.save(true);"),
            (
                "ExitItemClick",
                "let form = self.controls().form;\nself.close_form(form);",
            ),
            (
                "AddRowClick",
                "let g = self.Grid();\nlet n = g.row_count();\ng.set_row_count(n + 1);",
            ),
            (
                "DeleteRowClick",
                "let g = self.Grid();\nlet r = g.row();\nif r >= g.fixed_rows() && g.row_count() > g.fixed_rows() + 1 {\n    g.delete_row(r);\n}",
            ),
            (
                "AddColumnClick",
                "let g = self.Grid();\nlet n = g.col_count();\ng.set_col_count(n + 1);\ng.set_cell(n, 0, &column_name(n));\ng.set_col_width(n, 120);",
            ),
            (
                "SortClick",
                "let mut rows = self.rows();\nlet col = self.Grid().col();\nif rows.len() > 2 {\n    rows[1..].sort_by(|a, b| {\n        let (x, y) = (a.get(col).map_or(\"\", |s| s.as_str()), b.get(col).map_or(\"\", |s| s.as_str()));\n        match (x.parse::<f64>(), y.parse::<f64>()) {\n            (Ok(x), Ok(y)) => x.total_cmp(&y),\n            _ => x.to_lowercase().cmp(&y.to_lowercase()),\n        }\n    });\n    self.show_rows(&rows);\n}",
            ),
            (
                "GridSelectCell",
                "let col = args.col;\nlet rows = rows_of(sender);\nself.show_column(&rows, col);",
            ),
            (
                "GridSetEditText",
                "// The grid stores the text after this event: here first.\nsender.set_cell(args.col, args.row, &args.value);\nlet col = args.col;\nlet rows = rows_of(sender);\nself.show_column(&rows, col);",
            ),
        ],
        CSV_EDITOR_HELPERS,
    )
}

const CSV_EDITOR_HELPERS: &str = r#"
thread_local! {
    static FILE: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
    /// The separator of the file that was opened (saving keeps it).
    static SEP: std::cell::Cell<char> = const { std::cell::Cell::new(',') };
}

/// `A`, `B`, ... `Z`, `AA`, ... for column `n`.
fn column_name(mut n: usize) -> String {
    let mut s = String::new();
    loop {
        s.insert(0, (b'A' + (n % 26) as u8) as char);
        if n < 26 {
            return s;
        }
        n = n / 26 - 1;
    }
}

/// `;` when the first line has more semicolons than commas, else `,`.
fn sniff_sep(text: &str) -> char {
    if text.lines().next().is_some_and(|l| l.matches(';').count() > l.matches(',').count()) { ';' } else { ',' }
}

/// The rows of a CSV text (commas or semicolons; quotes as RFC 4180 has them).
fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let sep = sniff_sep(text);
    let (mut rows, mut row, mut field, mut quoted) = (Vec::new(), Vec::new(), String::new(), false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            c if c == sep && !quoted => row.push(std::mem::take(&mut field)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            c => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// The rows as CSV text.
fn to_csv(rows: &[Vec<String>], sep: char) -> String {
    let field = |f: &String| if f.contains([sep, '"', '\n', '\r']) { format!("\"{}\"", f.replace('"', "\"\"")) } else { f.clone() };
    rows.iter().map(|r| r.iter().map(field).collect::<Vec<_>>().join(&sep.to_string()) + "\n").collect()
}

/// The grid's cells (the first row is the header), without the row numbers.
fn rows_of(g: &StringGrid) -> Vec<Vec<String>> {
    (0..g.row_count()).map(|r| (g.fixed_cols()..g.col_count()).map(|c| g.cell(c, r).to_string()).collect()).collect()
}

// Not handlers: the form's own methods.
impl MainForm {
    fn rows(&mut self) -> Vec<Vec<String>> {
        rows_of(self.Grid())
    }

    /// Fills the grid: a numbered row per record, the header row fixed.
    fn show_rows(&mut self, rows: &[Vec<String>]) {
        let cols = rows.iter().map(|r| r.len()).max().unwrap_or(1).max(1);
        let g = self.Grid();
        g.set_col_count(cols + 1);
        g.set_row_count(rows.len().max(2));
        g.set_fixed_cols(1);
        g.set_fixed_rows(1);
        g.set_col_width(0, 40);
        for r in 0..g.row_count() {
            g.set_cell(0, r, &if r == 0 { String::new() } else { r.to_string() });
            for c in 0..cols {
                g.set_cell(c + 1, r, rows.get(r).and_then(|row| row.get(c)).map_or("", |s| s.as_str()));
            }
        }
        for c in 1..=cols {
            g.set_col_width(c, 120);
        }
        self.show_title();
    }

    fn show_title(&mut self) {
        let name = FILE.with_borrow(|f| f.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned())).unwrap_or_else(|| "Untitled".into());
        let form = self.controls().form;
        if let Some(f) = self.form_mut(form) {
            f.set_caption(format!("{name} - CSV Editor"));
        }
    }

    /// The column's count, sum and average in the status bar.
    fn show_column(&mut self, rows: &[Vec<String>], col: usize) {
        let Some(c) = col.checked_sub(1) else { return };
        let nums: Vec<f64> = rows.iter().skip(1).filter_map(|r| r.get(c)?.trim().parse().ok()).collect();
        let head = rows.first().and_then(|r| r.get(c)).cloned().unwrap_or_default();
        let text = if nums.is_empty() {
            format!("{head}: no numbers")
        } else {
            let sum: f64 = nums.iter().sum();
            format!("{head}: {} number(s), sum {sum}, average {:.4}", nums.len(), sum / nums.len() as f64)
        };
        self.StatusBar1().set_simple_text(&text);
    }

    fn save(&mut self, ask: bool) {
        let mut path = FILE.with_borrow(|f| f.clone());
        if ask || path.is_none() {
            let d = self.controls().SaveDialog1;
            if !self.with_taken_as::<SaveDialog, _>(d, |app, x| x.execute(app)).unwrap_or(false) {
                return;
            }
            path = Some(std::path::PathBuf::from(self.SaveDialog1().file_name()));
        }
        let Some(path) = path else { return };
        let rows = self.rows();
        match std::fs::write(&path, to_csv(&rows, SEP.get())) {
            Ok(()) => {
                FILE.with_borrow_mut(|f| *f = Some(path.clone()));
                self.show_title();
                self.StatusBar1().set_simple_text(&format!("Saved {}.", path.display()));
            }
            Err(e) => self.show_message(&format!("Could not save {}: {e}", path.display())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_round_trips() {
        let rows = parse_csv("a,b\n\"x, y\",\"say \"\"hi\"\"\"\n");
        assert_eq!(rows, vec![vec!["a".to_string(), "b".into()], vec!["x, y".into(), "say \"hi\"".into()]]);
        assert_eq!(parse_csv(&to_csv(&rows, ',')), rows);
        let semi = "a;b\n\"x;y\";\"p\r\nq\"\n";
        let rows = parse_csv(semi);
        assert_eq!(sniff_sep(semi), ';');
        assert_eq!(parse_csv(&to_csv(&rows, ';')), rows);
        assert_eq!(column_name(0), "A");
        assert_eq!(column_name(27), "AB");
    }
}
"#;

// ---- Snake ------------------------------------------------------------------

fn snake() -> std::io::Result<UnitFiles> {
    let (mut app, f) = form(
        "MainForm",
        "Snake",
        520,
        580,
        &[
            ("BorderStyle", ident("bsSingle")),
            ("KeyPreview", bool(true)),
            ("OnCreate", event("FormCreate")),
            ("OnKeyDown", event("FormKeyDown")),
        ],
    );
    let app = &mut app;
    let menu = main_menu(app, f);
    let game = item(app, f, menu, "GameMenu", "&Game", "", "");
    item(
        app,
        f,
        game,
        "NewGameItem",
        "&New Game",
        "F2",
        "NewGameClick",
    );
    item(app, f, game, "PauseItem", "&Pause", "P", "PauseClick");
    item(app, f, game, "GameSep", "-", "", "");
    item(app, f, game, "ExitItem", "E&xit", "", "ExitItemClick");
    add(
        app,
        f,
        f,
        "StatusBar",
        "StatusBar1",
        &[("SimplePanel", bool(true))],
    );
    add(
        app,
        f,
        f,
        "PaintBox",
        "Board",
        &[
            ("Align", ident("alClient")),
            ("Color", ident("clBlack")),
            ("ParentColor", bool(false)),
        ],
    );
    add(
        app,
        f,
        f,
        "Timer",
        "Timer1",
        &[("Interval", int(120)), ("OnTimer", event("Timer1Timer"))],
    );
    unit(
        app,
        f,
        "",
        &[
            (
                "FormCreate",
                "self.Board().on_paint = Some(std::rc::Rc::new(|c, info| draw(c, info.client)));\nself.new_game();",
            ),
            ("NewGameClick", "self.new_game();"),
            (
                "PauseClick",
                "if !GAME.with_borrow(|g| g.started && g.alive) {\n    return;\n}\nlet on = !self.Timer1().enabled();\nself.Timer1().set_enabled(on);\nself.StatusBar1().set_simple_text(if on { \"Go!\" } else { \"Paused: P goes on.\" });",
            ),
            (
                "ExitItemClick",
                "let form = self.controls().form;\nself.close_form(form);",
            ),
            (
                "FormKeyDown",
                "let dir = match args.key {\n    Some(VirtualKey::LEFT) => (-1, 0),\n    Some(VirtualKey::RIGHT) => (1, 0),\n    Some(VirtualKey::UP) => (0, -1),\n    Some(VirtualKey::DOWN) => (0, 1),\n    _ => return,\n};\nargs.key = None;\n// The game waits for the first arrow key.\nlet start = GAME.with_borrow_mut(|g| {\n    g.turn(dir);\n    let start = g.alive && !g.started;\n    g.started = true;\n    start\n});\nif start {\n    self.Timer1().set_enabled(true);\n}",
            ),
            (
                "Timer1Timer",
                "let (alive, score) = GAME.with_borrow_mut(|g| {\n    g.step();\n    (g.alive, g.snake.len() - 3)\n});\nself.Board().ctl_mut().invalidate();\nif alive {\n    self.StatusBar1().set_simple_text(&format!(\"Score: {score}   (arrow keys steer, P pauses)\"));\n} else {\n    sender.set_enabled(false);\n    self.StatusBar1().set_simple_text(&format!(\"Game over: score {score}. F2 plays again.\"));\n}",
            ),
        ],
        SNAKE_HELPERS,
    )
}

const SNAKE_HELPERS: &str = r#"
use std::collections::VecDeque;

const W: i32 = 25;
const H: i32 = 25;

/// The game: the snake (head first), where it goes, and the food.
struct Game {
    snake: VecDeque<(i32, i32)>,
    dir: (i32, i32),
    next_dir: (i32, i32),
    food: (i32, i32),
    alive: bool,
    /// Whether an arrow key started it.
    started: bool,
    seed: u64,
}

impl Game {
    fn new(seed: u64) -> Game {
        let mut g = Game { snake: VecDeque::from([(12, 12), (11, 12), (10, 12)]), dir: (1, 0), next_dir: (1, 0), food: (0, 0), alive: true, started: false, seed: seed | 1 };
        g.place_food();
        g
    }

    /// A pseudo-random number (xorshift).
    fn random(&mut self) -> u64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed
    }

    fn place_food(&mut self) {
        loop {
            let f = ((self.random() % W as u64) as i32, (self.random() % H as u64) as i32);
            if !self.snake.contains(&f) {
                self.food = f;
                return;
            }
        }
    }

    /// Turns, but not back on itself.
    fn turn(&mut self, d: (i32, i32)) {
        if (d.0 + self.dir.0, d.1 + self.dir.1) != (0, 0) {
            self.next_dir = d;
        }
    }

    fn step(&mut self) {
        if !self.alive {
            return;
        }
        self.dir = self.next_dir;
        let (x, y) = self.snake[0];
        let head = (x + self.dir.0, y + self.dir.1);
        if head.0 < 0 || head.1 < 0 || head.0 >= W || head.1 >= H || self.snake.iter().take(self.snake.len() - 1).any(|p| *p == head) {
            self.alive = false;
            return;
        }
        self.snake.push_front(head);
        if head == self.food {
            self.place_food();
        } else {
            self.snake.pop_back();
        }
    }
}

thread_local! {
    static GAME: std::cell::RefCell<Game> = std::cell::RefCell::new(Game::new(1));
}

fn draw(c: &mut dyn ccl::graphics::Canvas, area: Rect) {
    let cell = (area.width() / W).min(area.height() / H).max(1);
    let (ox, oy) = ((area.width() - cell * W) / 2, (area.height() - cell * H) / 2);
    let square = |x: i32, y: i32| Rect::new(ox + x * cell + 1, oy + y * cell + 1, ox + (x + 1) * cell - 1, oy + (y + 1) * cell - 1);
    c.frame_rect(Rect::new(ox - 1, oy - 1, ox + cell * W + 1, oy + cell * H + 1), Color::Rgb(80, 80, 80));
    GAME.with_borrow(|g| {
        c.fill_rect(square(g.food.0, g.food.1), Color::Rgb(230, 60, 60));
        for (i, (x, y)) in g.snake.iter().enumerate() {
            let color = if !g.alive { Color::Rgb(120, 120, 120) } else if i == 0 { Color::Rgb(140, 255, 140) } else { Color::Rgb(40, 180, 70) };
            c.fill_rect(square(*x, *y), color);
        }
    });
}

// Not handlers: the form's own methods.
impl MainForm {
    fn new_game(&mut self) {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |d| d.as_nanos() as u64);
        GAME.with_borrow_mut(|g| *g = Game::new(seed));
        self.Timer1().set_enabled(false);
        self.Board().ctl_mut().invalidate();
        self.StatusBar1().set_simple_text("Press an arrow key to start (P pauses).");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_snake_moves_and_hits_the_wall() {
        let mut g = Game::new(42);
        g.food = (0, 0);
        g.step();
        assert_eq!(g.snake[0], (13, 12));
        for _ in 0..20 {
            g.step();
        }
        assert!(!g.alive);
    }
}
"#;

// ---- Address Book -----------------------------------------------------------

fn address_book() -> std::io::Result<UnitFiles> {
    let (mut app, f) = form(
        "MainForm",
        "Address Book",
        760,
        480,
        &[
            ("OnCreate", event("FormCreate")),
            ("OnClose", event("FormClose")),
        ],
    );
    let app = &mut app;
    let left = add(
        app,
        f,
        f,
        "Panel",
        "ListPanel",
        &[
            ("Align", ident("alLeft")),
            ("Width", int(260)),
            ("BevelOuter", NONE()),
            ("Caption", text("")),
        ],
    );
    add(
        app,
        f,
        left,
        "Edit",
        "SearchEdit",
        &[
            ("Align", ident("alTop")),
            ("TextHint", text("Search")),
            ("OnChange", event("SearchEditChange")),
        ],
    );
    add(
        app,
        f,
        left,
        "ListBox",
        "People",
        &[
            ("Align", ident("alClient")),
            ("OnClick", event("PeopleClick")),
        ],
    );
    add(
        app,
        f,
        f,
        "Splitter",
        "Splitter1",
        &[("Align", ident("alLeft")), ("Left", int(260))],
    );
    add(
        app,
        f,
        f,
        "StatusBar",
        "StatusBar1",
        &[("SimplePanel", bool(true))],
    );
    let card = add(
        app,
        f,
        f,
        "Panel",
        "CardPanel",
        &[
            ("Align", ident("alClient")),
            ("BevelOuter", NONE()),
            ("Caption", text("")),
        ],
    );
    for (i, (name, caption)) in [
        ("NameEdit", "&Name"),
        ("EmailEdit", "&Email"),
        ("PhoneEdit", "&Phone"),
        ("BirthdayEdit", "&Birthday"),
    ]
    .into_iter()
    .enumerate()
    {
        add(
            app,
            f,
            card,
            "LabeledEdit",
            name,
            &at(
                16,
                12 + i as i64 * 52,
                440,
                44,
                &[
                    ("EditLabel.Caption", text(caption)),
                    ("Anchors", anchors(&["akLeft", "akTop", "akRight"])),
                ],
            ),
        );
    }
    let notes_label = add(
        app,
        f,
        card,
        "Label",
        "NotesLabel",
        &at(16, 232, 100, 17, &[("Caption", text("N&otes"))]),
    );
    let notes = add(
        app,
        f,
        card,
        "Memo",
        "NotesMemo",
        &at(
            16,
            252,
            440,
            110,
            &[
                (
                    "Anchors",
                    anchors(&["akLeft", "akTop", "akRight", "akBottom"]),
                ),
                ("ScrollBars", ident("ssVertical")),
            ],
        ),
    );
    focus(app, notes_label, notes);
    for (i, (name, caption, handler)) in [
        ("NewButton", "&New", "NewButtonClick"),
        ("SaveButton", "&Save", "SaveButtonClick"),
        ("DeleteButton", "&Delete", "DeleteButtonClick"),
    ]
    .into_iter()
    .enumerate()
    {
        add(
            app,
            f,
            card,
            "Button",
            name,
            &at(
                16 + i as i64 * 100,
                378,
                92,
                28,
                &[
                    ("Caption", text(caption)),
                    ("Anchors", anchors(&["akLeft", "akBottom"])),
                    ("OnClick", event(handler)),
                ],
            ),
        );
    }
    unit(
        app,
        f,
        "",
        &[
            (
                "FormCreate",
                "BOOK.with_borrow_mut(|b| *b = load());\nself.fill_list(\"\");\nself.show_card(None);",
            ),
            ("FormClose", "save_book();"),
            (
                "SearchEditChange",
                "let q = sender.text().to_string();\nself.fill_list(&q);",
            ),
            (
                "PeopleClick",
                "let i = sender.item_index();\nlet person = SHOWN.with_borrow(|s| usize::try_from(i).ok().and_then(|i| s.get(i).copied()));\nself.show_card(person);",
            ),
            (
                "NewButtonClick",
                "self.show_card(None);\nlet name = self.controls().NameEdit;\nself.set_focus(name.id());",
            ),
            (
                "SaveButtonClick",
                "let p = Person {\n    name: self.NameEdit().text().trim().to_string(),\n    email: self.EmailEdit().text().trim().to_string(),\n    phone: self.PhoneEdit().text().trim().to_string(),\n    birthday: self.BirthdayEdit().text().trim().to_string(),\n    notes: self.NotesMemo().text().trim_end().replace('\\n', \"\\\\n\").replace('\\r', \"\"),\n};\nif p.name.is_empty() {\n    self.show_message(\"A contact needs a name.\");\n    return;\n}\nlet editing = EDITING.with_borrow(|e| *e);\nlet at = BOOK.with_borrow_mut(|b| match editing {\n    Some(i) if i < b.len() => {\n        b[i] = p;\n        i\n    }\n    _ => {\n        b.push(p);\n        b.len() - 1\n    }\n});\nsave_book();\nlet q = self.SearchEdit().text().to_string();\nself.fill_list(&q);\nself.show_card(Some(at));\nself.StatusBar1().set_simple_text(\"Saved.\");",
            ),
            (
                "DeleteButtonClick",
                "let Some(i) = EDITING.with_borrow(|e| *e) else { return };\nlet name = BOOK.with_borrow(|b| b.get(i).map(|p| p.name.clone())).unwrap_or_default();\nif self.message_dlg(\"Address Book\", &format!(\"Delete {name}?\"), MsgDlgType::Confirmation, MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No])) == ModalResult::Yes {\n    BOOK.with_borrow_mut(|b| b.remove(i));\n    save_book();\n    let q = self.SearchEdit().text().to_string();\n    self.fill_list(&q);\n    self.show_card(None);\n}",
            ),
        ],
        ADDRESS_BOOK_HELPERS,
    )
}

const ADDRESS_BOOK_HELPERS: &str = r#"
/// A contact (the notes keep their line breaks as `\n`).
#[derive(Clone, Debug, Default, PartialEq)]
struct Person {
    name: String,
    email: String,
    phone: String,
    birthday: String,
    notes: String,
}

thread_local! {
    static BOOK: std::cell::RefCell<Vec<Person>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The contacts the list shows (indexes into the book).
    static SHOWN: std::cell::RefCell<Vec<usize>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The contact on the card (`None`: a new one).
    static EDITING: std::cell::RefCell<Option<usize>> = const { std::cell::RefCell::new(None) };
}

/// The book's file: `contacts.tsv` in the user's data folder.
fn book_file() -> std::path::PathBuf {
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("XDG_DATA_HOME"))
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local").join("share"));
    base.join("address-book").join("contacts.tsv")
}

/// A tab-separated line per contact.
fn to_tsv(book: &[Person]) -> String {
    let clean = |s: &str| s.replace(['\t', '\n'], " ");
    book.iter().map(|p| format!("{}\t{}\t{}\t{}\t{}\n", clean(&p.name), clean(&p.email), clean(&p.phone), clean(&p.birthday), clean(&p.notes))).collect()
}

fn from_tsv(text: &str) -> Vec<Person> {
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let mut f = l.split('\t').map(str::to_string);
            let mut next = || f.next().unwrap_or_default();
            Person { name: next(), email: next(), phone: next(), birthday: next(), notes: next() }
        })
        .collect()
}

fn load() -> Vec<Person> {
    from_tsv(&std::fs::read_to_string(book_file()).unwrap_or_default())
}

fn save_book() {
    let file = book_file();
    let text = BOOK.with_borrow(|b| to_tsv(b));
    let _ = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| std::fs::write(&file, text));
}

// Not handlers: the form's own methods.
impl MainForm {
    /// The contacts whose name, email or phone has `query`, by name.
    fn fill_list(&mut self, query: &str) {
        let q = query.trim().to_lowercase();
        let (names, shown): (Vec<String>, Vec<usize>) = BOOK.with_borrow(|b| {
            let mut idx: Vec<usize> = (0..b.len()).filter(|i| q.is_empty() || [&b[*i].name, &b[*i].email, &b[*i].phone].iter().any(|f| f.to_lowercase().contains(&q))).collect();
            idx.sort_by_key(|i| b[*i].name.to_lowercase());
            (idx.iter().map(|i| b[*i].name.clone()).collect(), idx)
        });
        let n = names.len();
        self.People().items_mut().set_from_vec(names);
        SHOWN.with_borrow_mut(|s| *s = shown);
        let total = BOOK.with_borrow(|b| b.len());
        self.StatusBar1().set_simple_text(&format!("{n} of {total} contact(s)"));
    }

    /// Shows the contact `i` on the card (`None`: an empty card).
    fn show_card(&mut self, i: Option<usize>) {
        let p = i.and_then(|i| BOOK.with_borrow(|b| b.get(i).cloned())).unwrap_or_default();
        EDITING.with_borrow_mut(|e| *e = i);
        self.NameEdit().set_text(&p.name);
        self.EmailEdit().set_text(&p.email);
        self.PhoneEdit().set_text(&p.phone);
        self.BirthdayEdit().set_text(&p.birthday);
        self.NotesMemo().set_text(&p.notes.replace("\\n", "\n"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contacts_round_trip() {
        let book = vec![Person { name: "Ada Lovelace".into(), email: "ada@example.com".into(), phone: "1815".into(), birthday: "10 December".into(), notes: "Analyst\\nPoet".into() }];
        assert_eq!(from_tsv(&to_tsv(&book)), book);
    }
}
"#;

// ---- Pomodoro Timer ---------------------------------------------------------

fn pomodoro() -> std::io::Result<UnitFiles> {
    let (mut app, f) = form(
        "MainForm",
        "Pomodoro Timer",
        400,
        330,
        &[
            ("BorderStyle", ident("bsSingle")),
            ("OnCreate", event("FormCreate")),
        ],
    );
    let app = &mut app;
    add(
        app,
        f,
        f,
        "Label",
        "PhaseLabel",
        &at(
            16,
            12,
            352,
            24,
            &[
                ("Caption", text("Work")),
                ("Alignment", ident("taCenter")),
                ("AutoSize", bool(false)),
                ("Font.Size", int(14)),
            ],
        ),
    );
    add(
        app,
        f,
        f,
        "Label",
        "TimeLabel",
        &at(
            16,
            40,
            352,
            70,
            &[
                ("Caption", text("25:00")),
                ("Alignment", ident("taCenter")),
                ("AutoSize", bool(false)),
                ("Font.Name", text("Consolas")),
                ("Font.Size", int(40)),
            ],
        ),
    );
    add(
        app,
        f,
        f,
        "ProgressBar",
        "Progress",
        &at(16, 118, 352, 18, &[("Max", int(1000))]),
    );
    for (i, (name, caption, handler)) in [
        ("StartButton", "&Start", "StartButtonClick"),
        ("SkipButton", "S&kip", "SkipButtonClick"),
        ("ResetButton", "&Reset", "ResetButtonClick"),
    ]
    .into_iter()
    .enumerate()
    {
        add(
            app,
            f,
            f,
            "Button",
            name,
            &at(
                16 + i as i64 * 120,
                150,
                112,
                30,
                &[("Caption", text(caption)), ("OnClick", event(handler))],
            ),
        );
    }
    add(
        app,
        f,
        f,
        "Label",
        "WorkLabel",
        &at(16, 202, 120, 17, &[("Caption", text("Work (minutes):"))]),
    );
    add(
        app,
        f,
        f,
        "SpinEdit",
        "WorkSpin",
        &at(
            140,
            198,
            60,
            23,
            &[
                ("MinValue", int(1)),
                ("MaxValue", int(120)),
                ("Value", int(25)),
            ],
        ),
    );
    add(
        app,
        f,
        f,
        "Label",
        "BreakLabel",
        &at(214, 202, 100, 17, &[("Caption", text("Break:"))]),
    );
    add(
        app,
        f,
        f,
        "SpinEdit",
        "BreakSpin",
        &at(
            300,
            198,
            60,
            23,
            &[
                ("MinValue", int(1)),
                ("MaxValue", int(60)),
                ("Value", int(5)),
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
            ("SimplePanel", bool(true)),
            ("SimpleText", text("Pomodoros done: 0")),
        ],
    );
    add(
        app,
        f,
        f,
        "Timer",
        "Timer1",
        &[
            ("Interval", int(250)),
            ("Enabled", bool(false)),
            ("OnTimer", event("Timer1Timer")),
        ],
    );
    add(
        app,
        f,
        f,
        "TrayIcon",
        "TrayIcon1",
        &[
            ("Hint", text("Pomodoro Timer")),
            ("Visible", bool(true)),
            ("BalloonTitle", text("Pomodoro Timer")),
        ],
    );
    unit(
        app,
        f,
        "",
        &[
            ("FormCreate", "self.show_time();"),
            (
                "StartButtonClick",
                "let running = TIMER.with_borrow_mut(|t| {\n    if let Some(s) = t.started.take() {\n        t.before += s.elapsed();\n        false\n    } else {\n        t.started = Some(std::time::Instant::now());\n        true\n    }\n});\nself.Timer1().set_enabled(running);\nsender.ctl.set_caption(if running { \"&Pause\" } else { \"&Start\" });",
            ),
            ("SkipButtonClick", "self.next_phase(false);"),
            (
                "ResetButtonClick",
                "TIMER.with_borrow_mut(|t| *t = Pomodoro::default());\nself.Timer1().set_enabled(false);\nself.StartButton().ctl.set_caption(\"&Start\");\nself.StatusBar1().set_simple_text(\"Pomodoros done: 0\");\nself.show_time();",
            ),
            (
                "Timer1Timer",
                "if self.left().is_zero() {\n    self.next_phase(true);\n} else {\n    self.show_time();\n}",
            ),
        ],
        POMODORO_HELPERS,
    )
}

const POMODORO_HELPERS: &str = r#"
use std::time::{Duration, Instant};

/// The phase (work or break), how long it has run, and the count.
#[derive(Default)]
struct Pomodoro {
    on_break: bool,
    before: Duration,
    started: Option<Instant>,
    done: u32,
}

thread_local! {
    static TIMER: std::cell::RefCell<Pomodoro> = std::cell::RefCell::new(Pomodoro::default());
}

// Not handlers: the form's own methods.
impl MainForm {
    fn phase_length(&mut self) -> Duration {
        let minutes = if TIMER.with_borrow(|t| t.on_break) { self.BreakSpin().value() } else { self.WorkSpin().value() };
        Duration::from_secs(minutes.max(1) as u64 * 60)
    }

    fn left(&mut self) -> Duration {
        let length = self.phase_length();
        let ran = TIMER.with_borrow(|t| t.before + t.started.map_or(Duration::ZERO, |s| s.elapsed()));
        length.saturating_sub(ran)
    }

    fn show_time(&mut self) {
        let (left, length) = (self.left(), self.phase_length());
        let s = left.as_secs() + u64::from(left.subsec_millis() > 0);
        self.TimeLabel().set_caption(format!("{:02}:{:02}", s / 60, s % 60));
        let done = 1000 - (left.as_millis() * 1000 / length.as_millis().max(1)) as i32;
        self.Progress().set_position(done);
        let phase = if TIMER.with_borrow(|t| t.on_break) { "Break" } else { "Work" };
        self.PhaseLabel().set_caption(phase);
        self.TrayIcon1().set_hint(format!("Pomodoro Timer: {phase}, {:02}:{:02} left", s / 60, s % 60));
    }

    /// Work becomes a break and back; `notify` tells the user (the time
    /// ran out).
    fn next_phase(&mut self, notify: bool) {
        let (on_break, done) = TIMER.with_borrow_mut(|t| {
            if !t.on_break {
                t.done += 1;
            }
            t.on_break = !t.on_break;
            t.before = Duration::ZERO;
            if t.started.is_some() {
                t.started = Some(Instant::now());
            }
            (t.on_break, t.done)
        });
        self.StatusBar1().set_simple_text(&format!("Pomodoros done: {done}"));
        self.show_time();
        if notify {
            let tray = self.controls().TrayIcon1;
            self.with_taken_as::<TrayIcon, _>(tray, |app, t| {
                t.set_balloon_hint(if on_break { "Time for a break." } else { "Back to work." });
                t.show_balloon_hint(app);
            });
        }
    }
}
"#;

// ---- Chart Dashboard --------------------------------------------------------

/// The Charts package's `Chart` for a headless application that does not load packages: the template
/// only writes the form (the IDE loads the real class when the form opens), so a stand-in with the
/// properties the template sets is enough.
#[derive(Debug)]
struct ChartStandIn {
    ctl: ccl::controls::ControlBase,
    title: String,
    on_point_click: ccl::event::Event<()>,
}
impl Default for ChartStandIn {
    fn default() -> Self {
        ChartStandIn {
            ctl: ccl::controls::ControlBase::with_size(300, 200),
            title: String::new(),
            on_point_click: ccl::event::Event::new(),
        }
    }
}
ccl::impl_component!(ChartStandIn, class = "Chart", control = ctl);
impl ccl::component::Component for ChartStandIn {}
impl ccl::controls::Control for ChartStandIn {
    fn paint(&self, c: &mut dyn ccl::graphics::Canvas, info: &ccl::controls::PaintInfo) {
        c.fill_rect(info.client, info.color);
    }
}
ccl::published! {
    impl ChartStandIn {
        @base ctl;
        Title: Str { get(s) s.title.clone(); set(s, v) s.title = v; }
        OnPointClick: Event (on_point_click);
    }
}

fn chart_dashboard() -> std::io::Result<UnitFiles> {
    let (mut app, f) = form(
        "MainForm",
        "Sales Dashboard",
        960,
        600,
        &[("OnCreate", event("FormCreate"))],
    );
    let app = &mut app;
    let top = add(
        app,
        f,
        f,
        "Panel",
        "TopPanel",
        &[
            ("Align", ident("alTop")),
            ("Height", int(40)),
            ("BevelOuter", NONE()),
            ("Caption", text("")),
        ],
    );
    add(
        app,
        f,
        top,
        "Label",
        "KindLabel",
        &at(8, 12, 60, 17, &[("Caption", text("Chart:"))]),
    );
    add(
        app,
        f,
        top,
        "ComboBox",
        "KindBox",
        &at(
            60,
            8,
            140,
            23,
            &[
                ("Style", ident("csDropDownList")),
                ("Items", lines(&["Bars", "Lines", "Areas", "Points"])),
                ("ItemIndex", int(0)),
                ("OnSelect", event("KindBoxSelect")),
            ],
        ),
    );
    add(
        app,
        f,
        top,
        "Label",
        "TotalLabel",
        &at(220, 12, 600, 17, &[("Caption", text(""))]),
    );
    add(
        app,
        f,
        f,
        "StringGrid",
        "DataGrid",
        &[
            ("Align", ident("alLeft")),
            ("Width", int(330)),
            ("ColCount", int(4)),
            ("RowCount", int(13)),
            (
                "Options",
                Value::Set(
                    [
                        "goFixedVertLine",
                        "goFixedHorzLine",
                        "goVertLine",
                        "goHorzLine",
                        "goEditing",
                        "goTabs",
                    ]
                    .map(String::from)
                    .to_vec(),
                ),
            ),
            ("OnSetEditText", event("DataGridSetEditText")),
        ],
    );
    add(
        app,
        f,
        f,
        "Splitter",
        "Splitter1",
        &[("Align", ident("alLeft")), ("Left", int(330))],
    );
    let charts = add(
        app,
        f,
        f,
        "Panel",
        "ChartPanel",
        &[
            ("Align", ident("alClient")),
            ("BevelOuter", NONE()),
            ("Caption", text("")),
        ],
    );
    if app.classes.construct("Chart").is_none() {
        app.classes.register::<ChartStandIn>();
    }
    add(
        app,
        f,
        charts,
        "Chart",
        "PieChart",
        &[
            ("Align", ident("alBottom")),
            ("Height", int(240)),
            ("Title", text("Profit by quarter")),
        ],
    );
    add(
        app,
        f,
        charts,
        "Chart",
        "MainChart",
        &[
            ("Align", ident("alClient")),
            ("Title", text("Sales and costs")),
            ("OnPointClick", event("MainChartPointClick")),
        ],
    );
    unit(
        app,
        f,
        "",
        &[
            (
                "FormCreate",
                "let g = self.DataGrid();\nfor (c, head) in [\"Month\", \"Sales\", \"Costs\", \"Profit\"].into_iter().enumerate() {\n    g.set_cell(c, 0, head);\n    g.set_col_width(c, 76);\n}\nfor (r, (month, sales, costs)) in SAMPLE.iter().enumerate() {\n    g.set_cell(0, r + 1, *month);\n    g.set_cell(1, r + 1, &sales.to_string());\n    g.set_cell(2, r + 1, &costs.to_string());\n}\nlet data = grid_data(self.DataGrid());\nself.show_charts(&data);",
            ),
            (
                "KindBoxSelect",
                "let data = grid_data(self.DataGrid());\nself.show_charts(&data);",
            ),
            (
                "DataGridSetEditText",
                "// The grid stores the text after this event: here first.\nsender.set_cell(args.col, args.row, &args.value);\nlet data = grid_data(sender);\nself.show_charts(&data);",
            ),
            (
                "MainChartPointClick",
                "let (series, i) = (args.series, args.index);\nlet text = sender.series().get(series).and_then(|s| s.points().get(i).map(|p| format!(\"{}: {} {}\", s.title, p.label, p.y))).unwrap_or_default();\nself.TotalLabel().set_caption(text);",
            ),
        ],
        CHART_DASHBOARD_HELPERS,
    )
}

const CHART_DASHBOARD_HELPERS: &str = r#"
use ccl_charts::chart::SeriesKind;

const SAMPLE: [(&str, i32, i32); 12] = [
    ("Jan", 120, 80), ("Feb", 135, 90), ("Mar", 150, 95), ("Apr", 140, 100), ("May", 170, 110), ("Jun", 190, 120),
    ("Jul", 185, 125), ("Aug", 200, 130), ("Sep", 210, 128), ("Oct", 230, 140), ("Nov", 260, 150), ("Dec", 300, 170),
];

/// The rows of the grid (month, sales, costs), its profit column filled in.
fn grid_data(g: &mut StringGrid) -> Vec<(String, f64, f64)> {
    let data: Vec<(String, f64, f64)> = (1..g.row_count()).filter(|r| !g.cell(0, *r).trim().is_empty()).map(|r| (g.cell(0, r).trim().to_string(), g.cell(1, r).trim().parse().unwrap_or(0.0), g.cell(2, r).trim().parse().unwrap_or(0.0))).collect();
    for (r, (_, s, c)) in data.iter().enumerate() {
        g.set_cell(3, r + 1, &(s - c).to_string());
    }
    data
}

// Not handlers: the form's own methods.
impl MainForm {
    /// The charts and the totals of the grid's rows.
    fn show_charts(&mut self, data: &[(String, f64, f64)]) {
        let kind = match self.KindBox().item_index() {
            1 => SeriesKind::Line,
            2 => SeriesKind::Area,
            3 => SeriesKind::Point,
            _ => SeriesKind::Bar,
        };
        let chart = self.MainChart();
        chart.series_mut().clear();
        for (i, title) in ["Sales", "Costs"].into_iter().enumerate() {
            let s = chart.add_series(kind, title);
            if let Some(s) = chart.series_mut().get_mut(s) {
                for d in data {
                    s.add(if i == 0 { d.1 } else { d.2 }, &d.0);
                }
            }
        }
        let pie = self.PieChart();
        pie.series_mut().clear();
        let s = pie.add_series(SeriesKind::Pie, "Profit");
        if let Some(s) = pie.series_mut().get_mut(s) {
            for (q, months) in data.chunks(3).enumerate() {
                s.add(months.iter().map(|m| (m.1 - m.2).max(0.0)).sum(), &format!("Q{}", q + 1));
            }
        }
        let (sales, costs): (f64, f64) = data.iter().fold((0.0, 0.0), |a, d| (a.0 + d.1, a.1 + d.2));
        self.TotalLabel().set_caption(format!("Sales {sales}   Costs {costs}   Profit {}   (edit the grid: the charts follow)", sales - costs));
    }
}
"#;

// ---- Setup Wizard -----------------------------------------------------------

fn setup_wizard() -> std::io::Result<UnitFiles> {
    let (mut app, f) = form(
        "MainForm",
        "Setup Wizard",
        600,
        440,
        &[
            ("BorderStyle", ident("bsDialog")),
            ("OnCreate", event("FormCreate")),
        ],
    );
    let app = &mut app;
    let bottom = add(
        app,
        f,
        f,
        "Panel",
        "ButtonPanel",
        &[
            ("Align", ident("alBottom")),
            ("Height", int(48)),
            ("BevelOuter", NONE()),
            ("Caption", text("")),
        ],
    );
    add(
        app,
        f,
        f,
        "Bevel",
        "Bevel1",
        &[("Align", ident("alBottom")), ("Height", int(2))],
    );
    for (i, (name, caption, handler)) in [
        ("BackButton", "< &Back", "BackButtonClick"),
        ("NextButton", "&Next >", "NextButtonClick"),
        ("CancelButton", "Cancel", "CancelButtonClick"),
    ]
    .into_iter()
    .enumerate()
    {
        add(
            app,
            f,
            bottom,
            "Button",
            name,
            &at(
                300 + i as i64 * 94,
                11,
                88,
                28,
                &[("Caption", text(caption)), ("OnClick", event(handler))],
            ),
        );
    }
    let side = add(
        app,
        f,
        f,
        "Panel",
        "SidePanel",
        &[
            ("Align", ident("alLeft")),
            ("Width", int(150)),
            ("BevelOuter", NONE()),
            ("Color", ident("clNavy")),
            ("ParentColor", bool(false)),
            ("Caption", text("")),
        ],
    );
    add(
        app,
        f,
        side,
        "Label",
        "StepsLabel",
        &[
            ("Align", ident("alClient")),
            ("BorderSpacing.Around", int(14)),
            ("Caption", text("")),
            ("AutoSize", bool(false)),
            ("WordWrap", bool(true)),
            ("Font.Color", ident("clWhite")),
            ("Font.Size", int(10)),
        ],
    );
    let pages = add(
        app,
        f,
        f,
        "PageControl",
        "Pages",
        &[("Align", ident("alClient"))],
    );
    let page = |app: &mut App, name: &str, caption: &str| {
        add(
            app,
            f,
            pages,
            "TabSheet",
            name,
            &[("Caption", text(caption)), ("TabVisible", bool(false))],
        )
    };
    let p = page(app, "WelcomePage", "Welcome");
    add(
        app,
        f,
        p,
        "Label",
        "WelcomeTitle",
        &at(
            20,
            20,
            400,
            30,
            &[
                ("Caption", text("Welcome to the Setup Wizard")),
                ("Font.Size", int(14)),
            ],
        ),
    );
    add(
        app,
        f,
        p,
        "Label",
        "WelcomeText",
        &at(
            20,
            64,
            400,
            120,
            &[
                (
                    "Caption",
                    text(
                        "This wizard asks a few questions and then sets things up.\n\nClick Next to go on, or Cancel to stop.",
                    ),
                ),
                ("AutoSize", bool(false)),
                ("WordWrap", bool(true)),
            ],
        ),
    );
    let p = page(app, "LicensePage", "License");
    add(
        app,
        f,
        p,
        "Memo",
        "LicenseMemo",
        &at(
            20,
            16,
            400,
            220,
            &[
                ("ReadOnly", bool(true)),
                ("ScrollBars", ident("ssVertical")),
                (
                    "Lines",
                    lines(&[
                        "Permission is hereby granted, free of charge, to any person",
                        "obtaining a copy of this software, to deal in the software",
                        "without restriction.",
                        "",
                        "(Your license here.)",
                    ]),
                ),
            ],
        ),
    );
    add(
        app,
        f,
        p,
        "CheckBox",
        "AcceptCheck",
        &at(
            20,
            248,
            300,
            20,
            &[
                ("Caption", text("I &accept the license")),
                ("OnClick", event("AcceptCheckClick")),
            ],
        ),
    );
    let p = page(app, "OptionsPage", "Options");
    add(
        app,
        f,
        p,
        "RadioGroup",
        "SetupKind",
        &at(
            20,
            16,
            400,
            96,
            &[
                ("Caption", text("Kind of setup")),
                ("Items", lines(&["Typical", "Complete", "Custom"])),
                ("ItemIndex", int(0)),
            ],
        ),
    );
    add(
        app,
        f,
        p,
        "CheckGroup",
        "Components",
        &at(
            20,
            124,
            400,
            120,
            &[
                ("Caption", text("Components")),
                (
                    "Items",
                    lines(&[
                        "Program files",
                        "Documentation",
                        "Examples",
                        "Desktop shortcut",
                    ]),
                ),
            ],
        ),
    );
    let p = page(app, "FolderPage", "Folder");
    let folder_label = add(
        app,
        f,
        p,
        "Label",
        "FolderLabel",
        &at(
            20,
            20,
            300,
            17,
            &[("Caption", text("Install &into this folder:"))],
        ),
    );
    let folder = add(app, f, p, "Edit", "FolderEdit", &at(20, 42, 320, 23, &[]));
    focus(app, folder_label, folder);
    add(
        app,
        f,
        p,
        "Button",
        "BrowseButton",
        &at(
            348,
            41,
            80,
            25,
            &[
                ("Caption", text("B&rowse...")),
                ("OnClick", event("BrowseButtonClick")),
            ],
        ),
    );
    let p = page(app, "FinishPage", "Ready");
    add(
        app,
        f,
        p,
        "Label",
        "SummaryTitle",
        &at(
            20,
            16,
            400,
            24,
            &[("Caption", text("Ready to set up")), ("Font.Size", int(12))],
        ),
    );
    add(
        app,
        f,
        p,
        "Memo",
        "SummaryMemo",
        &at(20, 48, 400, 200, &[("ReadOnly", bool(true))]),
    );
    add(
        app,
        f,
        f,
        "SelectDirectoryDialog",
        "SelectDirectoryDialog1",
        &[],
    );
    unit(
        app,
        f,
        "",
        &[
            (
                "FormCreate",
                "let dir = std::env::var(\"LOCALAPPDATA\").or_else(|_| std::env::var(\"HOME\")).unwrap_or_default();\nself.FolderEdit().set_text(&format!(\"{dir}{}MyProgram\", std::path::MAIN_SEPARATOR));\nfor i in [0, 1] {\n    self.Components().set_checked(i, true);\n}\nself.go_to(0);",
            ),
            (
                "BackButtonClick",
                "let at = self.step();\nif at > 0 {\n    self.go_to(at - 1);\n}",
            ),
            (
                "NextButtonClick",
                "let at = self.step();\nif at == STEPS.len() - 1 {\n    let summary = self.summary();\n    self.show_message(&format!(\"Done. (This is where the work happens.)\\n\\n{summary}\"));\n    let form = self.controls().form;\n    self.close_form(form);\n} else {\n    self.go_to(at + 1);\n}",
            ),
            (
                "CancelButtonClick",
                "if self.message_dlg(\"Setup Wizard\", \"Stop the setup?\", MsgDlgType::Confirmation, MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No])) == ModalResult::Yes {\n    let form = self.controls().form;\n    self.close_form(form);\n}",
            ),
            (
                "AcceptCheckClick",
                "let on = sender.checked();\nself.NextButton().ctl.set_enabled(on);",
            ),
            (
                "BrowseButtonClick",
                "let d = self.controls().SelectDirectoryDialog1;\nif self.with_taken_as::<ccl::dialogs::SelectDirectoryDialog, _>(d, |app, x| x.execute(app)).unwrap_or(false) {\n    let dir = self.SelectDirectoryDialog1().file_name().to_string();\n    self.FolderEdit().set_text(&dir);\n}",
            ),
        ],
        SETUP_WIZARD_HELPERS,
    )
}

const SETUP_WIZARD_HELPERS: &str = r#"
const STEPS: [&str; 5] = ["Welcome", "License", "Options", "Folder", "Ready"];

// Not handlers: the form's own methods.
impl MainForm {
    fn step(&mut self) -> usize {
        let pages = self.controls().Pages;
        let app: &App = self;
        app.get::<PageControl>(pages).and_then(|p| p.active_page_index(app)).unwrap_or(0)
    }

    /// Shows step `i`: its page, the steps on the left, the buttons.
    fn go_to(&mut self, i: usize) {
        let pages = self.controls().Pages;
        self.with_taken_as::<PageControl, _>(pages, |app, p| p.select_page_index(app, i));
        let steps: String = STEPS.iter().enumerate().map(|(n, s)| format!("{} {s}\n\n", if n == i { ">" } else { " " })).collect();
        self.StepsLabel().set_caption(steps);
        self.BackButton().ctl.set_enabled(i > 0);
        let accepted = self.AcceptCheck().checked();
        self.NextButton().ctl.set_enabled(i != 1 || accepted);
        self.NextButton().ctl.set_caption(if i == STEPS.len() - 1 { "&Finish" } else { "&Next >" });
        if i == STEPS.len() - 1 {
            let summary = self.summary();
            self.SummaryMemo().set_text(&summary);
        }
    }

    fn summary(&mut self) -> String {
        let kind = {
            let g = self.SetupKind();
            g.items().get(usize::try_from(g.item_index()).unwrap_or(0)).unwrap_or_default().to_string()
        };
        let parts: Vec<String> = {
            let c = self.Components();
            (0..c.items().count()).filter(|i| c.checked(*i)).filter_map(|i| c.items().get(i).map(str::to_string)).collect()
        };
        let folder = self.FolderEdit().text().to_string();
        format!("Setup: {kind}\nComponents: {}\nFolder: {folder}", if parts.is_empty() { "none".into() } else { parts.join(", ") })
    }
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::var_os("CCL_WIZARD_DIR")
            .map_or_else(
                || std::env::temp_dir().join(format!("ccl-apps-{}", std::process::id())),
                PathBuf::from,
            )
            .join(name);
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// The assistant's and MCP's `new_project` finds each by its own name.
    #[test]
    fn every_project_template_has_its_own_key() {
        let keys: Vec<&str> = super::super::wizards::Wizard::all()
            .into_iter()
            .filter_map(|w| w.key())
            .collect();
        let mut unique = keys.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), keys.len(), "{keys:?}");
    }

    /// Every template's forms load as the designer loads them.
    #[test]
    fn every_application_template_makes_forms_that_load() {
        for t in AppTemplate::ALL {
            let dir = scratch(&format!("load-{}", t.key()));
            let rfm = create(t, &dir).unwrap();
            let text = std::fs::read_to_string(&rfm).unwrap();
            let mut app = App::headless();
            // (the Charts package is not loaded here)
            app.classes.register::<super::ChartStandIn>();
            let r = ccl::rfm::load(&mut app, &text).unwrap_or_else(|e| panic!("{t:?}: {e}"));
            assert!(
                r.warnings.iter().all(|w| w.contains("is not registered")),
                "{t:?}: {:?}",
                r.warnings
            );
            assert!(dir.join("src").join("main.rs").is_file(), "{t:?}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    // `apps_build` (cargo test of every application template) lives in
    // `final-forge`'s suite (tests/suite/rust_builds.rs): the Rust code
    // generation that writes the Cargo.toml is registered there, not here.
}
