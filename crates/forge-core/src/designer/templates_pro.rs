//! The professional templates of File > New Items (Templates page):
//! forms that most finished programs have and few want to lay out again.
//!
//! * Splash Screen: the logo, the program's name and version (from its
//!   `Cargo.toml`), a line saying what start-up is doing and a progress
//!   bar; it fades in, and fades out once the main form shows.  `main.rs`
//!   shows it before the forms are created (`SplashForm::show_splash`);
//!   `SplashForm::set_progress` reports start-up work.
//! * About Box: the program's icon, name, version, copyright, links, the
//!   open-source components it uses with their licenses (read from the
//!   dependencies' manifests when they are on this machine) and a button
//!   that copies the system information.
//! * Modern Wizard: a steps rail (the `Stepper`), pages that slide in
//!   (`CardPanel` transitions), Back / Next / Finish, a check of each page
//!   before going on and the answers handed back (`WizardDialog::run`).
//! * Settings Dialog: categories in a tree on the left (a `TreeView`)
//!   beside their pages (a `PageList` that fades), kept in the user's
//!   configuration folder by an `AppSettings` (feature `settings`).
//! * Modern Main Window: a project whose main window has a Mica backdrop,
//!   a navigation pane (a `SplitView` that collapses to its icons), a
//!   command bar, a status bar and pages that fade; it follows the
//!   desktop's light or dark setting, and its Settings and About items
//!   open the Settings Dialog and the About Box (both in the project).
//!
//! The first four are added to the open project; the last makes one.
//! Each form is built in a headless application and streamed, like the
//! other wizards' ([`wizards`](super::wizards)), with its handlers filled
//! in and the code it needs beside them.

use std::path::{Path, PathBuf};

use super::codegen;
use super::project::{self, Unit};
use super::wizards::{UnitFiles, unit_files};
use ccl::app::App;
use ccl::component::ComponentId;
use ccl::reflect::Value;

/// A professional template.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProTemplate {
    ModernMainWindow,
    SplashScreen,
    AboutBox,
    ModernWizard,
    SettingsDialog,
}

impl ProTemplate {
    pub const ALL: [ProTemplate; 5] = [
        ProTemplate::ModernMainWindow,
        ProTemplate::SplashScreen,
        ProTemplate::AboutBox,
        ProTemplate::ModernWizard,
        ProTemplate::SettingsDialog,
    ];

    pub fn title(self) -> &'static str {
        match self {
            ProTemplate::ModernMainWindow => "Modern Main Window",
            ProTemplate::SplashScreen => "Splash Screen",
            ProTemplate::AboutBox => "About Box",
            ProTemplate::ModernWizard => "Modern Wizard Dialog",
            ProTemplate::SettingsDialog => "Settings Dialog",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            ProTemplate::ModernMainWindow => {
                "A new project whose main window looks current: a Mica backdrop, a navigation pane that collapses to its icons, a command bar, a status bar and pages that fade in; it follows the desktop's light or dark setting. Its Settings and About items open a Settings Dialog and an About Box, made with it."
            }
            ProTemplate::SplashScreen => {
                "A splash screen for the open project: the logo, the program's name and version (from Cargo.toml), what start-up is doing and a progress bar. It fades in, stays on top while the forms are made and fades out when the main form shows. main.rs shows it (SplashForm::show_splash); SplashForm::set_progress reports start-up work."
            }
            ProTemplate::AboutBox => {
                "An About box for the open project: the icon, name, version, copyright, links, the open-source components the program uses with their licenses, and a button that copies the system information. AboutBox::show_about(app) shows it."
            }
            ProTemplate::ModernWizard => {
                "A step-by-step dialog for the open project: the steps in a rail on the left, pages that slide in, Back, Next and Finish, each page checked before going on (with the reason shown) and the answers handed back: WizardDialog::run(app)."
            }
            ProTemplate::SettingsDialog => {
                "A preferences dialog for the open project: categories in a tree on the left beside their pages (General, Appearance, Notifications, Advanced), OK, Cancel and Apply, and the values kept in the user's configuration folder by an AppSettings (feature settings): SettingsDialog::show_settings(app), SettingsDialog::prefs()."
            }
        }
    }

    /// Its name for the assistant's and MCP's `new_project` tool (`None`:
    /// it adds to the open project).
    pub fn key(self) -> Option<&'static str> {
        match self {
            ProTemplate::ModernMainWindow => Some("modern_main_window"),
            _ => None,
        }
    }

    /// Whether it makes a new project (else it adds a unit to the open one).
    pub fn makes_project(self) -> bool {
        self == ProTemplate::ModernMainWindow
    }

    /// The unit it adds: `(module, form)`.
    pub fn unit(self) -> (&'static str, &'static str) {
        match self {
            ProTemplate::ModernMainWindow => ("main_form", "MainForm"),
            ProTemplate::SplashScreen => ("splash_screen", "SplashForm"),
            ProTemplate::AboutBox => ("about_box", "AboutBox"),
            ProTemplate::ModernWizard => ("wizard_dialog", "WizardDialog"),
            ProTemplate::SettingsDialog => ("settings_dialog", "SettingsDialog"),
        }
    }
}

// ---- the project ------------------------------------------------------------

/// What a template shows of the project: its `Cargo.toml`'s package and
/// direct dependencies.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProjectInfo {
    /// The package name (`my-app`).
    pub name: String,
    /// The name for people (`My App`).
    pub title: String,
    pub version: String,
    /// The authors, joined (`''` when none).
    pub authors: String,
    pub description: String,
    /// The dependencies: name, version (or `path`), license (`''`: not known).
    pub credits: Vec<(String, String, String)>,
}

/// `my-app` as `My App`.
pub fn title_of(name: &str) -> String {
    name.split(['-', '_', ' '])
        .filter(|p| !p.is_empty())
        .map(|p| {
            let mut c = p.chars();
            c.next()
                .map(|f| f.to_uppercase().chain(c).collect::<String>())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The project in `dir` (its folder name when it has no `Cargo.toml`).
pub fn project_info(dir: &Path) -> ProjectInfo {
    let text = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap_or_default();
    let doc = text.parse::<toml_edit::DocumentMut>().ok();
    let pkg = |k: &str| {
        doc.as_ref()
            .and_then(|d| d.get("package")?.get(k)?.as_str().map(str::to_string))
    };
    let name = pkg("name").unwrap_or_else(|| codegen::package_name(dir));
    let authors = doc
        .as_ref()
        .and_then(|d| {
            d.get("package")?.get("authors")?.as_array().map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
        })
        .unwrap_or_default();
    let mut credits = Vec::new();
    if let Some(deps) = doc.as_ref().and_then(|d| {
        d.get("dependencies")?.as_table_like().map(|t| {
            t.iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect::<Vec<_>>()
        })
    }) {
        for (dep, v) in deps {
            let (version, path) = match &v {
                toml_edit::Item::Value(toml_edit::Value::String(s)) => {
                    (s.value().to_string(), None)
                }
                other => (
                    other
                        .get("version")
                        .and_then(|x| x.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    other
                        .get("path")
                        .and_then(|x| x.as_str())
                        .map(|p| dir.join(p)),
                ),
            };
            // CCL named by another machine's folder (a project saved
            // there): the CCL in use here, as builds sync it to.
            let path = match path {
                Some(p) if dep == "ccl" && !p.join("Cargo.toml").is_file() => {
                    Some(PathBuf::from(codegen::ccl_crate_dir(&codegen::ccl_path())))
                }
                other => other,
            };
            let (version, licence) = match path {
                Some(p) => manifest_version_and_licence(&p.join("Cargo.toml"))
                    .unwrap_or((version, String::new())),
                None => (
                    version.clone(),
                    registry_licence(&dep, &version).unwrap_or_default(),
                ),
            };
            credits.push((dep, version, licence));
        }
    }
    ProjectInfo {
        title: title_of(&name),
        name,
        version: pkg("version").unwrap_or_else(|| "0.1.0".into()),
        authors,
        description: pkg("description").unwrap_or_default(),
        credits,
    }
}

/// The version and `license` of a crate's manifest.
fn manifest_version_and_licence(manifest: &Path) -> Option<(String, String)> {
    let doc = std::fs::read_to_string(manifest)
        .ok()?
        .parse::<toml_edit::DocumentMut>()
        .ok()?;
    let p = doc.get("package")?;
    Some((
        p.get("version")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        p.get("license")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
    ))
}

/// The license of crate `name` (a version matching `req`'s start) in
/// cargo's registry cache on this machine, when it is there.
fn registry_licence(name: &str, req: &str) -> Option<String> {
    let home = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .map(|h| PathBuf::from(h).join(".cargo"))
        })?;
    let req = req.trim_start_matches(['^', '=', '~', ' ']);
    let prefix = format!("{name}-{req}");
    for index in std::fs::read_dir(home.join("registry").join("src"))
        .ok()?
        .flatten()
    {
        let Ok(entries) = std::fs::read_dir(index.path()) else {
            continue;
        };
        let mut found: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .is_some_and(|f| f.to_string_lossy().starts_with(&prefix))
            })
            .collect();
        found.sort();
        if let Some((_, licence)) = found
            .last()
            .and_then(|p| manifest_version_and_licence(&p.join("Cargo.toml")))
        {
            return Some(licence);
        }
    }
    None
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
fn set_of(a: &[&str]) -> Value {
    Value::Set(a.iter().map(|s| s.to_string()).collect())
}
fn color(c: ccl::types::Color) -> Value {
    Value::Color(c)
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

/// A headless application with the form `name`.
fn form(name: &str, caption: &str, w: i32, h: i32, props: &[(&str, Value)]) -> (App, ComponentId) {
    let mut app = App::headless();
    let root = app.create_form::<ccl::forms::Form>().id();
    if let Some(f) = app.get_mut::<ccl::forms::Form>(root) {
        f.form.ctl.base.set_name(name);
        f.form.set_caption(caption);
        f.form.ctl.set_bounds(200, 120, w, h);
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

/// A label (`AutoSize`) at `x, y`.
#[allow(clippy::too_many_arguments)] // a form-building helper: positional geometry like its siblings
fn label(
    app: &mut App,
    root: ComponentId,
    parent: ComponentId,
    name: &str,
    x: i64,
    y: i64,
    caption: &str,
    props: &[(&'static str, Value)],
) -> ComponentId {
    let mut p: Vec<(&str, Value)> = vec![
        ("Left", int(x)),
        ("Top", int(y)),
        ("Caption", text(caption)),
    ];
    p.extend(props.iter().cloned());
    add(app, root, parent, "Label", name, &p)
}

/// A heading's font: `size` points, bold.
fn heading(size: i64) -> Vec<(&'static str, Value)> {
    vec![
        ("Font.Size", int(size)),
        ("Font.Style", set_of(&["fsBold"])),
    ]
}

/// Gray secondary text.
fn quiet() -> Vec<(&'static str, Value)> {
    vec![("Font.Color", ident("clGrayText"))]
}

/// A borderless panel (`BevelOuter = bvNone`, no caption).
fn plain_panel(props: &[(&'static str, Value)]) -> Vec<(&'static str, Value)> {
    [("BevelOuter", ident("bvNone")), ("Caption", text(""))]
        .into_iter()
        .chain(props.iter().cloned())
        .collect()
}

/// The unit of form `root`: its handlers filled from `bodies`, `helpers`
/// after them.
fn unit(
    app: &mut App,
    root: ComponentId,
    module: &str,
    imports: &str,
    bodies: &[(&str, &str)],
    helpers: &str,
    auto_create: bool,
) -> std::io::Result<UnitFiles> {
    super::place_non_visual(app, root);
    let mut u = unit_files(app, root, module, imports, bodies, auto_create)?;
    u.code.push_str(helpers);
    Ok(u)
}

/// `$NAME`, `$TITLE`, `$VERSION`... of `code` replaced with the project's.
fn fill(code: &str, info: &ProjectInfo) -> String {
    code.replace("$TITLE", &info.title)
        .replace("$VERSION", &info.version)
        .replace("$NAME", &info.name)
}

fn year() -> i64 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs()) as i64;
    // Days to a civil year (Howard Hinnant's algorithm, years only).
    let z = secs / 86_400 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    yoe + era * 400 + i64::from(mp >= 10)
}

/// The copyright line.
fn copyright(info: &ProjectInfo) -> String {
    let who = if info.authors.is_empty() {
        format!("the {} authors", info.title)
    } else {
        info.authors.clone()
    };
    format!("Copyright \u{a9} {} {who}", year())
}

// ---- making them --------------------------------------------------------------

/// The units template `kind` makes for the project in `dir`.
pub fn units(kind: ProTemplate, dir: &Path) -> std::io::Result<Vec<UnitFiles>> {
    let info = project_info(dir);
    Ok(match kind {
        ProTemplate::SplashScreen => vec![splash_screen(&info)?],
        ProTemplate::AboutBox => vec![about_box(&info)?],
        ProTemplate::ModernWizard => vec![wizard_dialog(&info)?],
        ProTemplate::SettingsDialog => vec![settings_dialog(&info)?],
        ProTemplate::ModernMainWindow => vec![
            main_window(&info)?,
            about_box(&info)?,
            settings_dialog(&info)?,
        ],
    })
}

/// File > New Items > Modern Main Window: the project in `dir` (its main
/// form, an About Box and a Settings Dialog); the path of the main form.
pub fn create_project(kind: ProTemplate, dir: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let units = units(kind, dir)?;
    let rfm = super::wizards::write_project(dir, &units)?;
    let main = dir.join("src").join("main.rs");
    if kind == ProTemplate::ModernMainWindow {
        // Light or dark as the desktop is.
        let text = std::fs::read_to_string(&main)?;
        if let Some(t) = crate::designer::style_text::with_style(&text, Some("System")) {
            super::fsutil::write_atomic(&main, t.as_bytes())?;
        }
    }
    refresh_project(dir)?;
    std::fs::write(dir.join(".gitignore"), "/target\n")?;
    Ok(rfm)
}

/// Adds template `kind` (a form) to the Rust project in `dir`: its unit,
/// listed in `main.rs` (a splash screen also shown from there), and the
/// CCL features it needs.  Returns its form file.
pub fn add_to_project(kind: ProTemplate, dir: &Path) -> std::io::Result<PathBuf> {
    // DESIGN-10: these templates are Rust units.
    if crate::lang::of_project(dir).is_some_and(|l| l.id() != "rust") {
        return Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            format!("The {} template is for Rust projects.", kind.title()),
        ));
    }
    let src = dir.join("src");
    let (module, _) = kind.unit();
    if src.join(format!("{module}.rs")).exists() || src.join(format!("{module}.rfm")).exists() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("the project has a {module} unit already"),
        ));
    }
    std::fs::create_dir_all(&src)?;
    let mut units = units(kind, dir)?;
    let u = units.remove(0);
    let rfm = src.join(&u.rfm_name);
    // The checks come before any file is written.
    let main = src.join("main.rs");
    let main_text = match std::fs::read_to_string(&main) {
        Ok(text) => {
            let mut new = project::add_unit(&text, &Unit::new(&u.module, &u.form, u.auto_create))
                .ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "src/main.rs has no Final Forge markers: the form cannot be listed there.",
                )
            })?;
            if kind == ProTemplate::SplashScreen {
                new = with_splash(&new, &u.module, &u.form);
            }
            Some(new)
        }
        Err(_) => None,
    };
    std::fs::write(&rfm, &u.rfm)?;
    std::fs::write(src.join(format!("{}.rs", u.module)), &u.code)?;
    if let Some(text) = main_text {
        super::fsutil::write_atomic(&main, text.as_bytes())?;
    }
    refresh_project(dir)?;
    Ok(rfm)
}

/// `main` with the splash screen shown before the forms are created
/// (after the units' registrations, so its classes are known).
pub fn with_splash(main: &str, module: &str, form: &str) -> String {
    let call = format!("{module}::{form}::show_splash(&mut app);");
    if main.contains(&call) {
        return main.to_string();
    }
    let eol = if main.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = main.lines().map(str::to_string).collect();
    let Some(at) = lines
        .iter()
        .position(|l| l.trim_start().starts_with("// rust-studio: forms"))
    else {
        return main.to_string();
    };
    let indent: String = lines[at]
        .chars()
        .take_while(|c| c.is_whitespace())
        .collect();
    lines.insert(at, format!("{indent}{call}"));
    lines.insert(
        at,
        format!("{indent}// The splash screen, until the main form shows ({module}.rs)."),
    );
    let mut out = lines.join(eol);
    if main.ends_with('\n') {
        out.push_str(eol);
    }
    out
}

/// The project's CCL features (`Cargo.toml`), feature registrations and
/// icons (`main.rs`) brought up to date with its forms.
pub fn refresh_project(dir: &Path) -> std::io::Result<()> {
    let src = dir.join("src");
    let manifest = dir.join("Cargo.toml");
    let main = src.join("main.rs");
    let mut forms: Vec<PathBuf> = std::fs::read_dir(&src)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "rfm"))
        .collect();
    forms.sort();
    let Some(first) = forms.first().cloned() else {
        return Ok(());
    };
    let m = std::fs::read_to_string(&manifest)?;
    let features = codegen::project_features(dir, &first, &m);
    if let Some(m) = codegen::lean_ccl_dependency(&m, &features) {
        super::fsutil::write_atomic(&manifest, m.as_bytes())?;
    }
    let text = std::fs::read_to_string(&main)?;
    let text = codegen::with_feature_registrations(&text, &features).unwrap_or(text);
    let mut icons: Vec<&'static str> = forms
        .iter()
        .flat_map(|f| codegen::icons_for_form(&std::fs::read_to_string(f).unwrap_or_default()))
        .collect();
    icons.sort_unstable();
    icons.dedup();
    let text = codegen::with_icon_registrations(&text, &icons).unwrap_or(text);
    super::fsutil::write_atomic(&main, text.as_bytes())
}

// ---- Splash Screen ----------------------------------------------------------

fn splash_screen(info: &ProjectInfo) -> std::io::Result<UnitFiles> {
    let (mut app, f) = form(
        "SplashForm",
        &info.title,
        520,
        300,
        &[
            ("BorderStyle", ident("bsNone")),
            ("Position", ident("poScreenCenter")),
            ("FormStyle", ident("fsStayOnTop")),
            ("Color", ident("clWindow")),
            ("Corners", ident("wcRound")),
        ],
    );
    let app = &mut app;
    add(
        app,
        f,
        f,
        "Panel",
        "AccentBar",
        &plain_panel(&[
            ("Align", ident("alTop")),
            ("Height", int(4)),
            ("Color", ident("clAccent")),
            ("ParentColor", bool(false)),
        ]),
    );
    add(
        app,
        f,
        f,
        "EmptyState",
        "Brand",
        &at(
            20,
            28,
            480,
            160,
            &[
                ("IconName", text("sparkles")),
                ("IconSize", int(56)),
                ("Title", text(&info.title)),
                ("Text", text(&format!("Version {}", info.version))),
            ],
        ),
    );
    label(
        app,
        f,
        f,
        "StatusLabel",
        40,
        206,
        "Starting\u{2026}",
        &quiet(),
    );
    add(
        app,
        f,
        f,
        "ProgressBar",
        "Progress",
        &at(
            40,
            230,
            440,
            4,
            &[
                ("Max", int(100)),
                ("Position", int(0)),
                ("BarColor", ident("clAccent")),
            ],
        ),
    );
    label(
        app,
        f,
        f,
        "CopyrightLabel",
        40,
        254,
        &copyright(info),
        &[("Font.Color", ident("clGrayText")), ("Font.Size", int(8))],
    );
    add(
        app,
        f,
        f,
        "Timer",
        "FadeTimer",
        &[
            ("Enabled", bool(false)),
            ("Interval", int(16)),
            ("OnTimer", event("FadeTimerTimer")),
        ],
    );
    add(
        app,
        f,
        f,
        "Timer",
        "WatchTimer",
        &[
            ("Enabled", bool(false)),
            ("Interval", int(100)),
            ("OnTimer", event("WatchTimerTimer")),
        ],
    );
    let mut u = unit(
        app,
        f,
        "splash_screen",
        "use std::cell::Cell;\nuse std::time::{Duration, Instant};\n",
        &[
            (
                "FadeTimerTimer",
                "// One step of the fade, in or out.\nlet form = self.controls().form;\nlet out = FADING_OUT.with(Cell::get);\nlet value = self.get::<Form>(form).map_or(255, |f| f.form.alpha_blend_value());\nlet next = (if out { value - FADE_STEP } else { value + FADE_STEP }).clamp(0, 255);\nif let Some(f) = self.get_mut::<Form>(form) {\n    f.form.set_alpha_blend_value(next);\n}\nif !out && next >= 255 {\n    sender.set_enabled(false);\n} else if out && next <= 0 {\n    sender.set_enabled(false);\n    Self::finish(self);\n}",
            ),
            (
                "WatchTimerTimer",
                "// Gone once the main form shows (and the splash has been seen).\nif FADING_OUT.with(Cell::get) {\n    return;\n}\nlet shown = SHOWN_AT.with(Cell::get).map_or(Duration::ZERO, |t| t.elapsed());\nlet main_ready = self.main_form().and_then(|m| self.control(m)).is_some_and(|c| c.ctl().visible());\nif (main_ready && shown >= MIN_SHOWN) || shown >= MAX_SHOWN {\n    sender.set_enabled(false);\n    Self::close_splash(self);\n}",
            ),
        ],
        SPLASH_HELPERS,
        false,
    )?;
    u.code = fill(&u.code, info);
    Ok(u)
}

const SPLASH_HELPERS: &str = r#"
/// The splash screen shows at least this long once the main form is up...
const MIN_SHOWN: Duration = Duration::from_millis(1200);
/// ...and goes after this long even when no main form shows.
const MAX_SHOWN: Duration = Duration::from_secs(15);
/// The opacity step of each `FadeTimer` tick (16 ms): about a quarter of a
/// second from transparent to opaque.
const FADE_STEP: i32 = 16;

thread_local! {
    /// The splash screen while it shows.
    static SPLASH: Cell<Option<ComponentId>> = const { Cell::new(None) };
    /// When it was shown.
    static SHOWN_AT: Cell<Option<Instant>> = const { Cell::new(None) };
    /// Whether it is fading out.
    static FADING_OUT: Cell<bool> = const { Cell::new(false) };
}

// Not handlers: what the program calls.
#[allow(dead_code)]
impl SplashForm {
    /// Shows the splash screen: from `main`, before the forms are made
    /// (Final Forge put the call there).  It fades in (at once with the
    /// desktop's reduced motion), stays on top while start-up goes on and
    /// fades out once the main form shows.  The name and version are the
    /// program's own (`Cargo.toml`).
    pub fn show_splash(app: &mut App) -> Option<ComponentId> {
        let id = SplashForm::create(app)?;
        // Not the main form: the first form made after it is.
        if app.main_form() == Some(id) {
            app.set_main_form(None);
        }
        let animate = ccl::visuals::animations_enabled();
        if let Some(f) = app.get_mut::<Form>(id) {
            f.form.set_alpha_blend(animate);
            f.form.set_alpha_blend_value(if animate { 0 } else { 255 });
        }
        SPLASH.with(|s| s.set(Some(id)));
        SHOWN_AT.with(|s| s.set(Some(Instant::now())));
        FADING_OUT.with(|s| s.set(false));
        let title = env!("CARGO_PKG_NAME").split(['-', '_']).map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default()
        }).collect::<Vec<_>>().join(" ");
        if let Some(b) = app.find_component(id, "Brand").and_then(|b| app.get_mut::<ccl::emptystate::EmptyState>(b)) {
            b.set_title(title);
            b.set_text(format!("Version {}", env!("CARGO_PKG_VERSION")));
        }
        app.show_form(id);
        Self::enable_timer(app, id, "FadeTimer", animate);
        Self::enable_timer(app, id, "WatchTimer", true);
        // Painted now, before the start-up work goes on.
        app.pump(1);
        Some(id)
    }

    /// Says what start-up is doing (`Loading settings…`) and how far it
    /// is (0 to 100); a call between the steps of slow start-up work.
    pub fn set_progress(app: &mut App, what: &str, percent: i32) {
        let Some(id) = SPLASH.with(Cell::get) else { return };
        if let Some(l) = app.find_component(id, "StatusLabel").and_then(|l| app.control_mut(l)) {
            l.ctl_mut().set_caption(what);
        }
        if let Some(p) = app.find_component(id, "Progress").and_then(|p| app.get_mut::<ProgressBar>(p)) {
            p.set_position(percent.clamp(0, 100));
        }
        app.pump(1);
    }

    /// Fades the splash screen out now (it does by itself once the main
    /// form shows).
    pub fn close_splash(app: &mut App) {
        let Some(id) = SPLASH.with(Cell::get) else { return };
        if FADING_OUT.with(|f| f.replace(true)) {
            return;
        }
        Self::set_progress(app, "Ready", 100);
        if ccl::visuals::animations_enabled() {
            if let Some(f) = app.get_mut::<Form>(id) {
                f.form.set_alpha_blend(true);
            }
            Self::enable_timer(app, id, "FadeTimer", true);
        } else {
            Self::finish(app);
        }
    }

    /// Whether the splash screen is showing.
    pub fn is_showing() -> bool {
        SPLASH.with(Cell::get).is_some()
    }

    fn finish(app: &mut App) {
        if let Some(id) = SPLASH.with(|s| s.take()) {
            app.close_form(id);
            if let Some(main) = app.main_form() {
                app.show_form(main);
            }
        }
    }

    fn enable_timer(app: &mut App, form: ComponentId, name: &str, on: bool) {
        if let Some(t) = app.find_component(form, name).and_then(|t| app.get_mut::<Timer>(t)) {
            t.set_enabled(on);
        }
    }
}
"#;

// ---- About Box ----------------------------------------------------------------

fn about_box(info: &ProjectInfo) -> std::io::Result<UnitFiles> {
    let (mut app, f) = form(
        "AboutBox",
        &format!("About {}", info.title),
        480,
        510,
        &[
            ("BorderStyle", ident("bsDialog")),
            ("Position", ident("poMainFormCenter")),
            ("Color", ident("clWindow")),
            ("OnCreate", event("FormCreate")),
        ],
    );
    let app = &mut app;
    let mut text_line = format!("Version {}", info.version);
    if !info.description.is_empty() {
        text_line = format!("{text_line}\n{}", info.description);
    }
    add(
        app,
        f,
        f,
        "EmptyState",
        "Hero",
        &at(
            24,
            12,
            416,
            156,
            &[
                ("IconName", text("app-window")),
                ("IconSize", int(48)),
                ("Title", text(&info.title)),
                ("Text", text(&text_line)),
            ],
        ),
    );
    add(
        app,
        f,
        f,
        "Label",
        "CopyrightLabel",
        &at(
            24,
            172,
            416,
            18,
            &[
                ("AutoSize", bool(false)),
                ("Alignment", ident("taCenter")),
                ("Caption", text(&copyright(info))),
                ("Font.Color", ident("clGrayText")),
            ],
        ),
    );
    add(
        app,
        f,
        f,
        "LinkLabel",
        "LinksLabel",
        &at(
            24,
            196,
            416,
            20,
            &[
                ("Alignment", ident("taCenter")),
                (
                    "Caption",
                    text(
                        "<a href=\"https://www.rust-lang.org/\">Website</a>   \u{b7}   <a href=\"https://crates.io/\">License</a>   \u{b7}   <a href=\"https://github.com/\">Report a problem</a>",
                    ),
                ),
                ("OnLinkClick", event("LinksLabelLinkClick")),
            ],
        ),
    );
    label(
        app,
        f,
        f,
        "CreditsTitle",
        24,
        236,
        "Open-source components",
        &heading(10),
    );
    let list = add(
        app,
        f,
        f,
        "ListView",
        "CreditsList",
        &at(
            24,
            260,
            416,
            150,
            &[
                ("ViewStyle", ident("vsReport")),
                ("ReadOnly", bool(true)),
                ("RowSelect", bool(true)),
            ],
        ),
    );
    if let Some(l) = app.get_mut::<ccl::comctrls::ListView>(list) {
        l.add_column("Component", 160);
        l.add_column("Version", 90);
        l.add_column("License", 140);
    }
    let mut credits = info.credits.clone();
    if credits.is_empty() {
        credits.push(("ccl".into(), "0.1.0".into(), "MIT".into()));
    }
    let items: Vec<String> = credits
        .iter()
        .map(|(n, v, l)| {
            format!(
                "{n}\t{v}\t{}",
                if l.is_empty() { "see crates.io" } else { l }
            )
        })
        .collect();
    set(app, list, "Items", Value::List(items));
    add(
        app,
        f,
        f,
        "Button",
        "CopyInfoButton",
        &at(
            24,
            428,
            170,
            32,
            &[
                ("Caption", text("&Copy system info")),
                ("IconName", text("copy")),
                ("OnClick", event("CopyInfoButtonClick")),
            ],
        ),
    );
    add(
        app,
        f,
        f,
        "Button",
        "OkButton",
        &at(
            346,
            428,
            94,
            32,
            &[
                ("Caption", text("OK")),
                ("Default", bool(true)),
                ("Cancel", bool(true)),
                ("ModalResult", ident("mrOk")),
            ],
        ),
    );
    let credits_code: String = credits
        .iter()
        .map(|(n, v, l)| format!("    ({n:?}, {v:?}, {l:?}),\n"))
        .collect();
    let helpers = ABOUT_HELPERS.replace("$CREDITS", &credits_code);
    let mut u = unit(
        app,
        f,
        "about_box",
        "",
        &[
            (
                "FormCreate",
                "// The program's own name and version (Cargo.toml), whatever the form says.\nlet title = app_title();\nlet form = self.controls().form;\nif let Some(f) = self.get_mut::<Form>(form) {\n    f.form.set_caption(format!(\"About {title}\"));\n}\nlet hero = self.Hero();\nhero.set_title(title);\nlet description = env!(\"CARGO_PKG_DESCRIPTION\");\nhero.set_text(if description.is_empty() { format!(\"Version {}\", env!(\"CARGO_PKG_VERSION\")) } else { format!(\"Version {}\\n{description}\", env!(\"CARGO_PKG_VERSION\")) });\nlet rows: Vec<String> = CREDITS.iter().map(|(n, v, l)| format!(\"{n}\\t{v}\\t{}\", if l.is_empty() { \"see crates.io\" } else { l })).collect();\nlet _ = self.CreditsList().set_path(\"Items\", Value::List(rows));",
            ),
            ("LinksLabelLinkClick", "ccl::utils::open_url(&args.link);"),
            (
                "CopyInfoButtonClick",
                "let info = system_info();\nself.set_clipboard_text(&info);\nsender.set_caption(\"Copied\");",
            ),
        ],
        &helpers,
        false,
    )?;
    u.code = fill(&u.code, info);
    if !u.code.contains("use ccl::reflect::") {
        u.code = u.code.replacen(
            "use ccl::prelude::*;\n",
            "use ccl::prelude::*;\nuse ccl::reflect::{Reflect, Value};\n",
            1,
        );
    }
    Ok(u)
}

const ABOUT_HELPERS: &str = r#"
/// The open-source components the program uses: name, version, license
/// (`""`: see crates.io).  Made from Cargo.toml's dependencies with the
/// About box; keep it up to date when they change (`cargo about` or
/// `cargo license` can list every crate the program links).
const CREDITS: &[(&str, &str, &str)] = &[
$CREDITS];

/// The program's name for people: the package name in words.
fn app_title() -> String {
    env!("CARGO_PKG_NAME")
        .split(['-', '_'])
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// What Copy system info copies: the program, its version and the system.
fn system_info() -> String {
    format!(
        "{} {}\nOS: {} ({})\nFamily: {}\n",
        app_title(),
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        std::env::consts::FAMILY
    )
}

// Not handlers: what the program calls.
#[allow(dead_code)]
impl AboutBox {
    /// Shows the About box until it is closed (Help > About).
    pub fn show_about(app: &mut App) {
        let Some(id) = AboutBox::create(app) else { return };
        app.show_modal(id);
        app.destroy(id);
    }
}
"#;

// ---- Modern Wizard --------------------------------------------------------------

/// The wizard's steps: caption and the line under it in the rail.
const WIZARD_STEPS: [(&str, &str); 4] = [
    ("Account", "Who you are"),
    ("Project", "Name and place"),
    ("Options", "What to include"),
    ("Summary", "Check and finish"),
];

fn wizard_dialog(info: &ProjectInfo) -> std::io::Result<UnitFiles> {
    let (mut app, f) = form(
        "WizardDialog",
        &format!("New Project - {}", info.title),
        760,
        500,
        &[
            ("BorderStyle", ident("bsDialog")),
            ("Position", ident("poMainFormCenter")),
            ("Color", ident("clWindow")),
            ("OnCreate", event("FormCreate")),
        ],
    );
    let app = &mut app;
    // The rail.
    let rail = add(
        app,
        f,
        f,
        "Panel",
        "RailPanel",
        &plain_panel(&[
            ("Align", ident("alLeft")),
            ("Width", int(212)),
            ("Color", ident("clBtnFace")),
            ("ParentColor", bool(false)),
        ]),
    );
    label(
        app,
        f,
        rail,
        "RailTitle",
        24,
        24,
        "Create a project",
        &heading(11),
    );
    let steps = add(
        app,
        f,
        rail,
        "Stepper",
        "Steps",
        &at(
            16,
            64,
            188,
            300,
            &[
                ("Orientation", ident("sorVertical")),
                ("Clickable", ident("scDone")),
                ("OnStepClick", event("StepsStepClick")),
            ],
        ),
    );
    if let Some(s) = app.get_mut::<ccl::stepper::Stepper>(steps) {
        for (c, d) in WIZARD_STEPS {
            s.add_step(c, d);
        }
    }
    // The page area: header, pages, buttons.
    let main = add(
        app,
        f,
        f,
        "Panel",
        "MainPanel",
        &plain_panel(&[
            ("Align", ident("alClient")),
            ("Color", ident("clWindow")),
            ("ParentColor", bool(false)),
        ]),
    );
    let header = add(
        app,
        f,
        main,
        "Panel",
        "HeaderPanel",
        &plain_panel(&[("Align", ident("alTop")), ("Height", int(84))]),
    );
    label(
        app,
        f,
        header,
        "TitleLabel",
        32,
        24,
        WIZARD_STEPS[0].0,
        &heading(15),
    );
    label(
        app,
        f,
        header,
        "SubtitleLabel",
        32,
        56,
        "Tell us who you are: the project's files will carry your name.",
        &quiet(),
    );
    let bar = add(
        app,
        f,
        main,
        "Panel",
        "ButtonBar",
        &plain_panel(&[("Align", ident("alBottom")), ("Height", int(64))]),
    );
    add(
        app,
        f,
        main,
        "Bevel",
        "ButtonDivider",
        &[
            ("Align", ident("alBottom")),
            ("Height", int(1)),
            ("Shape", ident("bsTopLine")),
        ],
    );
    // Why a page cannot be left: above the buttons, under the page.
    let error = add(
        app,
        f,
        main,
        "Panel",
        "ErrorPanel",
        &plain_panel(&[("Align", ident("alBottom")), ("Height", int(36))]),
    );
    label(
        app,
        f,
        error,
        "ErrorLabel",
        32,
        6,
        "",
        &[(
            "Font.Color",
            color(ccl::types::Color::Rgb(0xC4, 0x2B, 0x1C)),
        )],
    );
    let right = [("Anchors", set_of(&["akTop", "akRight"]))];
    add(
        app,
        f,
        bar,
        "Button",
        "BackButton",
        &at(
            212,
            16,
            96,
            32,
            &[
                ("Caption", text("< &Back")),
                ("OnClick", event("BackButtonClick")),
                right[0].clone(),
            ],
        ),
    );
    add(
        app,
        f,
        bar,
        "Button",
        "NextButton",
        &at(
            316,
            16,
            96,
            32,
            &[
                ("Caption", text("&Next >")),
                ("Default", bool(true)),
                ("OnClick", event("NextButtonClick")),
                right[0].clone(),
            ],
        ),
    );
    add(
        app,
        f,
        bar,
        "Button",
        "CancelButton",
        &at(
            420,
            16,
            96,
            32,
            &[
                ("Caption", text("Cancel")),
                ("Cancel", bool(true)),
                ("OnClick", event("CancelButtonClick")),
                right[0].clone(),
            ],
        ),
    );
    let pages = add(
        app,
        f,
        main,
        "CardPanel",
        "Pages",
        &[
            ("Align", ident("alClient")),
            ("Transition", ident("ttSlideLeft")),
            ("TransitionDuration", int(220)),
        ],
    );
    let card = |app: &mut App, name: &str, caption: &str| {
        add(app, f, pages, "Card", name, &[("Caption", text(caption))])
    };
    let field =
        |app: &mut App, parent: ComponentId, name: &str, y: i64, caption: &str, hint: &str| {
            let l = label(app, f, parent, &format!("{name}Label"), 32, y, caption, &[]);
            let e = add(
                app,
                f,
                parent,
                "Edit",
                name,
                &at(32, y + 22, 340, 28, &[("TextHint", text(hint))]),
            );
            set(app, l, "FocusControl", Value::Ref(Some(e)));
        };
    let c = card(app, "AccountCard", "Account");
    field(app, c, "NameEdit", 8, "&Your name", "Ada Lovelace");
    field(app, c, "EmailEdit", 76, "&Email address", "ada@example.com");
    label(
        app,
        f,
        c,
        "AccountNote",
        32,
        148,
        "Used for the authors of Cargo.toml; nothing is sent anywhere.",
        &quiet(),
    );
    let c = card(app, "ProjectCard", "Project");
    field(app, c, "ProjectEdit", 8, "Project &name", "my-app");
    field(app, c, "FolderEdit", 76, "&Location", "");
    add(
        app,
        f,
        c,
        "Button",
        "BrowseButton",
        &at(
            380,
            98,
            96,
            28,
            &[
                ("Caption", text("B&rowse...")),
                ("OnClick", event("BrowseButtonClick")),
            ],
        ),
    );
    label(
        app,
        f,
        c,
        "ProjectNote",
        32,
        148,
        "Lower-case letters, digits and dashes; the folder is made for you.",
        &quiet(),
    );
    let c = card(app, "OptionsCard", "Options");
    add(
        app,
        f,
        c,
        "RadioGroup",
        "KindGroup",
        &at(
            32,
            8,
            444,
            112,
            &[
                ("Caption", text("Kind of project")),
                (
                    "Items",
                    lines(&["Desktop application", "Library", "Command-line tool"]),
                ),
                ("ItemIndex", int(0)),
            ],
        ),
    );
    add(
        app,
        f,
        c,
        "CheckBox",
        "GitCheck",
        &at(
            32,
            136,
            300,
            22,
            &[
                ("Caption", text("Make a &Git repository")),
                ("Checked", bool(true)),
            ],
        ),
    );
    add(
        app,
        f,
        c,
        "CheckBox",
        "ReadmeCheck",
        &at(
            32,
            164,
            300,
            22,
            &[("Caption", text("Add a &README")), ("Checked", bool(true))],
        ),
    );
    add(
        app,
        f,
        c,
        "CheckBox",
        "TestsCheck",
        &at(32, 192, 300, 22, &[("Caption", text("Add &tests"))]),
    );
    let c = card(app, "SummaryCard", "Summary");
    add(
        app,
        f,
        c,
        "Memo",
        "SummaryMemo",
        &at(
            32,
            8,
            444,
            200,
            &[
                ("ReadOnly", bool(true)),
                ("ScrollBars", ident("ssAutoVertical")),
            ],
        ),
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
        "wizard_dialog",
        "",
        &[
            (
                "FormCreate",
                "let home = std::env::var(\"USERPROFILE\").or_else(|_| std::env::var(\"HOME\")).unwrap_or_default();\nself.FolderEdit().set_text(&format!(\"{home}{}Projects\", std::path::MAIN_SEPARATOR));\nself.go_to(0, true);",
            ),
            (
                "BackButtonClick",
                "let at = self.step();\nif at > 0 {\n    self.go_to(at - 1, false);\n}",
            ),
            (
                "NextButtonClick",
                "let at = self.step();\nif let Err((why, field)) = self.check(at) {\n    self.show_error(at, &why, field);\n    return;\n}\nif at + 1 < STEPS.len() {\n    self.go_to(at + 1, true);\n    return;\n}\n// Finish: the answers for `WizardDialog::run`.\nlet answers = self.answers();\nRESULT.with(|r| *r.borrow_mut() = Some(answers));\nlet form = self.controls().form;\nif let Some(f) = self.form_mut(form) {\n    f.set_modal_result(ModalResult::Ok);\n}",
            ),
            (
                "CancelButtonClick",
                "let form = self.controls().form;\nif let Some(f) = self.form_mut(form) {\n    f.set_modal_result(ModalResult::Cancel);\n}",
            ),
            (
                "StepsStepClick",
                "// Back to a step done (the stepper allows only those).\nargs.allow = false;\nif let Ok(i) = usize::try_from(args.index) {\n    let at = self.step();\n    self.go_to(i, i > at);\n}",
            ),
            (
                "BrowseButtonClick",
                "let d = self.controls().SelectDirectoryDialog1;\nif self.with_taken_as::<ccl::dialogs::SelectDirectoryDialog, _>(d, |app, x| x.execute(app)).unwrap_or(false) {\n    let dir = self.SelectDirectoryDialog1().file_name().to_string();\n    self.FolderEdit().set_text(&dir);\n}",
            ),
        ],
        WIZARD_HELPERS,
        false,
    )
}

const WIZARD_HELPERS: &str = r#"
/// The steps: the title of each page and the line under it.
const STEPS: [(&str, &str); 4] = [
    ("Account", "Tell us who you are: the project's files will carry your name."),
    ("Project", "Name the project and choose where it goes."),
    ("Options", "Choose what the project starts with."),
    ("Summary", "Check your answers, then click Finish."),
];

/// What the wizard asked, as `WizardDialog::run` hands it back.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WizardAnswers {
    pub name: String,
    pub email: String,
    pub project: String,
    pub folder: String,
    /// `Desktop application`, `Library` or `Command-line tool`.
    pub kind: String,
    pub git: bool,
    pub readme: bool,
    pub tests: bool,
}

thread_local! {
    /// The answers of the last wizard finished.
    static RESULT: std::cell::RefCell<Option<WizardAnswers>> = const { std::cell::RefCell::new(None) };
}

// Not handlers: the form's own methods.
#[allow(dead_code)]
impl WizardDialog {
    /// Runs the wizard: the answers, or `None` when it was canceled.
    pub fn run(app: &mut App) -> Option<WizardAnswers> {
        RESULT.with(|r| r.borrow_mut().take());
        let id = WizardDialog::create(app)?;
        let ok = app.show_modal(id) == ModalResult::Ok;
        app.destroy(id);
        RESULT.with(|r| r.borrow_mut().take()).filter(|_| ok)
    }

    fn step(&mut self) -> usize {
        usize::try_from(self.Pages().active_card_index()).unwrap_or(0)
    }

    /// Why step `i` cannot be left yet, and the control to fix.
    fn check(&mut self, i: usize) -> Result<(), (String, ComponentId)> {
        let c = self.controls();
        match i {
            0 => {
                let name = self.NameEdit().text().trim().to_string();
                if name.is_empty() {
                    return Err(("Enter your name.".into(), c.NameEdit.id()));
                }
                let email = self.EmailEdit().text().trim().to_string();
                let valid = email.split_once('@').is_some_and(|(user, host)| !user.is_empty() && host.contains('.') && !host.starts_with('.') && !host.ends_with('.'));
                if !valid {
                    return Err(("Enter an email address like ada@example.com.".into(), c.EmailEdit.id()));
                }
            }
            1 => {
                let project = self.ProjectEdit().text().trim().to_string();
                let ok = !project.is_empty() && project.chars().all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-' || ch == '_') && project.starts_with(|ch: char| ch.is_ascii_lowercase());
                if !ok {
                    return Err(("A project name starts with a letter and has only lower-case letters, digits and dashes.".into(), c.ProjectEdit.id()));
                }
                if self.FolderEdit().text().trim().is_empty() {
                    return Err(("Choose where the project goes.".into(), c.FolderEdit.id()));
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Step `i` cannot be left: why, in the button bar and the rail.
    fn show_error(&mut self, i: usize, why: &str, field: ComponentId) {
        self.ErrorLabel().set_caption(why);
        // Red that reads on the light and the dark styles.
        let red = ccl::styles::pick(Color::Rgb(0xC4, 0x2B, 0x1C), Color::Rgb(0xFF, 0x99, 0xA4));
        let label = self.controls().ErrorLabel.id();
        if let Some(c) = self.control_mut(label) {
            let font = Font { color: red, ..c.ctl().font().clone() };
            c.ctl_mut().set_font(font);
        }
        if let Some(s) = self.Steps().steps_mut().get_mut(i) {
            s.state = ccl::stepper::StepState::Error;
        }
        self.Steps().ctl.invalidate();
        self.set_focus(field);
    }

    /// Shows step `i`, sliding in from the right (`forward`) or the left.
    fn go_to(&mut self, i: usize, forward: bool) {
        let pages = self.controls().Pages;
        self.Pages().set_transition(if forward { ccl::transition::Transition::SlideLeft } else { ccl::transition::Transition::SlideRight });
        self.with_taken_as::<ccl::cardpanel::CardPanel, _>(pages, |app, p| p.select_index(app, i));
        let steps = self.Steps();
        for s in steps.steps_mut().iter_mut() {
            s.state = ccl::stepper::StepState::Auto;
        }
        steps.set_current_step(i as i32);
        let (title, subtitle) = STEPS[i];
        self.TitleLabel().set_caption(title);
        self.SubtitleLabel().set_caption(subtitle);
        self.ErrorLabel().set_caption("");
        self.BackButton().ctl.set_enabled(i > 0);
        self.NextButton().ctl.set_caption(if i + 1 == STEPS.len() { "&Finish" } else { "&Next >" });
        if i + 1 == STEPS.len() {
            let a = self.answers();
            let yes = |b: bool| if b { "yes" } else { "no" };
            let summary = format!(
                "Name: {}\r\nEmail: {}\r\nProject: {}\r\nLocation: {}\r\nKind: {}\r\nGit repository: {}\r\nREADME: {}\r\nTests: {}",
                a.name, a.email, a.project, a.folder, a.kind, yes(a.git), yes(a.readme), yes(a.tests)
            );
            self.SummaryMemo().set_text(&summary);
        }
        // The first field of the page has the focus.
        let c = self.controls();
        let first = [c.NameEdit.id(), c.ProjectEdit.id(), c.KindGroup.id(), c.NextButton.id()][i.min(3)];
        self.set_focus(first);
    }

    fn answers(&mut self) -> WizardAnswers {
        let kind = {
            let g = self.KindGroup();
            g.items().get(usize::try_from(g.item_index()).unwrap_or(0)).unwrap_or_default().to_string()
        };
        WizardAnswers {
            name: self.NameEdit().text().trim().to_string(),
            email: self.EmailEdit().text().trim().to_string(),
            project: self.ProjectEdit().text().trim().to_string(),
            folder: self.FolderEdit().text().trim().to_string(),
            kind,
            git: self.GitCheck().checked(),
            readme: self.ReadmeCheck().checked(),
            tests: self.TestsCheck().checked(),
        }
    }
}
"#;

// ---- Settings Dialog --------------------------------------------------------------

fn settings_dialog(info: &ProjectInfo) -> std::io::Result<UnitFiles> {
    let (mut app, f) = form(
        "SettingsDialog",
        "Settings",
        780,
        540,
        &[
            ("BorderStyle", ident("bsDialog")),
            ("Position", ident("poMainFormCenter")),
            ("Color", ident("clWindow")),
            ("OnCreate", event("FormCreate")),
        ],
    );
    let app = &mut app;
    add(
        app,
        f,
        f,
        "AppSettings",
        "AppSettings1",
        &[
            ("Format", ident("sfJson")),
            ("Version", text(&info.version)),
        ],
    );
    let bar = add(
        app,
        f,
        f,
        "Panel",
        "ButtonBar",
        &plain_panel(&[("Align", ident("alBottom")), ("Height", int(60))]),
    );
    add(
        app,
        f,
        f,
        "Bevel",
        "ButtonDivider",
        &[
            ("Align", ident("alBottom")),
            ("Height", int(1)),
            ("Shape", ident("bsTopLine")),
        ],
    );
    let right = ("Anchors", set_of(&["akTop", "akRight"]));
    add(
        app,
        f,
        bar,
        "Button",
        "OkButton",
        &at(
            452,
            14,
            96,
            32,
            &[
                ("Caption", text("OK")),
                ("Default", bool(true)),
                ("OnClick", event("OkButtonClick")),
                right.clone(),
            ],
        ),
    );
    add(
        app,
        f,
        bar,
        "Button",
        "CancelButton",
        &at(
            556,
            14,
            96,
            32,
            &[
                ("Caption", text("Cancel")),
                ("Cancel", bool(true)),
                ("ModalResult", ident("mrCancel")),
                right.clone(),
            ],
        ),
    );
    add(
        app,
        f,
        bar,
        "Button",
        "ApplyButton",
        &at(
            660,
            14,
            96,
            32,
            &[
                ("Caption", text("&Apply")),
                ("OnClick", event("ApplyButtonClick")),
                right.clone(),
            ],
        ),
    );
    let nav = add(
        app,
        f,
        f,
        "Panel",
        "NavPanel",
        &plain_panel(&[
            ("Align", ident("alLeft")),
            ("Width", int(212)),
            ("Color", ident("clWindow")),
            ("ParentColor", bool(false)),
        ]),
    );
    add(
        app,
        f,
        f,
        "Bevel",
        "NavDivider",
        &[
            ("Align", ident("alLeft")),
            ("Width", int(1)),
            ("Shape", ident("bsLeftLine")),
        ],
    );
    let area = add(
        app,
        f,
        f,
        "Panel",
        "PageArea",
        &plain_panel(&[
            ("Align", ident("alClient")),
            ("Color", ident("clWindow")),
            ("ParentColor", bool(false)),
        ]),
    );
    let header = add(
        app,
        f,
        area,
        "Panel",
        "HeaderPanel",
        &plain_panel(&[("Align", ident("alTop")), ("Height", int(68))]),
    );
    label(app, f, header, "PageTitle", 28, 22, "General", &heading(15));
    let pages = add(
        app,
        f,
        area,
        "PageList",
        "Pages",
        &[
            ("Align", ident("alClient")),
            ("Transition", ident("ttFade")),
            ("TransitionDuration", int(150)),
            ("OnChange", event("PagesChange")),
        ],
    );
    let tree = add(
        app,
        f,
        nav,
        "TreeView",
        "CategoryTree",
        &[
            ("Align", ident("alClient")),
            ("BorderSpacing.Around", int(10)),
            ("Color", ident("clWindow")),
            ("ParentColor", bool(false)),
            ("ShowLines", bool(false)),
            ("ShowButtons", bool(false)),
            ("RowSelect", bool(true)),
            ("HotTrack", bool(true)),
            ("ItemHeight", int(32)),
            ("ReadOnly", bool(true)),
            ("HideSelection", bool(false)),
            (
                "Items",
                lines(&["General", "Appearance", "Notifications", "Advanced"]),
            ),
            ("OnChange", event("CategoryTreeChange")),
        ],
    );
    let card = |app: &mut App, name: &str, caption: &str| {
        add(app, f, pages, "Card", name, &[("Caption", text(caption))])
    };
    // A setting: its label, and its control at the right.
    let row =
        |app: &mut App, parent: ComponentId, name: &str, y: i64, caption: &str, note: &str| {
            label(app, f, parent, &format!("{name}Label"), 28, y, caption, &[]);
            if !note.is_empty() {
                label(
                    app,
                    f,
                    parent,
                    &format!("{name}Note"),
                    28,
                    y + 20,
                    note,
                    &quiet(),
                );
            }
        };
    let switch = |app: &mut App, parent: ComponentId, name: &str, y: i64| {
        add(
            app,
            f,
            parent,
            "ToggleSwitch",
            name,
            &at(420, y, 100, 24, &[]),
        )
    };
    let c = card(app, "GeneralPage", "General");
    row(
        app,
        c,
        "OpenLast",
        4,
        "Open the last file at start-up",
        "Pick up where you left off.",
    );
    switch(app, c, "OpenLastSwitch", 8);
    row(
        app,
        c,
        "Updates",
        60,
        "Check for updates",
        "Once a day, in the background.",
    );
    switch(app, c, "UpdatesSwitch", 64);
    row(
        app,
        c,
        "Language",
        116,
        "Language",
        "Takes effect when the program starts again.",
    );
    add(
        app,
        f,
        c,
        "ComboBox",
        "LanguageCombo",
        &at(
            380,
            116,
            140,
            28,
            &[
                ("Style", ident("csDropDownList")),
                (
                    "Items",
                    lines(&[
                        "English",
                        "Deutsch",
                        "Fran\u{e7}ais",
                        "Espa\u{f1}ol",
                        "Italiano",
                    ]),
                ),
                ("ItemIndex", int(0)),
            ],
        ),
    );
    let c = card(app, "AppearancePage", "Appearance");
    add(
        app,
        f,
        c,
        "RadioGroup",
        "ThemeGroup",
        &at(
            28,
            4,
            492,
            104,
            &[
                ("Caption", text("Theme")),
                ("Items", lines(&["Follow the system", "Light", "Dark"])),
                ("ItemIndex", int(0)),
            ],
        ),
    );
    row(app, c, "FontSize", 128, "Text size", "In points.");
    add(
        app,
        f,
        c,
        "SpinEdit",
        "FontSizeEdit",
        &at(
            440,
            128,
            80,
            28,
            &[
                ("MinValue", int(8)),
                ("MaxValue", int(24)),
                ("Value", int(10)),
            ],
        ),
    );
    row(
        app,
        c,
        "Compact",
        184,
        "Compact layout",
        "Less space between items.",
    );
    switch(app, c, "CompactSwitch", 188);
    let c = card(app, "NotificationsPage", "Notifications");
    row(
        app,
        c,
        "Notify",
        4,
        "Show notifications",
        "When long work is done.",
    );
    switch(app, c, "NotifySwitch", 8);
    row(
        app,
        c,
        "Sound",
        60,
        "Play a sound",
        "With each notification.",
    );
    switch(app, c, "SoundSwitch", 64);
    let c = card(app, "AdvancedPage", "Advanced");
    row(
        app,
        c,
        "LogLevel",
        4,
        "Log level",
        "How much the program writes to its log.",
    );
    add(
        app,
        f,
        c,
        "ComboBox",
        "LogLevelCombo",
        &at(
            380,
            4,
            140,
            28,
            &[
                ("Style", ident("csDropDownList")),
                (
                    "Items",
                    lines(&["Errors", "Warnings", "Information", "Debug"]),
                ),
                ("ItemIndex", int(1)),
            ],
        ),
    );
    row(
        app,
        c,
        "Reset",
        60,
        "Reset all settings",
        "Back to how the program came.",
    );
    add(
        app,
        f,
        c,
        "Button",
        "ResetButton",
        &at(
            400,
            60,
            120,
            30,
            &[
                ("Caption", text("&Reset...")),
                ("OnClick", event("ResetButtonClick")),
            ],
        ),
    );
    label(
        app,
        f,
        c,
        "FileLabel",
        28,
        124,
        "",
        &[("Font.Color", ident("clGrayText")), ("Font.Size", int(8))],
    );
    let _ = tree;
    set(
        app,
        pages,
        "ActivePage",
        Value::Ref(app.find_component(f, "GeneralPage")),
    );
    unit(
        app,
        f,
        "settings_dialog",
        "use ccl::binding::{shared, Shared};\nuse ccl::settings::AppSettings;\nuse ccl::toggleswitch::ToggleSwitchState;\n",
        &[
            (
                "FormCreate",
                "// The settings, read from the user's configuration folder.\nlet s = self.controls().AppSettings1;\nself.with_taken_as::<AppSettings, _>(s, |app, st| st.attach(app, Self::prefs()));\nlet file = self.AppSettings1().file_path().display().to_string();\nself.FileLabel().set_caption(format!(\"Kept in {file}\"));\nlet tree = self.CategoryTree();\nlet first = tree.items().roots().first().copied();\ntree.set_selected(first);\nself.load_controls();",
            ),
            (
                "PagesChange",
                "let page = self.Pages().active_page();\nlet caption = page.and_then(|p| self.control(p)).map(|c| c.ctl().caption().to_string()).unwrap_or_default();\nself.PageTitle().set_caption(caption);",
            ),
            (
                "CategoryTreeChange",
                "// The page of the category (the tree lists the pages in their order).\nlet tree = self.CategoryTree();\nlet i = tree.selected().and_then(|n| tree.items().absolute_index(n));\nif let Some(i) = i {\n    let pages = self.controls().Pages;\n    self.with_taken_as::<ccl::pagelist::PageList, _>(pages, |app, p| p.select_index(app, i));\n}",
            ),
            (
                "OkButtonClick",
                "self.store_controls();\nlet form = self.controls().form;\nif let Some(f) = self.form_mut(form) {\n    f.set_modal_result(ModalResult::Ok);\n}",
            ),
            ("ApplyButtonClick", "self.store_controls();"),
            (
                "ResetButtonClick",
                "let sure = self.message_dlg(\"Settings\", \"Put every setting back as the program came?\", MsgDlgType::Confirmation, MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No])) == ModalResult::Yes;\nif sure {\n    let s = self.controls().AppSettings1;\n    self.with_taken_as::<AppSettings, _>(s, |app, st| st.reset(app));\n    self.load_controls();\n    let theme = Self::prefs().borrow().theme();\n    apply_theme(self, &theme);\n}",
            ),
        ],
        SETTINGS_HELPERS,
        false,
    )
}

const SETTINGS_HELPERS: &str = r#"
ccl::observable! {
    /// The program's settings: read and written through `prefs()` anywhere
    /// in the program (`SettingsDialog::prefs().borrow().font_size()`),
    /// saved by the dialog's `AppSettings1` when they change.
    #[derive(Debug, Clone, PartialEq)]
    pub struct Prefs {
        open_last, set_open_last: bool => OpenLast: Bool;
        check_updates, set_check_updates: bool => CheckUpdates: Bool;
        language, set_language: String => Language: Str;
        theme, set_theme: String => Theme: Str;
        font_size, set_font_size: i64 => FontSize: Int;
        compact, set_compact: bool => Compact: Bool;
        notifications, set_notifications: bool => Notifications: Bool;
        sound, set_sound: bool => Sound: Bool;
        log_level, set_log_level: String => LogLevel: Str;
    }
}

impl Default for Prefs {
    /// How the program comes (and what Reset goes back to).
    fn default() -> Self {
        Prefs {
            open_last: true,
            check_updates: true,
            language: "English".into(),
            theme: "Follow the system".into(),
            font_size: 10,
            compact: false,
            notifications: true,
            sound: false,
            log_level: "Warnings".into(),
            notifier: Default::default(),
        }
    }
}

thread_local! {
    static PREFS: Shared<Prefs> = shared(Prefs::default());
}

/// Sets the style of `theme` (`Follow the system`, `Light`, `Dark`).
pub fn apply_theme(app: &mut App, theme: &str) {
    let dark = ["Windows11 Dark", "Adwaita Dark"].into_iter().find(|s| ccl::styles::StyleManager::is_registered(s));
    match theme {
        "Light" => {
            app.set_style(ccl::styles::NATIVE);
        }
        "Dark" => {
            let name = match dark {
                Some(d) => d.to_string(),
                None => {
                    let st = ccl::styles::builtin_dark();
                    let name = st.name.clone();
                    app.register_style(st);
                    name
                }
            };
            app.set_style(&name);
        }
        _ => {
            app.set_style(ccl::styles::SYSTEM);
        }
    }
}

/// The text of combo box or radio group item `i` of `items`.
fn item(items: &ccl::strings::Strings, i: i32) -> String {
    usize::try_from(i).ok().and_then(|i| items.get(i)).unwrap_or_default().to_string()
}

/// Where `text` is in `items` (0 when it is not).
fn index_of(items: &ccl::strings::Strings, text: &str) -> i32 {
    (0..items.count()).find(|i| items.get(*i) == Some(text)).map_or(0, |i| i as i32)
}

// Not handlers: what the program calls, and the form's own methods.
#[allow(dead_code)]
impl SettingsDialog {
    /// The settings (shared: the same object everywhere in the program).
    pub fn prefs() -> Shared<Prefs> {
        PREFS.with(Clone::clone)
    }

    /// Shows the dialog; whether OK closed it.
    pub fn show_settings(app: &mut App) -> bool {
        let Some(id) = SettingsDialog::create(app) else { return false };
        let ok = app.show_modal(id) == ModalResult::Ok;
        app.destroy(id);
        ok
    }

    /// The controls show the settings.
    fn load_controls(&mut self) {
        let p = Self::prefs().borrow().clone();
        let on = |b: bool| if b { ToggleSwitchState::On } else { ToggleSwitchState::Off };
        self.OpenLastSwitch().set_state(on(p.open_last()));
        self.UpdatesSwitch().set_state(on(p.check_updates()));
        let i = index_of(self.LanguageCombo().items(), &p.language());
        self.LanguageCombo().set_item_index(i);
        let i = index_of(self.ThemeGroup().items(), &p.theme());
        self.ThemeGroup().set_item_index(i);
        self.FontSizeEdit().set_value(p.font_size());
        self.CompactSwitch().set_state(on(p.compact()));
        self.NotifySwitch().set_state(on(p.notifications()));
        self.SoundSwitch().set_state(on(p.sound()));
        let i = index_of(self.LogLevelCombo().items(), &p.log_level());
        self.LogLevelCombo().set_item_index(i);
    }

    /// The settings take the controls' values (saved at the next idle)
    /// and the theme applies.
    fn store_controls(&mut self) {
        let is_on = |s: ToggleSwitchState| s == ToggleSwitchState::On;
        let open_last = is_on(self.OpenLastSwitch().state());
        let check_updates = is_on(self.UpdatesSwitch().state());
        let language = { let c = self.LanguageCombo(); item(c.items(), c.item_index()) };
        let theme = { let g = self.ThemeGroup(); item(g.items(), g.item_index()) };
        let font_size = self.FontSizeEdit().value();
        let compact = is_on(self.CompactSwitch().state());
        let notifications = is_on(self.NotifySwitch().state());
        let sound = is_on(self.SoundSwitch().state());
        let log_level = { let c = self.LogLevelCombo(); item(c.items(), c.item_index()) };
        {
            let prefs = Self::prefs();
            let mut p = prefs.borrow_mut();
            p.set_open_last(open_last);
            p.set_check_updates(check_updates);
            p.set_language(language);
            p.set_theme(theme.clone());
            p.set_font_size(font_size);
            p.set_compact(compact);
            p.set_notifications(notifications);
            p.set_sound(sound);
            p.set_log_level(log_level);
        }
        apply_theme(self, &theme);
    }
}
"#;

// ---- Modern Main Window ----------------------------------------------------------

fn main_window(info: &ProjectInfo) -> std::io::Result<UnitFiles> {
    let (mut app, f) = form(
        "MainForm",
        &info.title,
        1040,
        660,
        &[
            ("Position", ident("poScreenCenter")),
            ("Backdrop", ident("bdMica")),
            ("TitleBarTheme", ident("tbSystem")),
            ("OnCreate", event("FormCreate")),
        ],
    );
    let app = &mut app;
    // The command bar.
    let bar = add(
        app,
        f,
        f,
        "ToolBar",
        "CommandBar",
        &[
            ("Align", ident("alTop")),
            ("Height", int(42)),
            ("Flat", bool(true)),
            ("ShowCaptions", bool(true)),
            ("List", bool(true)),
            ("ButtonHeight", int(34)),
            ("Indent", int(8)),
        ],
    );
    for (name, caption, icon) in [
        ("NewButton", "New", "file-plus"),
        ("OpenButton", "Open", "folder-open"),
        ("SaveButton", "Save", "save"),
        ("Separator1", "", ""),
        ("ShareButton", "Share", "share-2"),
        ("RefreshButton", "Refresh", "refresh-cw"),
    ] {
        let mut p: Vec<(&str, Value)> = vec![("Caption", text(caption))];
        if icon.is_empty() {
            p.push(("Style", ident("tbsSeparator")));
        } else {
            p.push(("IconName", text(icon)));
            p.push(("OnClick", event(&format!("{name}Click"))));
        }
        add(app, f, bar, "ToolButton", name, &p);
    }
    let status = add(app, f, f, "StatusBar", "StatusBar1", &[]);
    if let Some(s) = app.get_mut::<ccl::comctrls::StatusBar>(status) {
        s.add_panel(420);
        s.add_panel(200);
        for (i, t) in ["Ready", "Follows the system theme"]
            .into_iter()
            .enumerate()
        {
            if let Some(p) = s.panels_mut().get_mut(i) {
                p.text = t.to_string();
            }
        }
    }
    // The navigation pane.
    let nav = add(
        app,
        f,
        f,
        "SplitView",
        "NavPane",
        &[
            ("Align", ident("alLeft")),
            ("Opened", bool(true)),
            ("OpenedWidth", int(220)),
            ("CompactWidth", int(52)),
            ("CloseStyle", ident("svcCompact")),
            ("DisplayMode", ident("svmDocked")),
            ("UseAnimation", bool(true)),
            ("Color", ident("clBtnFace")),
        ],
    );
    let nav_button =
        |app: &mut App, name: &str, caption: &str, icon: &str, align: &str, group: bool| {
            let mut p: Vec<(&str, Value)> = vec![
                ("Align", ident(align)),
                ("Height", int(40)),
                ("BorderSpacing.Left", int(6)),
                ("BorderSpacing.Right", int(6)),
                ("BorderSpacing.Top", int(2)),
                ("Caption", text(caption)),
                ("IconName", text(icon)),
                ("Flat", bool(true)),
                ("Layout", ident("blGlyphLeft")),
                ("Margin", int(12)),
                ("Spacing", int(14)),
                ("OnClick", event(&format!("{name}Click"))),
            ];
            if group {
                p.push(("GroupIndex", int(1)));
            }
            add(app, f, nav, "SpeedButton", name, &p)
        };
    // Top-aligned controls stack downwards, bottom-aligned upwards.
    nav_button(app, "MenuButton", "", "menu", "alTop", false);
    let home = nav_button(app, "HomeButton", "Home", "house", "alTop", true);
    set(app, home, "Down", bool(true));
    nav_button(
        app,
        "DocumentsButton",
        "Documents",
        "file-text",
        "alTop",
        true,
    );
    nav_button(
        app,
        "ReportsButton",
        "Reports",
        "chart-column",
        "alTop",
        true,
    );
    nav_button(app, "AboutButton", "About", "info", "alBottom", false);
    nav_button(
        app,
        "SettingsButton",
        "Settings",
        "settings",
        "alBottom",
        false,
    );
    // The pages.
    let content = add(
        app,
        f,
        f,
        "CardPanel",
        "Content",
        &[
            ("Align", ident("alClient")),
            ("Transition", ident("ttFade")),
            ("TransitionDuration", int(160)),
            ("Color", ident("clWindow")),
            ("ParentColor", bool(false)),
        ],
    );
    let card = |app: &mut App, name: &str, caption: &str| {
        add(app, f, content, "Card", name, &[("Caption", text(caption))])
    };
    let c = card(app, "HomeCard", "Home");
    label(
        app,
        f,
        c,
        "HeadingLabel",
        36,
        28,
        &format!("Welcome to {}", info.title),
        &heading(20),
    );
    label(
        app,
        f,
        c,
        "SubheadingLabel",
        36,
        74,
        "Pick up where you left off, or start something new.",
        &quiet(),
    );
    for (i, (name, caption, icon, handler)) in [
        (
            "QuickNewButton",
            "New document",
            "file-plus",
            "NewButtonClick",
        ),
        (
            "QuickOpenButton",
            "Open...",
            "folder-open",
            "OpenButtonClick",
        ),
        (
            "QuickSettingsButton",
            "Settings",
            "settings",
            "SettingsButtonClick",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        add(
            app,
            f,
            c,
            "Button",
            name,
            &at(
                36 + i as i64 * 176,
                112,
                164,
                36,
                &[
                    ("Caption", text(caption)),
                    ("IconName", text(icon)),
                    ("OnClick", event(handler)),
                ],
            ),
        );
    }
    label(app, f, c, "RecentLabel", 36, 176, "Recent", &heading(11));
    let recent = add(
        app,
        f,
        c,
        "ListView",
        "RecentList",
        &at(
            36,
            204,
            700,
            300,
            &[
                ("ViewStyle", ident("vsReport")),
                ("ReadOnly", bool(true)),
                ("RowSelect", bool(true)),
                (
                    "Anchors",
                    set_of(&["akLeft", "akTop", "akRight", "akBottom"]),
                ),
                ("OnDblClick", event("RecentListDblClick")),
            ],
        ),
    );
    if let Some(l) = app.get_mut::<ccl::comctrls::ListView>(recent) {
        l.add_column("Name", 300);
        l.add_column("Modified", 160);
        l.add_column("Location", 220);
    }
    set(
        app,
        recent,
        "Items",
        lines(&[
            "Quarterly report.txt\tToday, 09:41\tDocuments",
            "Roadmap.md\tYesterday\tDocuments\\Planning",
            "Budget 2026.csv\tMonday\tDocuments\\Finance",
            "Notes.txt\tLast week\tDesktop",
        ]),
    );
    let c = card(app, "DocumentsCard", "Documents");
    add(
        app,
        f,
        c,
        "EmptyState",
        "DocumentsEmpty",
        &[
            ("Align", ident("alClient")),
            ("IconName", text("folder-open")),
            ("IconSize", int(48)),
            ("Title", text("No documents yet")),
            ("Text", text("Documents you make or open show here.")),
            ("ActionCaption", text("New document")),
            ("OnAction", event("DocumentsEmptyAction")),
        ],
    );
    let c = card(app, "ReportsCard", "Reports");
    add(
        app,
        f,
        c,
        "EmptyState",
        "ReportsEmpty",
        &[
            ("Align", ident("alClient")),
            ("IconName", text("chart-column")),
            ("IconSize", int(48)),
            ("Title", text("Reports")),
            (
                "Text",
                text("Charts and summaries of your data will show here."),
            ),
        ],
    );
    set(
        app,
        content,
        "ActiveCard",
        Value::Ref(app.find_component(f, "HomeCard")),
    );
    let mut u = unit(
        app,
        f,
        "main_form",
        "use crate::about_box::AboutBox;\nuse crate::settings_dialog::SettingsDialog;\n",
        &[
            (
                "FormCreate",
                "self.set_status(\"Ready\");\nself.show_theme();\n// The theme the user chose in Settings (Follow the system at first).\nlet theme = SettingsDialog::prefs().borrow().theme();\nif theme != \"Follow the system\" {\n    crate::settings_dialog::apply_theme(self, &theme);\n    self.show_theme();\n}",
            ),
            (
                "NewButtonClick",
                "self.set_status(\"New document (your code here).\");",
            ),
            (
                "OpenButtonClick",
                "self.set_status(\"Open (your code here).\");",
            ),
            ("SaveButtonClick", "self.set_status(\"Saved.\");"),
            (
                "ShareButtonClick",
                "self.set_status(\"Share (your code here).\");",
            ),
            ("RefreshButtonClick", "self.set_status(\"Up to date.\");"),
            (
                "MenuButtonClick",
                "// The pane collapses to its icons, or opens again.\nlet open = self.NavPane().opened();\nlet pane = self.controls().NavPane;\nself.with_taken_as::<ccl::splitview::SplitView, _>(pane, |app, s| if open { s.close(app) } else { s.open(app) });",
            ),
            ("HomeButtonClick", "self.show_page(0);"),
            ("DocumentsButtonClick", "self.show_page(1);"),
            ("ReportsButtonClick", "self.show_page(2);"),
            (
                "SettingsButtonClick",
                "if SettingsDialog::show_settings(self) {\n    self.show_theme();\n    self.set_status(\"Settings saved.\");\n}",
            ),
            ("AboutButtonClick", "AboutBox::show_about(self);"),
            (
                "RecentListDblClick",
                "if let Some(i) = self.RecentList().selected() {\n    let name = self.RecentList().items()[i].caption.clone();\n    self.set_status(&format!(\"Open {name} (your code here).\"));\n}",
            ),
            (
                "DocumentsEmptyAction",
                "self.set_status(\"New document (your code here).\");",
            ),
        ],
        MAIN_WINDOW_HELPERS,
        true,
    )?;
    u.code = fill(&u.code, info);
    Ok(u)
}

const MAIN_WINDOW_HELPERS: &str = r#"
// Not handlers: the form's own methods.
impl MainForm {
    /// Shows page `i` (Home, Documents, Reports) and marks its button.
    fn show_page(&mut self, i: usize) {
        let content = self.controls().Content;
        self.with_taken_as::<ccl::cardpanel::CardPanel, _>(content, |app, p| p.select_index(app, i));
        let c = self.controls();
        let button = [c.HomeButton, c.DocumentsButton, c.ReportsButton][i.min(2)];
        if let Some(b) = self.get_mut::<ccl::buttons::SpeedButton>(button) {
            b.set_down(true);
        }
        let title = ["Home", "Documents", "Reports"][i.min(2)];
        self.set_status(title);
    }

    /// The first panel of the status bar.
    fn set_status(&mut self, text: &str) {
        if let Some(p) = self.StatusBar1().panels_mut().get_mut(0) {
            p.text = text.to_string();
        }
        self.StatusBar1().ctl.invalidate();
    }

    /// The second panel: light or dark.
    fn show_theme(&mut self) {
        let text = if ccl::styles::is_dark() { "Dark theme" } else { "Light theme" };
        if let Some(p) = self.StatusBar1().panels_mut().get_mut(1) {
            p.text = text.to_string();
        }
        self.StatusBar1().ctl.invalidate();
    }
}
"#;
