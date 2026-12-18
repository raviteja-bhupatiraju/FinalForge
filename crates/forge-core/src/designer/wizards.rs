//! File > New > Other: Delphi's New Items wizards.  Each writes ordinary
//! files: forms (`.rfm`) built in a headless application and streamed, so
//! they load exactly as the designer's do, their units with the handlers
//! filled in, and the project file (`main.rs`) that lists them.
//!
//! * Application: a project with one form (File > New Items).
//! * MDI Application: a frame window with File and Window menus and a
//!   document child form, created from File > New.
//! * Form, Data Module, Frame (a user component): a new unit in the open
//!   project.
//! * Dynamic Package: a crate of components with its `.rpk`, ready for
//!   Component > Install Package (in this IDE or another's).

use std::path::{Path, PathBuf};

use super::codegen;
use super::project::{self, Unit};
use ccl::app::App;
use ccl::component::ComponentId;
use ccl::menus::MenuItem;
use ccl::reflect::Value;
use ccl::types::*;

/// What a wizard makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wizard {
    Application,
    /// The common Button and Event Demo: the Application plus Button1, Label1 and a click handler.
    ButtonDemo,
    MdiApplication,
    Form,
    /// A form that inherits a form of the open project.
    InheritedForm,
    DataModule,
    Frame,
    DynamicPackage,
    /// The sample TODO application.
    TodoSample,
    /// The Python Lab sample (Python4Rust's components at work).
    PythonLabSample,
    /// The Component Gallery sample: every CCL component on one form.
    GallerySample,
    /// The Polyglot sample: a Rust form with a Zig and a Nim library.
    PolyglotSample,
    /// A Rust project without forms (a console program, a library, ...).
    Template(super::templates::Template),
    /// A professional form (splash screen, About box, ...) for the open
    /// project, or a modern main window project ([`super::templates_pro`]).
    Pro(super::templates_pro::ProTemplate),
    /// A CCL application to start from (a text editor, a calculator, ...).
    App(super::apps::AppTemplate),
    /// A project template of another language ([`crate::lang::Language::templates`]).
    Lang(&'static crate::lang::ProjectTemplate),
    /// A language tour: a tutorial project of lessons ([`crate::lang::tours`]).
    Tour(&'static crate::lang::tours::TourDef),
}

impl Wizard {
    /// Every wizard, in the order New Items shows them.
    pub fn all() -> Vec<Wizard> {
        let mut all = vec![
            Wizard::Application,
            Wizard::ButtonDemo,
            Wizard::MdiApplication,
            Wizard::DynamicPackage,
        ];
        all.extend(super::apps::AppTemplate::ALL.map(Wizard::App));
        all.extend([
            Wizard::Form,
            Wizard::InheritedForm,
            Wizard::DataModule,
            Wizard::Frame,
            Wizard::TodoSample,
            Wizard::PythonLabSample,
            Wizard::GallerySample,
            Wizard::PolyglotSample,
        ]);
        all.extend(crate::lang::tours::TOURS.iter().map(Wizard::Tour));
        all.extend(super::templates_pro::ProTemplate::ALL.map(Wizard::Pro));
        all.extend(super::templates::Template::ALL.map(Wizard::Template));
        all.extend(
            crate::lang::all()
                .iter()
                .flat_map(|l| l.templates())
                .map(Wizard::Lang),
        );
        all
    }

    /// Its name for the assistant's and MCP's `new_project` tool (`None`:
    /// it adds to the open project).
    pub fn key(self) -> Option<&'static str> {
        Some(match self {
            Wizard::Application => "application",
            Wizard::ButtonDemo => "button_demo",
            Wizard::MdiApplication => "mdi_application",
            Wizard::DynamicPackage => "component_package",
            Wizard::TodoSample => "todo_sample",
            Wizard::PythonLabSample => "python_lab_sample",
            Wizard::GallerySample => "gallery_sample",
            Wizard::PolyglotSample => "polyglot_sample",
            Wizard::Template(t) => t.key(),
            Wizard::Pro(t) => return t.key(),
            Wizard::App(a) => a.key(),
            Wizard::Lang(t) => t.key,
            Wizard::Tour(t) => t.key,
            Wizard::Form | Wizard::InheritedForm | Wizard::DataModule | Wizard::Frame => {
                return None;
            }
        })
    }

    pub fn title(self) -> &'static str {
        match self {
            Wizard::Application => "Application",
            Wizard::ButtonDemo => "Button and Event Demo",
            Wizard::MdiApplication => "MDI Application",
            Wizard::Form => "Form",
            Wizard::InheritedForm => "Inherited Form",
            Wizard::DataModule => "Data Module",
            Wizard::Frame => "Frame (User Component)",
            Wizard::DynamicPackage => "Dynamic Package",
            Wizard::TodoSample => "Sample: To Do App",
            Wizard::PythonLabSample => "Sample: Python Lab",
            Wizard::GallerySample => "Sample: Component Gallery",
            Wizard::PolyglotSample => "Sample: Polyglot (Rust + Zig + Nim)",
            Wizard::Template(t) => t.title(),
            Wizard::Pro(t) => t.title(),
            Wizard::App(a) => a.title(),
            Wizard::Lang(t) => t.title,
            Wizard::Tour(t) => t.title,
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Wizard::Application => {
                "An empty main form (Form1, 480 x 360, centered) with its paired unit and the program that shows it. F9 builds and runs it."
            }
            Wizard::ButtonDemo => {
                "The empty form plus Button1 (Click me) and Label1 (Ready); the OnClick handler is already written in unit1.rs and counts the clicks in the label (Clicked 1 time), so F9 shows event handling working at once."
            }
            Wizard::MdiApplication => {
                "A new project: a frame window whose documents are child windows inside it, with File (New, Close, Exit) and Window (Cascade, Tile, Arrange Icons) menus."
            }
            Wizard::Form => "A new form in the open project, created when the program starts.",
            Wizard::InheritedForm => {
                "A new form in the open project that inherits one of its forms (visual form inheritance): it has the ancestor's components and handlers and saves only what it changes, so changes to the ancestor show in it. Its inherited components cannot be deleted or renamed; their properties can be overridden, and Revert to Inherited undoes that."
            }
            Wizard::DataModule => {
                "A new data module in the open project: a container for datasets, data sources and other non-visual components that forms share."
            }
            Wizard::Frame => {
                "A new user component in the open project: design it like a form, choose the properties and events it exposes (Exposed), and place it on your forms from the Project page of the palette."
            }
            Wizard::DynamicPackage => {
                "A new package of components (a crate with its .rpk): Component > Install Package puts them on the palette of this or anyone's Final Forge, without building the IDE again."
            }
            Wizard::TodoSample => {
                "A copy of the sample To Do application: a check list of tasks kept in a file, menus, a status bar and a tray icon with its own menu."
            }
            Wizard::PythonLabSample => {
                "A Python console in a form, and a tour of Python4Rust: the engine, its output in a memo, a module with functions written in Rust, a variable shared with a slider, the form wrapped for Python (properties, handlers, new controls), input() and tracebacks. Needs a Python 3.10 or newer on the machine."
            }
            Wizard::GallerySample => {
                "Every CCL component on one form, a page for each palette page, each doing what it does: editors, lists, panels that lay out, date pickers, a rich editor, charts, a web view, every dialog, printing and print preview, timers, a tray icon, validators, storage, and a data grid on a CSV file."
            }
            Wizard::PolyglotSample => {
                "Three native languages in one program: a Rust form whose picture Zig filters (pixels lent in place, a progress callback into Rust) and whose text Nim analyzes and renders as HTML (a C struct filled, words called back, a string given back to be freed, exceptions as errors). build.rs builds the Zig and Nim static libraries when their compilers are here; without them the program uses Rust fallbacks, so it builds with Rust alone."
            }
            Wizard::Template(t) => t.description(),
            Wizard::Pro(t) => t.description(),
            Wizard::App(a) => a.description(),
            Wizard::Lang(t) => t.description,
            Wizard::Tour(t) => t.description,
        }
    }

    /// The pages of the New Items dialog.
    pub const PAGES: [&'static str; 4] = ["Applications", "Templates", "Samples", "Files"];

    /// Its page of the New Items dialog (an index of [`PAGES`](Self::PAGES)):
    /// CCL applications, Rust project templates, sample applications, or a
    /// unit of the open project.
    pub fn page(self) -> usize {
        match self {
            Wizard::Application
            | Wizard::ButtonDemo
            | Wizard::MdiApplication
            | Wizard::DynamicPackage
            | Wizard::App(_) => 0,
            // Another language's application with a form, beside CCL's.
            Wizard::Lang(t) if t.form => 0,
            // A language's samples (a key with `_sample_`) are on the Samples page.
            Wizard::Lang(t) if t.key.contains("_sample_") => 2,
            Wizard::Template(_) | Wizard::Lang(_) | Wizard::Pro(_) => 1,
            Wizard::TodoSample
            | Wizard::PythonLabSample
            | Wizard::GallerySample
            | Wizard::PolyglotSample
            | Wizard::Tour(_) => 2,
            Wizard::Form | Wizard::InheritedForm | Wizard::DataModule | Wizard::Frame => 3,
        }
    }

    /// Whether it makes a new project (in a folder of its own).
    pub fn makes_project(self) -> bool {
        match self {
            Wizard::Pro(t) => t.makes_project(),
            _ => matches!(
                self,
                Wizard::Application
                    | Wizard::ButtonDemo
                    | Wizard::MdiApplication
                    | Wizard::DynamicPackage
                    | Wizard::TodoSample
                    | Wizard::PythonLabSample
                    | Wizard::GallerySample
                    | Wizard::PolyglotSample
                    | Wizard::Template(_)
                    | Wizard::App(_)
                    | Wizard::Lang(_)
                    | Wizard::Tour(_)
            ),
        }
    }

    /// The glyph of the item in the New Items dialog.
    pub fn glyph_class(self) -> &'static str {
        match self {
            Wizard::Application
            | Wizard::ButtonDemo
            | Wizard::Form
            | Wizard::InheritedForm
            | Wizard::MdiApplication
            | Wizard::TodoSample
            | Wizard::PythonLabSample
            | Wizard::GallerySample
            | Wizard::PolyglotSample
            | Wizard::App(_) => "Form",
            Wizard::Lang(t) if t.form => "Form",
            Wizard::Pro(_) => "Form",
            Wizard::DataModule => "DataModule",
            Wizard::Frame => "Frame",
            Wizard::DynamicPackage | Wizard::Template(_) | Wizard::Lang(_) | Wizard::Tour(_) => {
                "Package"
            }
        }
    }
}

/// A unit written by a wizard.
pub struct UnitFiles {
    pub module: String,
    pub form: String,
    pub rfm_name: String,
    pub rfm: String,
    pub code: String,
    pub auto_create: bool,
}

fn set(app: &mut App, id: ComponentId, prop: &str, v: Value) {
    if let Some(c) = app.get_dyn_mut(id) {
        let _ = c.set_path(prop, v);
    }
}

fn named<T: ccl::component::Component + Default>(
    app: &mut App,
    owner: ComponentId,
    name: &str,
) -> ccl::component::Handle<T> {
    app.create_named::<T>(Some(owner), name)
}

fn menu_item(
    app: &mut App,
    root: ComponentId,
    parent: ComponentId,
    name: &str,
    caption: &str,
    shortcut: &str,
    handler: &str,
) -> ComponentId {
    let item = app.create_menu_item(Some(root), parent, caption);
    if let Some(m) = app.get_mut::<MenuItem>(item) {
        m.base.set_name(name);
        if let Some(s) = ShortCut::parse(shortcut) {
            m.set_shortcut(s);
        }
    }
    if !handler.is_empty() {
        set(app, item.id(), "OnClick", event(handler));
    }
    item.id()
}

/// The unit of the form `root` (built in `app`): its `.rfm`, and its code
/// with a method per handler the form uses, `bodies` filling those it
/// names.  `imports` go after the prelude's `use`.
pub fn unit_files(
    app: &App,
    root: ComponentId,
    module: &str,
    imports: &str,
    bodies: &[(&str, &str)],
    auto_create: bool,
) -> std::io::Result<UnitFiles> {
    let form = app
        .get_dyn(root)
        .map(|c| c.name().to_string())
        .unwrap_or_default();
    let rfm_name = format!("{module}.rfm");
    let rfm = ccl::rfm::write(app, root);
    // The unit is written as the designer would, in a scratch folder.
    static SCRATCH: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = SCRATCH.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "final-forge-wizard-{}-{n}-{module}",
        std::process::id()
    ));
    let path = dir.join(format!("{module}.rs"));
    let written = (|| {
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join(&rfm_name), &rfm)?;
        std::fs::write(&path, codegen::new_file(&form, &rfm_name))?;
        codegen::sync_form_struct(&path, &form, &super::form_fields(app, root))?;
        codegen::sync_handlers(&path, &form, &super::form_handlers(app, root))?;
        std::fs::read_to_string(&path)
    })();
    // Removed whether or not that worked.
    let _ = std::fs::remove_dir_all(&dir);
    let mut code = written?;
    if !imports.is_empty() {
        code = code.replacen(
            "use ccl::prelude::*;\n",
            &format!("use ccl::prelude::*;\n{imports}"),
            1,
        );
    }
    for (method, body) in bodies {
        code = fill_handler(&code, &codegen::handler_fn_name(method), body);
    }
    Ok(UnitFiles {
        module: module.to_string(),
        form: codegen::form_struct_for(&form),
        rfm_name,
        rfm,
        code,
        auto_create,
    })
}

/// `code` with the empty body of method `function` replaced by `body`
/// (lines, indented as a method's).
pub(crate) fn fill_handler(code: &str, function: &str, body: &str) -> String {
    let Some(at) = code.find(&format!("    fn {function}(")) else {
        return code.to_string();
    };
    let Some(open) = code[at..].find("{\n").map(|i| at + i + 2) else {
        return code.to_string();
    };
    let Some(close) = code[open..].find("    }\n").map(|i| open + i) else {
        return code.to_string();
    };
    let lines: String = body
        .lines()
        .map(|l| {
            if l.is_empty() {
                "\n".to_string()
            } else {
                format!("        {l}\n")
            }
        })
        .collect();
    format!("{}{lines}{}", &code[..open], &code[close..])
}

/// Writes a project in `dir`: `Cargo.toml` (CCL with the features the
/// forms need), its units, and `main.rs` listing them.  Returns the first
/// unit's form file.
pub fn write_project(dir: &Path, units: &[UnitFiles]) -> std::io::Result<PathBuf> {
    let src = dir.join("src");
    std::fs::create_dir_all(&src)?;
    let mut features: Vec<&'static str> = units
        .iter()
        .flat_map(|u| codegen::features_for_form(&u.rfm))
        .collect();
    features.sort();
    features.dedup();
    let manifest = codegen::cargo_toml(&codegen::package_name(dir));
    let manifest = codegen::lean_ccl_dependency(&manifest, &features).unwrap_or(manifest);
    let manifest = codegen::with_unix_gtk(&manifest).unwrap_or(manifest);
    std::fs::write(dir.join("Cargo.toml"), manifest)?;
    codegen::seed_cargo_lock(dir);
    for u in units {
        std::fs::write(src.join(&u.rfm_name), &u.rfm)?;
        std::fs::write(src.join(format!("{}.rs", u.module)), &u.code)?;
    }
    let list: Vec<Unit> = units
        .iter()
        .map(|u| Unit::new(&u.module, &u.form, u.auto_create))
        .collect();
    let main = project::main_rs(&list);
    let main = codegen::with_feature_registrations(&main, &features).unwrap_or(main);
    let mut icons: Vec<&'static str> = units
        .iter()
        .flat_map(|u| codegen::icons_for_form(&u.rfm))
        .collect();
    icons.sort_unstable();
    icons.dedup();
    let main = codegen::with_icon_registrations(&main, &icons).unwrap_or(main);
    std::fs::write(src.join("main.rs"), main)?;
    Ok(src.join(&units[0].rfm_name))
}

/// The README every common Rust application gets, and the `.gitignore`.
pub fn write_app_notes(dir: &Path, demo: bool) -> std::io::Result<()> {
    let name = codegen::package_name(dir);
    let what = if demo {
        "a Button and Event Demo: `Button1` and `Label1` on `Form1`; the click handler in `src/unit1.rs` counts the clicks."
    } else {
        "an empty main form, `Form1`."
    };
    if !dir.join("README.md").exists() {
        std::fs::write(
            dir.join("README.md"),
            format!(
                "# {name}\n\nAn CCL application made with Final Forge: {what}\n\n- `src/unit1.rfm` is the form (open it in the designer); `src/unit1.rs` holds its event handlers; `src/main.rs` is the program.\n- F9 builds and runs it (`cargo run`).\n"
            ),
        )?;
    }
    if !dir.join(".gitignore").exists() {
        std::fs::write(dir.join(".gitignore"), "/target\n")?;
    }
    Ok(())
}

/// File > New Items > Application in `dir`: the empty main form `Form1`; returns the form's path.
pub fn application(dir: &Path) -> std::io::Result<PathBuf> {
    let rfm = codegen::create_project(dir, "Form1")?;
    std::fs::write(&rfm, crate::lang::NEW_FORM_RFM)?;
    add_on_create(&rfm, "sender.set_caption(\"Form1 - set by OnCreate\");")?;
    write_app_notes(dir, false)?;
    Ok(rfm)
}

/// Gives the form an `OnCreate` handler (`form1_create`, bound in the `.rfm` and the unit) whose body is `setter` under a
/// comment: a first, obvious example of how a property is set in this language (the other languages' templates have it too).
fn add_on_create(rfm: &Path, setter: &str) -> std::io::Result<()> {
    let text = std::fs::read_to_string(rfm)?;
    if !text.contains("OnCreate") {
        let at = text
            .find("  Caption = 'Form1'\n")
            .map(|i| i + "  Caption = 'Form1'\n".len())
            .unwrap_or(0);
        let mut t = text.clone();
        t.insert_str(at, "  OnCreate = Form1Create\n");
        std::fs::write(rfm, t)?;
    }
    let units = crate::lang::default_units();
    let unit = units.unit_path(rfm);
    units.add_handler(&unit, "Form1", "Form1Create", "OnCreate", "()", "Form")?;
    let body = format!(
        "// OnCreate runs once, when the form is created.  In Rust a property is set with its setter:\n// set_<property>(value), here the caption.\n{setter}"
    );
    let unit_text = std::fs::read_to_string(&unit)?;
    std::fs::write(
        &unit,
        crate::lang::common::fill_rust_method(&unit_text, "form1_create", &body),
    )
}

/// File > New Items > Button and Event Demo in `dir`: the Application's project with `Button1` and `Label1` on the
/// form and the click handler written; returns the form's path.
pub fn button_demo(dir: &Path) -> std::io::Result<PathBuf> {
    let rfm = crate::lang::common::button_demo(
        crate::lang::default_units(),
        dir,
        crate::lang::default_language()
            .button_demo_fill()
            .unwrap_or(|t| t.to_string()),
    )?;
    add_on_create(&rfm, "self.label1().set_caption(\"Set by OnCreate\");")?;
    write_app_notes(dir, true)?;
    Ok(rfm)
}

/// File > New > MDI Application in `dir`.
pub fn mdi_application(dir: &Path) -> std::io::Result<PathBuf> {
    let mut app = App::headless();
    // The frame window.
    let main = app.create_form::<ccl::forms::Form>().id();
    {
        let f = app.get_mut::<ccl::forms::Form>(main).unwrap();
        f.form.ctl.base.set_name("MainForm");
        f.form.set_caption("MDI Application");
        f.form.ctl.set_bounds(200, 120, 800, 560);
        f.form.set_form_style(FormStyle::MDIForm);
        f.form.set_position(Position::ScreenCenter);
    }
    let menu = named::<ccl::menus::MainMenu>(&mut app, main, "MainMenu1").id();
    let file = menu_item(&mut app, main, menu, "FileMenu", "&File", "", "");
    menu_item(
        &mut app,
        main,
        file,
        "FileNewItem",
        "&New",
        "Ctrl+N",
        "FileNewClick",
    );
    menu_item(
        &mut app,
        main,
        file,
        "FileCloseItem",
        "&Close",
        "Ctrl+F4",
        "FileCloseClick",
    );
    menu_item(&mut app, main, file, "FileSeparator", "-", "", "");
    menu_item(
        &mut app,
        main,
        file,
        "FileExitItem",
        "E&xit",
        "",
        "FileExitClick",
    );
    let window = menu_item(&mut app, main, menu, "WindowMenu", "&Window", "", "");
    menu_item(
        &mut app,
        main,
        window,
        "WindowCascadeItem",
        "&Cascade",
        "",
        "WindowCascadeClick",
    );
    menu_item(
        &mut app,
        main,
        window,
        "WindowTileItem",
        "&Tile",
        "",
        "WindowTileClick",
    );
    menu_item(
        &mut app,
        main,
        window,
        "WindowArrangeItem",
        "&Arrange Icons",
        "",
        "WindowArrangeClick",
    );
    let help = menu_item(&mut app, main, menu, "HelpMenu", "&Help", "", "");
    menu_item(
        &mut app,
        main,
        help,
        "HelpAboutItem",
        "&About...",
        "",
        "HelpAboutClick",
    );
    let status = app.create_control::<ccl::comctrls::StatusBar>(Some(main), main);
    {
        let s = app.get_mut::<ccl::comctrls::StatusBar>(status).unwrap();
        s.ctl.base.set_name("StatusBar1");
        s.set_simple_panel(true);
        s.set_simple_text("File > New opens a document.");
    }
    if let Some(f) = app.get_mut::<ccl::forms::Form>(main) {
        f.form.set_menu(Some(menu));
        f.form.set_window_menu(Some(window));
    }
    let frame_unit = unit_files(
        &app,
        main,
        "main_form",
        "use ccl::mdi::TileMode;\n\nuse crate::child_form::ChildForm;\n",
        &[
            (
                "FileNewClick",
                "// A new document window: an instance of ChildForm.\nlet Some(child) = ChildForm::create(self) else { return };\nlet n = self.mdi_children(self.controls().form).len() + 1;\nif let Some(f) = self.form_mut(child) {\n    f.set_caption(format!(\"Document {n}\"));\n}\nself.show_form(child);",
            ),
            (
                "FileCloseClick",
                "let form = self.controls().form;\nif let Some(child) = self.active_mdi_child(form) {\n    self.close_form(child);\n}",
            ),
            (
                "FileExitClick",
                "let form = self.controls().form;\nself.close_form(form);",
            ),
            (
                "WindowCascadeClick",
                "let form = self.controls().form;\nself.cascade(form);",
            ),
            (
                "WindowTileClick",
                "let form = self.controls().form;\nself.tile(form, TileMode::Horizontal);",
            ),
            (
                "WindowArrangeClick",
                "let form = self.controls().form;\nself.arrange_icons(form);",
            ),
            (
                "HelpAboutClick",
                "self.show_message(\"MDI Application\\n\\nMade with Final Forge.\");",
            ),
        ],
        true,
    )?;
    // The document window.
    let mut app = App::headless();
    let child = app.create_form::<ccl::forms::Form>().id();
    {
        let f = app.get_mut::<ccl::forms::Form>(child).unwrap();
        f.form.ctl.base.set_name("ChildForm");
        f.form.set_caption("Document");
        f.form.ctl.set_bounds(0, 0, 420, 280);
        f.form.set_form_style(FormStyle::MDIChild);
    }
    let memo = app.create_control::<ccl::stdctrls::Memo>(Some(child), child);
    {
        let m = app.get_mut::<ccl::stdctrls::Memo>(memo).unwrap();
        m.ctl.base.set_name("Memo1");
        m.set_align(Align::Client);
        m.set_scroll_bars(ccl::stdctrls::ScrollStyle::Both);
        m.lines_mut().set_from_vec(Vec::new());
    }
    // Not created at start-up: File > New creates one per document.
    let child_unit = unit_files(&app, child, "child_form", "", &[], false)?;
    write_project(dir, &[frame_unit, child_unit])
}

fn control<T: ccl::controls::Control + Default>(
    app: &mut App,
    root: ComponentId,
    parent: ComponentId,
    name: &str,
    props: &[(&str, Value)],
) -> ComponentId {
    let id = app.create_control::<T>(Some(root), parent).id();
    if let Some(c) = app.get_dyn_mut(id) {
        c.base_mut().set_name(name);
    }
    for (p, v) in props {
        set(app, id, p, v.clone());
    }
    id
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

/// The sample TODO application (`samples/todo`; File > New > Other >
/// Sample): tasks with check boxes, kept in a file; File, Tasks and Help
/// menus; a status bar counting what is left; and a tray icon with its
/// own menu.
/// The Python Lab sample (`samples/python_lab` beside CCL), copied into
/// `dir` with its dependencies pointing at this CCL and Python4Rust: the
/// path of its form.
pub fn python_lab_sample(dir: &Path) -> std::io::Result<PathBuf> {
    let ccl = codegen::ccl_path();
    let from = Path::new(&ccl)
        .join("samples")
        .join("python_lab")
        .join("src");
    let src = dir.join("src");
    std::fs::create_dir_all(&src)?;
    for f in ["main.rs", "main_form.rs", "main_form.rfm"] {
        std::fs::copy(from.join(f), src.join(f))?;
    }
    let name = codegen::package_name(dir);
    let python = Path::new(&ccl)
        .join("packages")
        .join("python")
        .display()
        .to_string()
        .replace('\\', "/");
    let ccl_dir = codegen::ccl_crate_dir(&ccl).replace('\\', "/");
    let manifest = format!(
        "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\nccl = {{ path = \"{ccl_dir}\", default-features = false }}\npython4rust = {{ path = \"{python}\" }}\n\n[workspace]\n"
    );
    // Linux and macOS build the window with GTK, as the other projects do.
    let manifest = codegen::with_unix_gtk(&manifest).unwrap_or(manifest);
    std::fs::write(dir.join("Cargo.toml"), manifest)?;
    std::fs::write(dir.join(".gitignore"), "/target\n")?;
    Ok(src.join("main_form.rfm"))
}

/// The Polyglot sample (`samples/polyglot/showcase` beside CCL), copied
/// into `dir` with its CCL dependency pointing at this CCL: the path of
/// its form.
pub fn polyglot_sample(dir: &Path) -> std::io::Result<PathBuf> {
    let ccl = codegen::ccl_path();
    let from = Path::new(&ccl)
        .join("samples")
        .join("polyglot")
        .join("showcase");
    for f in [
        "build.rs",
        "README.md",
        "src/main.rs",
        "src/main_form.rs",
        "src/main_form.rfm",
        "src/native.rs",
        "zig/filters.zig",
        "nim/textstats.nim",
    ] {
        let to = dir.join(f);
        std::fs::create_dir_all(to.parent().unwrap_or(dir))?;
        std::fs::copy(from.join(f), to)?;
    }
    let manifest = std::fs::read_to_string(from.join("Cargo.toml"))?;
    let manifest = manifest
        .replace(
            "name = \"polyglot-showcase\"",
            &format!("name = \"{}\"", codegen::package_name(dir)),
        )
        .replace(
            "path = \"../../../crates/ccl\"",
            &format!(
                "path = \"{}\"",
                codegen::ccl_crate_dir(&ccl).replace('\\', "/")
            ),
        );
    std::fs::write(dir.join("Cargo.toml"), manifest)?;
    std::fs::write(dir.join(".gitignore"), "/target\n")?;
    Ok(dir.join("src").join("main_form.rfm"))
}

pub fn todo_sample(dir: &Path) -> std::io::Result<PathBuf> {
    let mut app = App::headless();
    let main = app.create_form::<ccl::forms::Form>().id();
    {
        let f = app.get_mut::<ccl::forms::Form>(main).unwrap();
        f.form.ctl.base.set_name("MainForm");
        f.form.set_caption("To Do");
        f.form.ctl.set_bounds(240, 140, 440, 480);
        f.form.set_position(Position::ScreenCenter);
    }
    set(&mut app, main, "OnCreate", event("FormCreate"));
    set(&mut app, main, "OnClose", event("FormClose"));
    let menu = named::<ccl::menus::MainMenu>(&mut app, main, "MainMenu1").id();
    let file = menu_item(&mut app, main, menu, "FileMenu", "&File", "", "");
    menu_item(
        &mut app,
        main,
        file,
        "ExitItem",
        "E&xit",
        "",
        "ExitItemClick",
    );
    let tasks = menu_item(&mut app, main, menu, "TasksMenu", "&Tasks", "", "");
    menu_item(
        &mut app,
        main,
        tasks,
        "DeleteItem",
        "&Delete",
        "Ctrl+D",
        "DeleteClick",
    );
    menu_item(
        &mut app,
        main,
        tasks,
        "ClearDoneItem",
        "&Clear Completed",
        "",
        "ClearDoneClick",
    );
    let help = menu_item(&mut app, main, menu, "HelpMenu", "&Help", "", "");
    menu_item(
        &mut app,
        main,
        help,
        "AboutItem",
        "&About...",
        "",
        "AboutItemClick",
    );
    if let Some(f) = app.get_mut::<ccl::forms::Form>(main) {
        f.form.set_menu(Some(menu));
    }
    let none = || ident("bvNone");
    let top = control::<ccl::extctrls::Panel>(
        &mut app,
        main,
        main,
        "TopPanel",
        &[
            ("Align", ident("alTop")),
            ("Height", Value::Int(40)),
            ("BevelOuter", none()),
            ("Caption", text("")),
        ],
    );
    control::<ccl::stdctrls::Edit>(
        &mut app,
        main,
        top,
        "TaskEdit",
        &[
            ("Left", Value::Int(8)),
            ("Top", Value::Int(8)),
            ("Width", Value::Int(320)),
            (
                "Anchors",
                Value::Set(vec!["akLeft".into(), "akTop".into(), "akRight".into()]),
            ),
            ("TextHint", text("What needs doing?")),
        ],
    );
    control::<ccl::stdctrls::Button>(
        &mut app,
        main,
        top,
        "AddButton",
        &[
            ("Left", Value::Int(336)),
            ("Top", Value::Int(7)),
            ("Width", Value::Int(88)),
            (
                "Anchors",
                Value::Set(vec!["akTop".into(), "akRight".into()]),
            ),
            ("Caption", text("&Add")),
            ("Default", Value::Bool(true)),
            ("OnClick", event("AddButtonClick")),
        ],
    );
    // The status bar first: bottom-aligned controls stack upwards.
    control::<ccl::comctrls::StatusBar>(
        &mut app,
        main,
        main,
        "StatusBar1",
        &[("SimplePanel", Value::Bool(true))],
    );
    let bottom = control::<ccl::extctrls::Panel>(
        &mut app,
        main,
        main,
        "BottomPanel",
        &[
            ("Align", ident("alBottom")),
            ("Height", Value::Int(40)),
            ("BevelOuter", none()),
            ("Caption", text("")),
        ],
    );
    control::<ccl::stdctrls::Button>(
        &mut app,
        main,
        bottom,
        "DeleteButton",
        &[
            ("Left", Value::Int(8)),
            ("Top", Value::Int(7)),
            ("Width", Value::Int(88)),
            ("Caption", text("&Delete")),
            ("OnClick", event("DeleteClick")),
        ],
    );
    control::<ccl::stdctrls::Button>(
        &mut app,
        main,
        bottom,
        "ClearDoneButton",
        &[
            ("Left", Value::Int(104)),
            ("Top", Value::Int(7)),
            ("Width", Value::Int(128)),
            ("Caption", text("&Clear Completed")),
            ("OnClick", event("ClearDoneClick")),
        ],
    );
    control::<ccl::checklst::CheckListBox>(
        &mut app,
        main,
        main,
        "TaskList",
        &[
            ("Align", ident("alClient")),
            ("OnClickCheck", event("TaskListClickCheck")),
        ],
    );
    let tray_menu = named::<ccl::menus::PopupMenu>(&mut app, main, "TrayMenu").id();
    menu_item(
        &mut app,
        main,
        tray_menu,
        "ShowItem",
        "&Show",
        "",
        "ShowItemClick",
    );
    menu_item(&mut app, main, tray_menu, "TraySeparator", "-", "", "");
    menu_item(
        &mut app,
        main,
        tray_menu,
        "QuitItem",
        "&Quit",
        "",
        "ExitItemClick",
    );
    let tray = named::<ccl::trayicon::TrayIcon>(&mut app, main, "TrayIcon1").id();
    set(&mut app, tray, "Hint", text("To Do"));
    set(&mut app, tray, "Visible", Value::Bool(true));
    set(&mut app, tray, "PopupMenu", Value::Ref(Some(tray_menu)));
    set(&mut app, tray, "OnDblClick", event("ShowItemClick"));
    super::place_non_visual(&mut app, main);
    let mut unit = unit_files(
        &app,
        main,
        "main_form",
        "",
        &[
            (
                "FormCreate",
                "for (done, task) in load_tasks() {\n    let list = self.TaskList();\n    let i = list.add(task);\n    list.set_checked(i, done);\n}\nself.tasks_changed(false);",
            ),
            ("FormClose", "self.tasks_changed(true);"),
            (
                "AddButtonClick",
                "let task = self.TaskEdit().text().trim().to_string();\nif task.is_empty() {\n    return;\n}\nlet list = self.TaskList();\nlet i = list.add(task);\nlist.set_item_index(i as i32);\nself.TaskEdit().set_text(\"\");\nlet edit = self.controls().TaskEdit;\nself.set_focus(edit.id());\nself.tasks_changed(true);",
            ),
            (
                "DeleteClick",
                "let list = self.TaskList();\nif let Ok(i) = usize::try_from(list.item_index()) {\n    list.delete(i);\n    list.set_item_index(i.min(list.items().count().saturating_sub(1)) as i32);\n}\nself.tasks_changed(true);",
            ),
            (
                "ClearDoneClick",
                "let list = self.TaskList();\nfor i in list.checked_indexes().into_iter().rev() {\n    list.delete(i);\n}\nself.tasks_changed(true);",
            ),
            // The list is the sender here (taken out while its event runs).
            (
                "TaskListClickCheck",
                "let tasks = tasks_of(sender);\nself.show_tasks(&tasks, true);",
            ),
            (
                "ShowItemClick",
                "let form = self.controls().form;\nself.show_form(form);",
            ),
            (
                "ExitItemClick",
                "let form = self.controls().form;\nself.close_form(form);",
            ),
            (
                "AboutItemClick",
                "self.show_message(\"To Do\\n\\nA sample of Final Forge: a check list kept in a file, a menu, a status bar and a tray icon.\");",
            ),
        ],
        true,
    )?;
    unit.code.push_str(TODO_HELPERS);
    write_project(dir, &[unit])
}

/// The TODO sample's own code: where the tasks are kept, and what follows
/// a change.
const TODO_HELPERS: &str = r#"
/// The tasks file: `todo.txt` in the user's data folder.
fn tasks_file() -> std::path::PathBuf {
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("XDG_DATA_HOME"))
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local").join("share"));
    base.join("ccl-todo").join("todo.txt")
}

/// The saved tasks: `[x] done` and `[ ] to do`, one per line.
fn load_tasks() -> Vec<(bool, String)> {
    let text = std::fs::read_to_string(tasks_file()).unwrap_or_default();
    text.lines()
        .filter_map(|l| match l.split_at_checked(4) {
            Some(("[x] ", t)) => Some((true, t.to_string())),
            Some(("[ ] ", t)) => Some((false, t.to_string())),
            _ => (!l.trim().is_empty()).then(|| (false, l.trim().to_string())),
        })
        .collect()
}

/// The tasks of the list: done or not, and the text.
fn tasks_of(list: &ccl::checklst::CheckListBox) -> Vec<(bool, String)> {
    list.items().to_vec().into_iter().enumerate().map(|(i, t)| (list.checked(i), t)).collect()
}

// Not handlers (no `#[ccl::handlers]`): the form's own methods.
impl MainForm {
    /// The list changed: counts what is left and saves it.
    fn tasks_changed(&mut self, save: bool) {
        let tasks = tasks_of(self.TaskList());
        self.show_tasks(&tasks, save);
    }

    /// Shows what is left (status bar, tray hint) and saves `tasks`.
    fn show_tasks(&mut self, tasks: &[(bool, String)], save: bool) {
        let left = tasks.iter().filter(|(done, _)| !done).count();
        let status = match (tasks.len(), left) {
            (0, _) => "Nothing to do. Type a task and press Enter.".to_string(),
            (n, 0) => format!("All {n} done."),
            (n, l) => format!("{l} of {n} left."),
        };
        self.StatusBar1().set_simple_text(&status);
        self.TrayIcon1().set_hint(format!("To Do: {status}"));
        if save {
            let text: String = tasks.iter().map(|(done, t)| format!("[{}] {t}\n", if *done { 'x' } else { ' ' })).collect();
            let file = tasks_file();
            let saved = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| std::fs::write(&file, text));
            if let Err(e) = saved {
                self.StatusBar1().set_simple_text(&format!("Could not save {}: {e}", file.display()));
            }
        }
    }
}
"#;

/// The next free unit of `kind` in the folder `src`: `(module, name)`
/// (`unit2`, `Form2`; `datamodule1`, `DataModule1`; `frame1`, `Frame1`).
pub fn next_unit_name(src: &Path, kind: Wizard) -> (String, String) {
    let (module, name) = match kind {
        Wizard::DataModule => ("datamodule", "DataModule"),
        Wizard::Frame => ("frame", "Frame"),
        _ => ("unit", "Form"),
    };
    // A unit's files in any language (`unit2.rs`, `unit2.nim`, `unit2.zig`).
    let taken = |n: usize| {
        ["rfm", "lfm", "rs", "nim", "zig", "hs"]
            .iter()
            .any(|e| src.join(format!("{module}{n}.{e}")).exists())
    };
    let n = (1..).find(|n| !taken(*n)).unwrap_or(1);
    (format!("{module}{n}"), format!("{name}{n}"))
}

/// File > New > Form, Data Module or Frame: a new unit in the project in
/// `dir`, listed in its main file (`main.rs`; a Nim or Zig project's main
/// module through its [`crate::lang::FormUnits`]).  Returns the new form
/// file.
pub fn add_unit_to_project(dir: &Path, kind: Wizard) -> std::io::Result<PathBuf> {
    if let Wizard::Pro(t) = kind {
        return super::templates_pro::add_to_project(t, dir);
    }
    if kind == Wizard::Form
        && let Some(added) = crate::lang::of_project(dir).and_then(|l| l.add_form_to_project(dir))
    {
        return added;
    }
    let src = dir.join("src");
    std::fs::create_dir_all(&src)?;
    let (module, name) = next_unit_name(&src, kind);
    let mut app = App::headless();
    let root = match kind {
        Wizard::DataModule => {
            let d = app.create::<ccl::forms::DataModule>(None);
            app.get_mut::<ccl::forms::DataModule>(d)
                .unwrap()
                .base
                .set_name(&name);
            d.id()
        }
        Wizard::Frame => {
            let f = app.create::<ccl::frames::Frame>(None);
            {
                let fr = app.get_mut::<ccl::frames::Frame>(f).unwrap();
                fr.form.ctl.base.set_name(&name);
                fr.form.ctl.set_bounds(0, 0, 320, 120);
            }
            f.id()
        }
        _ => {
            let f = app.create_form::<ccl::forms::Form>();
            {
                let fm = app.get_mut::<ccl::forms::Form>(f).unwrap();
                fm.form.ctl.base.set_name(&name);
                fm.form.set_caption(&name);
                fm.form.ctl.set_bounds(0, 0, 480, 360);
            }
            f.id()
        }
    };
    // Another language's project: its units, listed in its main file.
    if let Some(language) = crate::lang::of_project(dir).filter(|l| l.id() != "rust") {
        let units = language.form_units().ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                format!("{} projects have no forms", language.name()),
            )
        })?;
        // A frame's unit registers it as a class (its main-file line,
        // before the forms that hold it are created).
        let rfm = src.join(format!("{module}.rfm"));
        std::fs::write(&rfm, ccl::rfm::write(&app, root))?;
        let unit = units.unit_path(&rfm);
        units.sync_components(&unit, &name, &super::form_fields(&app, root))?;
        units.sync_handlers(&unit, &name, &super::form_handlers(&app, root))?;
        units.add_project_unit(dir, &rfm, &name, kind == Wizard::DataModule)?;
        return Ok(rfm);
    }
    // Frames are made by the forms that hold them, data modules and forms
    // at start-up.
    let unit = unit_files(&app, root, &module, "", &[], kind != Wizard::Frame)?;
    let rfm = src.join(&unit.rfm_name);
    std::fs::write(&rfm, &unit.rfm)?;
    std::fs::write(src.join(format!("{module}.rs")), &unit.code)?;
    let main = src.join("main.rs");
    if let Ok(text) = std::fs::read_to_string(&main) {
        // A data module is created before the forms, which may use it.
        let u = Unit::new(&unit.module, &unit.form, unit.auto_create);
        let new = if kind == Wizard::DataModule {
            project::add_unit_first(&text, &u)
        } else {
            project::add_unit(&text, &u)
        };
        if let Some(new) = new {
            super::fsutil::write_atomic(&main, new.as_bytes())?;
        }
    }
    Ok(rfm)
}

/// File > New > Dynamic Package: a crate of components in `dir`, named
/// after it, with its `.rpk` and one sample component.  Returns the
/// `.rpk`.
pub fn dynamic_package(dir: &Path) -> std::io::Result<PathBuf> {
    let name = codegen::package_name(dir);
    let title: String = name
        .split('-')
        .map(|p| {
            p.chars()
                .next()
                .map(|c| {
                    c.to_uppercase()
                        .chain(p.chars().skip(1))
                        .collect::<String>()
                })
                .unwrap_or_default()
        })
        .collect();
    std::fs::create_dir_all(dir.join("src"))?;
    std::fs::write(
        dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\ndescription = \"Components for Final Forge.\"\n\n[dependencies]\nccl = {{ path = \"{}\", default-features = false }}\n\n[workspace]\n",
            codegen::ccl_crate_dir(&codegen::ccl_path())
        ),
    )?;
    let rpk = dir.join(format!("{name}.rpk"));
    std::fs::write(
        &rpk,
        super::packages::rpk_text(&format!("The {title} components."), &title),
    )?;
    std::fs::write(
        dir.join("src").join("lib.rs"),
        PACKAGE_LIB.replace("$TITLE", &title),
    )?;
    Ok(rpk)
}

const PACKAGE_LIB: &str = r#"//! The $TITLE package: components for Final Forge.
//!
//! Component > Install Package (pick the `.rpk` beside this crate) builds
//! a design-time library of these and puts them on the palette; a program
//! whose forms use them gets this crate as a dependency.  Each component
//! is one struct: `#[derive(ccl::Component)]` makes it a class with
//! published properties and events, and `Control::paint` draws it.

use ccl::controls::PaintInfo;
use ccl::graphics::Canvas;
use ccl::prelude::*;

/// Registers the package's classes (Final Forge and programs call this).
pub fn register_classes(classes: &mut ccl::component::ClassRegistry) {
    classes.register::<Badge>();
}

/// `Badge`: a rounded label with a count, like an unread-mail badge.
#[derive(Debug, ccl::Component)]
#[ccl(class = "Badge", size = (72, 24))]
pub struct Badge {
    #[ccl(control)]
    ctl: ControlBase,
    /// `Count`: the number shown.
    #[ccl(property, default = 3, dirty = Dirty::PAINT)]
    count: i32,
    /// `Label`: the text before the count.
    #[ccl(property, default = "New", dirty = Dirty::PAINT)]
    label: String,
    /// `BadgeColor`: the color of the count's bubble.
    #[ccl(property, default = Color::Rgb(208, 58, 47), dirty = Dirty::PAINT)]
    badge_color: Color,
    /// `OnClick`.
    #[ccl(event, name = "OnClick")]
    on_click: Event<()>,
}

impl Control for Badge {
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        c.fill_rect(Rect::new(0, 0, w, h), info.color);
        let count = self.count.to_string();
        let bubble = (c.text_width(&count, &info.font) + 12).max(h - 4);
        let r = Rect::new(w - bubble - 2, 2, w - 2, h - 2);
        c.fill_rect(r, self.badge_color);
        c.text_rect(r, &count, &info.font, Color::WHITE, Alignment::Center, TextLayout::Center);
        c.text_rect(Rect::new(4, 0, r.left - 4, h), &self.label, &info.font, info.font.color, Alignment::LeftJustify, TextLayout::Center);
    }
    fn click(&mut self, app: &mut App) {
        ccl::fire!(self.on_click, app, self, &mut ());
    }
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::var_os("CCL_WIZARD_DIR")
            .map_or_else(
                || std::env::temp_dir().join(format!("ccl-wizard-{}", std::process::id())),
                PathBuf::from,
            )
            .join(name);
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }
    #[test]
    fn a_dynamic_package_is_a_crate_with_its_rpk() {
        let dir = scratch("my-widgets");
        let rpk = dynamic_package(&dir).unwrap();
        assert_eq!(rpk, dir.join("my-widgets.rpk"));
        let pkg = super::super::packages::read_package(&rpk).unwrap();
        assert_eq!(
            (pkg.name.as_str(), pkg.palette.as_str()),
            ("my-widgets", "MyWidgets")
        );
        assert!(
            std::fs::read_to_string(dir.join("src/lib.rs"))
                .unwrap()
                .contains("pub fn register_classes(")
        );
    }

    // `what_the_wizards_make_builds` lives in `final-forge`'s suite (tests/suite/rust_builds.rs):
    // the Rust code generation that writes the Cargo.toml is registered there, not here.
}

/// `cargo test --lib write_samples -- --ignored` writes `samples/todo`
/// from [`todo_sample`] (the sample in the repository is its output).
#[cfg(test)]
#[test]
#[ignore = "tool: writes samples/todo"]
fn write_samples() {
    let dir = Path::new(ccl::SOURCE_DIR).join("samples").join("todo");
    let _ = std::fs::remove_dir_all(dir.join("src"));
    todo_sample(&dir).unwrap();
    // The sample uses this checkout's CCL wherever it is.
    let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    let manifest = manifest
        .replace(
            &codegen::ccl_crate_dir(&codegen::ccl_path()),
            "../../crates/ccl",
        )
        .replace("name = \"todo\"", "name = \"ccl-todo\"");
    std::fs::write(dir.join("Cargo.toml"), manifest + "\n[workspace]\n").unwrap();
}

#[cfg(test)]
mod polyglot_sample_tests {
    use super::*;
    use std::path::Path;

    /// The Samples page's Polyglot sample: the showcase with its Zig and
    /// Nim parts, depending on this CCL.
    #[test]
    fn the_polyglot_sample_is_the_showcase() {
        if !Path::new(ccl::SOURCE_DIR)
            .join("samples")
            .join("polyglot")
            .join("showcase")
            .is_dir()
        {
            return;
        }
        let dir = std::env::temp_dir()
            .join(format!(
                "final-forge-polyglot-sample-{}",
                std::process::id()
            ))
            .join("My Polyglot");
        let rfm = polyglot_sample(&dir).unwrap();
        assert!(rfm.ends_with("src/main_form.rfm") && rfm.is_file());
        for f in [
            "build.rs",
            "src/native.rs",
            "zig/filters.zig",
            "nim/textstats.nim",
            "README.md",
        ] {
            assert!(dir.join(f).is_file(), "{f}");
        }
        let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
        let ccl = crate::designer::codegen::ccl_crate_dir(&crate::designer::codegen::ccl_path())
            .replace('\\', "/");
        assert!(
            manifest.contains("name = \"my-polyglot\"")
                && manifest.matches(&format!("path = \"{ccl}\"")).count() == 2
                && !manifest.contains("../../.."),
            "{manifest}"
        );
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}
