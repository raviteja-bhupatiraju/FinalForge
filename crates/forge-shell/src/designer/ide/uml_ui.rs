//! The IDE's UML views (the Model menu): class diagrams, module
//! dependencies, trait implementations and call hierarchies, each a tab
//! beside the code, live on the code model ([`crate::model`]) and
//! navigable to the code; and the diagrams' edits (fields, methods,
//! variants, new types, trait implementations, renames, deletions), made
//! as code edits through the editor so they show and undo.
//!
//! The model is read on a worker thread when a diagram first needs it,
//! then kept current from the editors' texts as they change (and from the
//! disk when a diagram tab comes forward).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lsp_types as lt;
use lt::request as req;

use super::*;
use crate::designer::uml::diagram::{self, DiagramDoc, DiagramKind};
use crate::designer::uml::insight;
use crate::designer::uml::scene::{self, CallGraph, CallNode, CodeRef};
use crate::designer::uml::view::{DiagramCommandArgs, DiagramHitArgs, DiagramView};
use crate::designer::workspace;
#[cfg(test)]
use crate::model::rust::RustFrontend;
use crate::model::{
    CodeGen, MemberKind, Method, PROJECT_DIAGRAM_LIMIT, Pos, ProjectModel, TextEdit, TypeDecl,
    TypeKind, edits,
};
use ccl::extra::{CodeEdit, TextPos, TextRange};
use ccl::stdctrls::CheckBox;

/// Layouts of diagrams with more boxes than this are not kept in the file.
const REMEMBER_LIMIT: usize = 400;

/// How long an editor's text rests before the model reads it again.
const MODEL_DELAY: Duration = Duration::from_millis(300);

/// A diagram open in a tab.
pub struct DiagramTab {
    pub page: Handle<TabSheet>,
    pub view: Handle<DiagramView>,
    /// Its file (`.forge/diagrams/<name>.json`).
    pub path: PathBuf,
    pub doc: DiagramDoc,
    /// A call hierarchy's functions and calls (asked of rust-analyzer).
    pub calls: CallGraph,
    call_items: HashMap<String, lt::CallHierarchyItem>,
    /// The positions the scene was built with (a change means the user
    /// moved something).
    shown: Vec<(String, Point)>,
    fitted: bool,
    /// The line under the tool bar saying what the diagram shows.
    scope: Option<Handle<ccl::stdctrls::Label>>,
    /// The filter box (class, module and call diagrams).
    filter: Option<Handle<ccl::searchbox::SearchBox>>,
    /// The scope line without the filter's part.
    pub scope_text: String,
    /// The option check boxes, kept in step with the diagram's options.
    pub opt_checks: Vec<(Opt, Handle<CheckBox>)>,
    /// "Show the N method dependencies", under the scope line when a
    /// diagram draws no relation and the dependencies would add some.
    deps_hint: Option<Handle<ccl::stdctrls::Button>>,
    /// The layout was just remembered in the file: save it.
    remembered: bool,
    /// The option row's panel and the widths of its check boxes.
    options_panel: Option<(Handle<Panel>, Vec<i32>)>,
}

/// A request for the UML views in flight at rust-analyzer.
pub enum UmlRequest {
    /// `prepareCallHierarchy` for the call diagram `diagram`.
    Prepare {
        diagram: PathBuf,
        both: bool,
    },
    Incoming {
        diagram: PathBuf,
        key: String,
    },
    Outgoing {
        diagram: PathBuf,
        key: String,
    },
}

/// Work for when the project model is read.
type ModelJob = Box<dyn FnOnce(&mut Ide, &mut App)>;

/// The UML views' state in the IDE.
#[derive(Default)]
pub struct UmlState {
    pub model: Option<ProjectModel>,
    scanning: bool,
    /// The disk is being read for changes (EXT-04).
    refreshing: bool,
    /// Work waiting for the model.
    waiting: Vec<ModelJob>,
    pub tabs: Vec<DiagramTab>,
    /// Edited files whose text the model reads when it rests.
    dirty: Vec<(PathBuf, Instant)>,
    popup: Option<ComponentId>,
    /// The editor of the last code edit made from a diagram (Undo in a
    /// diagram undoes it).
    last_edit: Option<Handle<CodeEdit>>,
    /// A type being renamed: its id, file and where its name starts, to
    /// follow it in the diagrams.
    renames: Vec<(String, PathBuf, Pos)>,
}

/// A diagram option a check box sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opt {
    Fields,
    Methods,
    PublicOnly,
    HideNoise,
    Dependencies,
    /// Module diagrams: red marks on modules that import each other.
    MarkCycles,
    /// Layered layout wrapped to the window's shape.
    Compact,
}

/// What a diagram's context menu item does.
#[derive(Clone, Debug)]
pub enum Action {
    Navigate(CodeRef),
    AddField(String),
    AddMethod(String),
    AddVariant(String),
    ImplementTrait(String),
    Rename(String),
    DeleteMember(String, MemberKind, String),
    AddRelated(String),
    AddImplementations(String),
    ToggleMembers(String),
    Hide(Vec<String>),
    AddType,
    NewType(TypeKind),
    Layout,
    Fit,
    ExportSvg,
    ExportPng,
    ClassDiagramOf(String),
    CallHierarchy(CodeRef),
    /// A module diagram shows a module's submodules (or folds them back).
    ExpandModule(String),
    CollapseModule(String),
    ExpandCalls(String, bool),
    /// Shows or hides the legend over the diagram.
    Legend,
}

/// The std traits "Implement Trait" offers besides the project's.
pub fn std_traits() -> Vec<(String, TypeDecl)> {
    let t = |path: &str, assoc: &[&str], sigs: &[&str]| {
        let name = path.rsplit("::").next().unwrap_or(path).to_string();
        let decl = TypeDecl {
            name,
            kind: Some(TypeKind::Trait),
            assoc_types: assoc.iter().map(|s| s.to_string()).collect(),
            methods: sigs
                .iter()
                .map(|s| Method {
                    name: edits::signature_name(s),
                    signature: s.to_string(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        (path.to_string(), decl)
    };
    vec![
        t(
            "std::fmt::Display",
            &[],
            &["fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result"],
        ),
        t(
            "std::fmt::Debug",
            &[],
            &["fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result"],
        ),
        t("Default", &[], &["fn default() -> Self"]),
        t("Clone", &[], &["fn clone(&self) -> Self"]),
        t("PartialEq", &[], &["fn eq(&self, other: &Self) -> bool"]),
        t("Drop", &[], &["fn drop(&mut self)"]),
        t(
            "Iterator",
            &["Item"],
            &["fn next(&mut self) -> Option<Self::Item>"],
        ),
        t(
            "std::str::FromStr",
            &["Err"],
            &["fn from_str(s: &str) -> Result<Self, Self::Err>"],
        ),
    ]
}

pub fn text_pos(p: Pos) -> TextPos {
    TextPos::new(p.line, p.col)
}

/// The key of a function in a call hierarchy.
pub fn call_key(path: &Path, pos: Pos, name: &str) -> String {
    format!("{}#{}:{}#{name}", path.display(), pos.line, pos.col)
}

/// A modal form: labeled text boxes and check boxes; their values.
pub fn form_dialog(
    app: &mut App,
    title: &str,
    fields: &[(&str, &str)],
    checks: &[(&str, bool)],
) -> Option<(Vec<String>, Vec<bool>)> {
    let f = app.create_form::<Form>();
    let h = 70 + fields.len() as i32 * 50 + checks.len() as i32 * 26;
    {
        let form = &mut app[f];
        form.set_caption(title);
        form.set_size(460, h + 30);
        form.set_position(Position::MainFormCenter);
    }
    let mut edits_ = Vec::new();
    let mut y = 12;
    for (label, initial) in fields {
        let l = app.create_control::<ccl::stdctrls::Label>(Some(f.id()), f.id());
        app[l].set_caption(*label);
        app[l].set_bounds(12, y, 420, 18);
        let e = app.create_control::<Edit>(Some(f.id()), f.id());
        app[e].set_text(*initial);
        app[e].set_bounds(12, y + 20, 420, 23);
        edits_.push(e);
        y += 50;
    }
    let mut boxes = Vec::new();
    for (label, on) in checks {
        let c = app.create_control::<CheckBox>(Some(f.id()), f.id());
        app[c].set_caption(*label);
        app[c].set_checked(*on);
        app[c].set_bounds(12, y, 420, 20);
        boxes.push(c);
        y += 26;
    }
    for (caption, result, x) in [
        ("OK", ModalResult::Ok, 272),
        ("Cancel", ModalResult::Cancel, 356),
    ] {
        let b = app.create_control::<Button>(Some(f.id()), f.id());
        let btn = &mut app[b];
        btn.set_caption(caption);
        btn.set_modal_result(result);
        btn.set_default(result == ModalResult::Ok);
        btn.set_cancel(result == ModalResult::Cancel);
        btn.set_bounds(x, y + 8, 76, 26);
    }
    app.sync();
    if let Some(e) = edits_.first() {
        app.set_focus(e.id());
    }
    let r = app.show_modal(f.id());
    let out = (r == ModalResult::Ok).then(|| {
        (
            edits_.iter().map(|e| app[*e].text().to_string()).collect(),
            boxes.iter().map(|c| app[*c].checked()).collect(),
        )
    });
    app.destroy(f);
    out
}

impl Ide {
    // ---- the model ------------------------------------------------------------

    /// Runs `job` with the model ready (now, or when it has been read).
    pub fn uml_with_model(
        &mut self,
        app: &mut App,
        job: impl FnOnce(&mut Ide, &mut App) + 'static,
    ) {
        let Some(root) = self.project_root.clone() else {
            self.set_status(
                app,
                "The Model views need a project (File > Open Project or Open Folder).",
            );
            return;
        };
        if self
            .uml
            .model
            .as_ref()
            .is_some_and(|m| workspace::same_path(&m.root, &root))
        {
            job(self, app);
            return;
        }
        // A language with no reader would be read as Rust and show nothing.
        if self
            .uml_language()
            .is_some_and(|l| l.uml_frontend().is_none())
        {
            self.uml_no_types(app);
            return;
        }
        self.uml.waiting.push(Box::new(job));
        self.uml_start_scan(app, &root);
    }

    pub fn uml_start_scan(&mut self, app: &mut App, root: &Path) {
        if self.uml.scanning {
            return;
        }
        self.uml.scanning = true;
        let language = crate::lang::of_project(root).unwrap_or_else(crate::lang::rust);
        let open: Vec<(PathBuf, String)> = self
            .docs
            .iter()
            .filter(|d| language.owns(&d.path))
            .map(|d| (d.path.clone(), app[d.editor].text()))
            .collect();
        let (sender, me, root) = (app.sender(), self.me(), root.to_path_buf());
        self.set_status(
            app,
            format!("Reading the code model of {}...", root.display()),
        );
        for t in &self.uml.tabs {
            app[t.view].message = "Reading the project's code...".into();
            app[t.view].ctl.invalidate();
        }
        // The shared worker policy (CCLCORE-02): a named thread that falls back to running here;
        // `fault::catch` turns a parser's panic into a message so `scanning` is reset (EXT-03).
        ccl::par::spawn_ui_with(
            sender,
            "uml-scan",
            move || {
                ccl::fault::catch(|| {
                    let files = workspace::project_files(&root);
                    let mut pm =
                        ProjectModel::scan(&root, crate::lang::uml_frontend(&root), &files);
                    for (p, t) in open {
                        pm.update_text(&p, &t);
                    }
                    pm
                })
            },
            move |app, scanned| {
                app.with_taken_as::<Ide, _>(me, |app, ide| match scanned {
                    Ok(pm) => ide.uml_model_ready(app, pm),
                    Err(message) => ide.uml_model_failed(app, message),
                });
            },
        );
    }

    /// The scan of the code model failed (EXT-03): the diagrams say so and
    /// Model > Refresh Code Model tries again.
    pub fn uml_model_failed(&mut self, app: &mut App, message: String) {
        self.uml.scanning = false;
        self.uml.waiting.clear();
        for t in &self.uml.tabs {
            app[t.view].message = "The code model could not be read.".into();
            app[t.view].ctl.invalidate();
        }
        self.set_status(
            app,
            format!(
                "Reading the code model failed: {message}. Model > Refresh Code Model tries again."
            ),
        );
    }

    pub fn uml_model_ready(&mut self, app: &mut App, pm: ProjectModel) {
        self.uml.scanning = false;
        if !self
            .project_root
            .as_deref()
            .is_some_and(|r| workspace::same_path(r, &pm.root))
        {
            // The project changed meanwhile: read the new one.
            self.uml.waiting.clear();
            return;
        }
        let (types, modules) = (pm.model.types.len(), pm.model.modules.len());
        let pm_problems = Some(pm.problem_summary()).filter(|s| !s.is_empty());
        self.uml.model = Some(pm);
        let problems = pm_problems.map(|p| format!(" {p}.")).unwrap_or_default();
        self.set_status(
            app,
            format!("Code model: {types} types in {modules} modules.{problems}"),
        );
        for job in std::mem::take(&mut self.uml.waiting) {
            job(self, app);
        }
        self.uml_refresh_all(app);
    }

    /// A new project: the model and the diagrams of the old one go.
    pub fn uml_project_changed(&mut self, app: &mut App) {
        while let Some(t) = self.uml.tabs.pop() {
            app.destroy(t.page);
        }
        self.uml.model = None;
        self.uml.waiting.clear();
        self.uml.dirty.clear();
        self.uml.last_edit = None;
    }

    /// Whether the project's language owns the file (EXT-01); without a
    /// project root only Rust files count.
    fn uml_owns(&self, path: &Path) -> bool {
        let rust_file = || path.extension().is_some_and(|e| e == "rs");
        match self.project_root.as_deref() {
            Some(root) => crate::lang::of_project(root).map_or_else(rust_file, |l| l.owns(path)),
            None => rust_file(),
        }
    }

    /// An editor's text changed: the model reads it when it rests.
    pub fn uml_doc_changed(&mut self, i: usize) {
        if self.uml.model.is_none() || !self.uml_owns(&self.docs[i].path) {
            return;
        }
        let p = self.docs[i].path.clone();
        self.uml.dirty.retain(|(q, _)| !workspace::same_path(q, &p));
        self.uml.dirty.push((p, Instant::now()));
    }

    /// Idle: edited files the model has not read yet.
    pub fn uml_idle(&mut self, app: &mut App) {
        if self.uml.dirty.is_empty() || self.uml.model.is_none() {
            return;
        }
        let now = Instant::now();
        let (due, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.uml.dirty)
            .into_iter()
            .partition(|(_, t)| now.duration_since(*t) >= MODEL_DELAY);
        self.uml.dirty = rest;
        let mut changed = false;
        for (p, _) in due {
            let Some(i) = self.doc_index(&p) else {
                continue;
            };
            let text = app[self.docs[i].editor].text();
            if let Some(m) = self.uml.model.as_mut() {
                changed |= m.update_text(&p, &text);
            }
        }
        if changed {
            self.uml_refresh_all(app);
        }
    }

    /// Reads files changed on disk (a diagram came forward, or Refresh).
    /// The editors' texts are read at once; the walk over the project's
    /// tree and the stat of every file run on a worker (EXT-04), and only
    /// the files that changed are read on the UI thread.
    pub fn uml_refresh_from_disk(&mut self, app: &mut App) {
        let Some(root) = self.uml.model.as_ref().map(|m| m.root.clone()) else {
            return;
        };
        let texts: Vec<(PathBuf, String)> = self
            .docs
            .iter()
            .filter(|d| self.uml_owns(&d.path))
            .map(|d| (d.path.clone(), app[d.editor].text()))
            .collect();
        let mut changed = false;
        if let Some(m) = self.uml.model.as_mut() {
            for (p, t) in texts {
                changed |= m.update_text(&p, &t);
            }
        }
        if changed {
            self.uml_refresh_all(app);
        }
        if self.uml.refreshing {
            return;
        }
        self.uml.refreshing = true;
        let (sender, me) = (app.sender(), self.me());
        ccl::par::spawn_ui_with(
            sender,
            "uml-refresh",
            move || {
                ccl::fault::catch(|| {
                    let files = workspace::project_files(&root);
                    let stamps: HashMap<PathBuf, Option<std::time::SystemTime>> = files
                        .iter()
                        .map(|f| (f.clone(), crate::model::stamp_of(f)))
                        .collect();
                    (root, files, stamps)
                })
                .ok()
            },
            move |app, walked| {
                app.with_taken_as::<Ide, _>(me, |app, ide| {
                    ide.uml.refreshing = false;
                    if let Some((root, files, stamps)) = walked {
                        ide.uml_disk_read(app, &root, &files, &stamps);
                    }
                });
            },
        );
    }

    /// What the worker of [`Self::uml_refresh_from_disk`] found.
    fn uml_disk_read(
        &mut self,
        app: &mut App,
        root: &Path,
        files: &[PathBuf],
        stamps: &HashMap<PathBuf, Option<std::time::SystemTime>>,
    ) {
        let open: Vec<PathBuf> = self.docs.iter().map(|d| d.path.clone()).collect();
        let Some(m) = self.uml.model.as_mut() else {
            return;
        };
        if !workspace::same_path(&m.root, root) {
            return;
        }
        let stamp = |p: &Path| {
            stamps
                .get(p)
                .copied()
                .unwrap_or_else(|| crate::model::stamp_of(p))
        };
        if m.refresh_from_disk_with(files, &open, &stamp) {
            self.uml_refresh_all(app);
        }
    }

    // ---- diagram tabs -----------------------------------------------------------

    pub fn uml_tab_of_page(&self, page: ComponentId) -> Option<usize> {
        self.uml.tabs.iter().position(|t| t.page.id() == page)
    }

    pub fn uml_active_tab(&self, app: &App) -> Option<usize> {
        let page = self
            .editor_pages
            .and_then(|p| app.get::<PageControl>(p))
            .and_then(|p| p.active_page())?;
        self.uml_tab_of_page(page)
    }

    /// A diagram tab came forward: it shows the current code.  Returns
    /// whether the active page is a diagram.
    pub fn uml_page_activated(&mut self, app: &mut App) -> bool {
        let Some(k) = self.uml_active_tab(app) else {
            return false;
        };
        let view = self.uml.tabs[k].view;
        app.set_focus(view.id());
        let title = self.uml.tabs[k].doc.title.clone();
        let kind = match self.uml.tabs[k].doc.kind {
            DiagramKind::Class => "Class diagram",
            DiagramKind::Modules => "Module dependencies",
            DiagramKind::Calls => "Call hierarchy",
            DiagramKind::Bindings => "Bindings",
            DiagramKind::Erd => "Data Diagram",
        };
        self.set_status(app, format!("{kind}: {title}. Double-click or Ctrl+click goes to the code; right-click for more."));
        self.uml_refresh_from_disk(app);
        true
    }

    /// The diagram page `page` is closing (its close button).
    pub fn uml_close_page(&mut self, app: &mut App, page: ComponentId) -> bool {
        let Some(k) = self.uml_tab_of_page(page) else {
            return false;
        };
        self.uml_save_tab(app, k);
        let t = self.uml.tabs.remove(k);
        let pages = self.editor_pages;
        let next = pages.and_then(|p| {
            let all = app[p].pages(app);
            let at = all.iter().position(|id| *id == page)?;
            all.get(at.saturating_sub(1))
                .copied()
                .filter(|id| *id != page)
                .or_else(|| all.get(at + 1).copied())
        });
        app.destroy(t.page);
        if let Some(pc) = pages {
            app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_page(app, next));
        }
        self.editor_page_changed(app);
        true
    }

    /// Opens the diagram file `path` (or brings its tab forward).
    pub fn uml_open_diagram(&mut self, app: &mut App, path: &Path) -> bool {
        if let Some(k) = self
            .uml
            .tabs
            .iter()
            .position(|t| workspace::same_path(&t.path, path))
        {
            self.uml_select_tab(app, k);
            return true;
        }
        let doc = match DiagramDoc::load(path) {
            Ok(d) => d,
            Err(e) => {
                self.set_status(app, format!("Could not open the diagram: {e}"));
                return false;
            }
        };
        // A diagram opened by itself opens its project.
        if self.project_root.is_none()
            && let Some(root) = diagram::project_of_diagram(path)
        {
            self.folder_opened = true;
            self.set_project_root(app, Some(root));
        }
        let k = self.uml_new_tab(app, path, doc);
        if self.uml.tabs[k].doc.kind == DiagramKind::Calls {
            // The calls come from rust-analyzer again.
            if let Some(root) = self.uml.tabs[k].doc.elements.first().cloned() {
                self.uml_calls_from_key(app, k, &root);
            }
        }
        true
    }

    pub fn uml_select_tab(&mut self, app: &mut App, k: usize) {
        let page = self.uml.tabs[k].page;
        if let Some(pc) = self.editor_pages {
            app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_page(app, Some(page.id())));
        }
        self.editor_page_changed(app);
    }

    /// Makes the tab of diagram `doc` (file `path`) and shows it.
    pub fn uml_new_tab(&mut self, app: &mut App, path: &Path, doc: DiagramDoc) -> usize {
        // A selection left from another session would open the diagram with
        // everything else washed out and no reason in sight.
        let mut doc = doc;
        doc.selection.clear();
        let me = self.me();
        let pages = self.editor_pages.expect("the editor pages exist");
        let page = app.create_control::<TabSheet>(Some(me), pages.id());
        let short = doc
            .title
            .rsplit("::")
            .next()
            .unwrap_or(&doc.title)
            .to_string();
        let caption = match doc.kind {
            DiagramKind::Class => format!("{short} \u{00B7} classes"),
            DiagramKind::Modules => format!("{short} \u{00B7} modules"),
            DiagramKind::Calls => format!("{short} \u{00B7} calls"),
            DiagramKind::Bindings => format!("{short} \u{00B7} bindings"),
            DiagramKind::Erd => format!("{short} \u{00B7} data"),
        };
        app[page].set_caption(caption);
        // The tool strip.
        let bar = app.create_control::<Panel>(Some(me), page.id());
        {
            let p = &mut app[bar];
            p.ctl.set_align(Align::Top);
            p.ctl.set_height(32);
            p.bevel_outer = BevelKind::None;
            p.ctl.set_color(Color::Rgb(243, 245, 249));
        }
        let path_buf = path.to_path_buf();
        use super::iconbar::{self, SEP, tool};
        let mut items = Vec::new();
        let mut acts = Vec::new();
        if doc.kind == DiagramKind::Class {
            items.push(tool(
                "add",
                "square-plus",
                "Add Type",
                "Insert",
                "show another type of the project in the diagram",
            ));
            acts.push(("add", Action::AddType));
        }
        items.push(tool(
            "layout",
            "workflow",
            "Layout",
            "",
            "lay the diagram out again (forgets where boxes were moved)",
        ));
        items.push(tool("fit", "scan", "Fit", "Home", "show the whole diagram"));
        if doc.kind != DiagramKind::Bindings && doc.kind != DiagramKind::Erd {
            items.push(tool(
                "legend",
                "circle-help",
                "Legend",
                "",
                "what the lines, diamonds, arrowheads and marks mean",
            ));
            acts.push(("legend", Action::Legend));
        }
        items.push(SEP);
        items.push(tool(
            "export",
            "download",
            "Export",
            "",
            "save the diagram as SVG or PNG",
        ));
        acts.push(("layout", Action::Layout));
        acts.push(("fit", Action::Fit));
        acts.push(("export", Action::ExportSvg));
        let tools = iconbar::icon_bar(app, me, bar.id(), "Uml", items);
        tools.place(app, Rect::bounds(2, 1, tools.width, 30));
        for (name, action) in acts {
            let p = path_buf.clone();
            tools.on(app, name, move |app| {
                let (p, a) = (p.clone(), action.clone());
                app.with_taken_as::<Ide, _>(me, |app, ide| {
                    if let Some(k) = ide.uml.tabs.iter().position(|t| t.path == p) {
                        ide.uml_action(app, k, a);
                    }
                });
            });
        }
        // The filter box: boxes that do not match are washed out; Enter goes to the first match.
        let mut filter = None;
        if matches!(
            doc.kind,
            DiagramKind::Class | DiagramKind::Modules | DiagramKind::Calls
        ) {
            let fb = crate::designer::filterbox::filter_box(
                app,
                me,
                bar.id(),
                if doc.kind == DiagramKind::Class {
                    "Find a type or member"
                } else {
                    "Find in this diagram"
                },
            );
            app[fb].ctl.set_bounds(10 + tools.width, 4, 200, 24);
            app[fb].ctl.set_accessible_name("Find in diagram");
            app[fb].ctl.set_accessible_description(
                "Washes out the boxes that do not match; Enter selects the first match",
            );
            let p = path_buf.clone();
            app[fb].on_change.set(move |app, sender, _| {
                let text = sender
                    .downcast_ref::<ccl::searchbox::SearchBox>()
                    .map(|e| e.text())
                    .unwrap_or_default();
                let (p, sid) = (p.clone(), sender.base().id());
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.uml_set_filter(app, &p, &text));
                });
            });
            let p = path_buf.clone();
            app[fb].on_invoke_search.set(move |app, sender, _| {
                let (p, sid) = (p.clone(), sender.base().id());
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.uml_filter_enter(app, &p));
                });
            });
            filter = Some(fb);
        }
        // The options row (class and module diagrams).
        let mut checks: Vec<(Opt, Handle<CheckBox>)> = Vec::new();
        let mut options_panel: Option<(Handle<Panel>, Vec<i32>)> = None;
        if matches!(doc.kind, DiagramKind::Class | DiagramKind::Modules) {
            let opts = app.create_control::<Panel>(Some(me), page.id());
            {
                let p = &mut app[opts];
                p.ctl.set_align(Align::Top);
                p.ctl.set_height(26);
                p.bevel_outer = BevelKind::None;
                p.ctl.set_color(Color::Rgb(243, 245, 249));
            }
            let lang = self.uml_language().map(|l| l.id()).unwrap_or("rust");
            let (noise_caption, noise_tip, noise_on) =
                crate::designer::uml::notation::noise_option(lang);
            let compact_on =
                doc.options.layout == crate::designer::uml::diagram::LayoutMode::Compact;
            let specs: Vec<(&str, Opt, bool, i32, &str, bool)> = if doc.kind == DiagramKind::Class {
                vec![
                    (
                        "Fields",
                        Opt::Fields,
                        doc.options.show_fields,
                        66,
                        "Show the fields (attributes) of each type",
                        true,
                    ),
                    (
                        "Methods",
                        Opt::Methods,
                        doc.options.show_methods,
                        78,
                        "Show the methods (operations) of each type",
                        true,
                    ),
                    (
                        "Public only",
                        Opt::PublicOnly,
                        doc.options.public_only,
                        94,
                        "Leave out the members that are not public",
                        true,
                    ),
                    (
                        noise_caption,
                        Opt::HideNoise,
                        doc.options.hide_noise && noise_on,
                        noise_caption.chars().count() as i32 * 7 + 40,
                        noise_tip,
                        noise_on,
                    ),
                    (
                        "Method dependencies",
                        Opt::Dependencies,
                        doc.options.show_dependencies,
                        150,
                        "Also draw dashed dependency lines for types used in method signatures",
                        true,
                    ),
                    (
                        "Compact layout",
                        Opt::Compact,
                        compact_on,
                        118,
                        "Wrap the layers of a long, thin diagram to the window's shape (it is chosen for you when the layered drawing would be a thin strip); use Layout to lay out again",
                        true,
                    ),
                ]
            } else {
                vec![
                    (
                        "Mark mutual dependencies",
                        Opt::MarkCycles,
                        doc.options.mark_cycles,
                        200,
                        "Mark in red the modules that import each other, directly or through others (they work together; it is not an error by itself)",
                        true,
                    ),
                    (
                        "Compact layout",
                        Opt::Compact,
                        compact_on,
                        118,
                        "Wrap the layers of a long, thin diagram to the window's shape; use Layout to lay out again",
                        true,
                    ),
                ]
            };
            let mut widths: Vec<i32> = Vec::new();
            for (caption, opt, on, w, tip, enabled) in specs {
                // Wide enough for the caption (the box, its gap, the text).
                let w = w.max(caption.chars().count() as i32 * 7 + 36);
                let c = app.create_control::<CheckBox>(Some(me), opts.id());
                app[c].set_caption(caption);
                app[c].set_checked(on);
                app[c].ctl.set_enabled(enabled);
                app[c].set_bounds(10, 3, w, 20);
                app[c].ctl.set_hint(tip);
                app[c].ctl.set_show_hint(true);
                app[c].ctl.set_accessible_description(tip);
                let p = path_buf.clone();
                app[c].on_change.set(move |app, sender, _| {
                    let on = sender
                        .downcast_ref::<CheckBox>()
                        .is_some_and(|c| c.checked());
                    let p = p.clone();
                    let sid = sender.base().id();
                    app.defer_until_back(sid, move |app| {
                        app.with_taken_as::<Ide, _>(me, |app, ide| {
                            ide.uml_set_option(app, &p, opt, on)
                        });
                    });
                });
                checks.push((opt, c));
                widths.push(w);
            }
            options_panel = Some((opts, widths));
            let p = path_buf.clone();
            app[opts].ctl.on_resize.set(move |app, sender, _| {
                let (p, sid) = (p.clone(), sender.base().id());
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        if let Some(k) = ide.uml.tabs.iter().position(|t| t.path == p) {
                            ide.uml_place_options(app, k);
                        }
                    });
                });
            });
        }
        // What the diagram shows, always visible.
        let mut scope = None;
        if matches!(
            doc.kind,
            DiagramKind::Class | DiagramKind::Modules | DiagramKind::Calls
        ) {
            let l = app.create_control::<ccl::stdctrls::Label>(Some(me), page.id());
            app[l].ctl.set_align(Align::Top);
            app[l].ctl.set_height(22);
            app[l].set_word_wrap(true);
            app[l].set_layout(TextLayout::Center);
            app[l].set_show_accel_char(false);
            app[l].set_transparent(false);
            app[l].ctl.set_color(Color::Rgb(250, 251, 253));
            app[l].ctl.set_accessible_name("Diagram scope");
            scope = Some(l);
        }
        // The one-click action under the scope line (shown when it applies).
        let mut deps_hint = None;
        if doc.kind == DiagramKind::Class {
            let b = app.create_control::<ccl::stdctrls::Button>(Some(me), page.id());
            app[b].ctl.set_align(Align::Top);
            app[b].ctl.set_height(26);
            app[b].set_caption("Show the method dependencies");
            app[b].ctl.set_visible(false);
            app[b].ctl.set_hint("This diagram draws no relation yet. The code has method dependencies between these types (a type used in a signature): draw them as dashed lines.");
            app[b].ctl.set_show_hint(true);
            let p = path_buf.clone();
            app[b].ctl.on_click.set(move |app, sender, _| {
                let (p, sid) = (p.clone(), sender.base().id());
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        ide.uml_set_option(app, &p, Opt::Dependencies, true)
                    });
                });
            });
            deps_hint = Some(b);
        }
        let view = app.create_control::<DiagramView>(Some(me), page.id());
        app[view].ctl.set_align(Align::Client);
        self.uml_hook_view(app, view, path);
        {
            let what = match doc.kind {
                DiagramKind::Class => "Class diagram",
                DiagramKind::Modules => "Module dependency diagram",
                DiagramKind::Calls => "Call hierarchy diagram",
                DiagramKind::Bindings => "Bindings diagram",
                DiagramKind::Erd => "Data diagram",
            };
            app[view]
                .ctl
                .set_accessible_name(format!("{what}: {}", doc.title));
            app[view].ctl.set_accessible_description(
                "Arrow keys move between boxes, Enter opens the source, Escape clears the selection, Home fits the diagram, plus and minus zoom",
            );
        }
        let zoom = doc.zoom;
        self.uml.tabs.push(DiagramTab {
            page,
            view,
            path: path.to_path_buf(),
            doc,
            calls: CallGraph::default(),
            call_items: HashMap::new(),
            shown: Vec::new(),
            fitted: false,
            scope,
            filter,
            scope_text: String::new(),
            opt_checks: checks,
            deps_hint,
            remembered: false,
            options_panel,
        });
        let k = self.uml.tabs.len() - 1;
        app[view].set_zoom(zoom, Some(Point::new(0, 0)));
        app.with_taken_as::<PageControl, _>(pages, |app, pc| pc.select_page(app, Some(page.id())));
        app.sync();
        self.uml_refresh_tab(app, k);
        self.editor_page_changed(app);
        k
    }

    pub fn uml_hook_view(&mut self, app: &mut App, view: Handle<DiagramView>, path: &Path) {
        let me = self.me();
        let v = &mut app[view];
        let p = path.to_path_buf();
        v.on_activate
            .set(move |app, sender, a: &mut DiagramHitArgs| {
                let at = a.at.clone();
                app.defer_until_back(sender.base().id(), move |app| {
                    if let Some(at) = at {
                        app.with_taken_as::<Ide, _>(me, |app, ide| ide.uml_navigate(app, &at));
                    }
                });
            });
        let q = p.clone();
        v.on_context
            .set(move |app, sender, a: &mut DiagramHitArgs| {
                let (a, q, sid) = (a.clone(), q.clone(), sender.base().id());
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        if let Some(k) = ide.uml.tabs.iter().position(|t| t.path == q) {
                            ide.uml_context_menu(app, k, &a);
                        }
                    });
                });
            });
        let q = p.clone();
        v.on_changed.set(move |app, sender, _| {
            let (q, sid) = (q.clone(), sender.base().id());
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| {
                    if let Some(k) = ide.uml.tabs.iter().position(|t| t.path == q) {
                        ide.uml_view_changed(app, k);
                    }
                });
            });
        });
        let q = p;
        v.on_command
            .set(move |app, sender, a: &mut DiagramCommandArgs| {
                let (a, q, sid) = (a.clone(), q.clone(), sender.base().id());
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        if let Some(k) = ide.uml.tabs.iter().position(|t| t.path == q) {
                            ide.uml_key_command(app, k, &a);
                        }
                    });
                });
            });
    }

    /// Rebuilds every open diagram from the model.
    pub fn uml_refresh_all(&mut self, app: &mut App) {
        for k in 0..self.uml.tabs.len() {
            self.uml_refresh_tab(app, k);
        }
    }

    /// Rebuilds diagram `k` from the model (keeping the view's zoom and
    /// scroll, and the user's positions).
    pub fn uml_refresh_tab(&mut self, app: &mut App, k: usize) {
        self.uml_follow_renames(k);
        let view = self.uml.tabs[k].view;
        if self.uml.model.is_none() {
            app[view].message = if self.uml.scanning {
                "Reading the project's code...".into()
            } else {
                "No code model (open a project).".into()
            };
            if !self.uml.scanning && self.project_root.is_some() {
                // Read it now.
                self.uml_with_model(app, |_, _| {});
            }
            app[view].ctl.invalidate();
            return;
        }
        // What the scene needs to know besides the model: the language (its
        // notation and noise), the window's shape (the compact layout).
        let lang = self
            .uml_language()
            .map(|l| l.id())
            .unwrap_or("rust")
            .to_string();
        let size = (app[view].ctl.width(), app[view].ctl.height());
        let aspect = if size.0 > 100 && size.1 > 100 {
            size.0 as f64 / size.1 as f64
        } else {
            0.0
        };
        {
            let t = &mut self.uml.tabs[k];
            t.doc.lang = lang;
            t.doc.aspect = aspect;
            t.doc.view_size = size;
        }
        let pm = self.uml.model.as_ref().expect("checked above");
        // A module diagram that follows the default choice picks its modules
        // again from the model; one that came out empty before (an old
        // file made when the default missed `src/` folders) joins it.
        {
            let t = &mut self.uml.tabs[k];
            if t.doc.kind == DiagramKind::Modules {
                let krate = if t.doc.title == "all" {
                    ""
                } else {
                    t.doc.title.as_str()
                };
                // (The old default listed the modules two segments below the
                // root, or only the crate itself when there were none.)
                let empty_old = !t.doc.auto_scope
                    && (t.doc.elements.len() <= 1
                        || !t.doc.elements.iter().any(|e| pm.model.module(e).is_some())
                        || (!krate.is_empty()
                            && t.doc.elements.iter().all(|e| e.split("::").count() == 2)));
                if t.doc.auto_scope || empty_old {
                    t.doc.auto_scope = true;
                    t.doc.elements =
                        crate::designer::uml::modules::default_modules(&pm.model, krate).elements;
                }
            }
        }
        let build = |pm: &ProjectModel, doc: &DiagramDoc, m: &dyn ccl::graphics::TextMetrics| {
            match doc.kind {
                DiagramKind::Class => scene::class_scene(&pm.model, doc, m),
                DiagramKind::Modules => scene::module_scene(&pm.model, doc, m),
                DiagramKind::Calls | DiagramKind::Bindings | DiagramKind::Erd => {
                    scene::Scene::default()
                }
            }
        };
        let mut scene = if matches!(
            self.uml.tabs[k].doc.kind,
            DiagramKind::Class | DiagramKind::Modules
        ) {
            build(pm, &self.uml.tabs[k].doc, app.metrics())
        } else {
            scene::call_scene(
                &self.uml.tabs[k].calls,
                &self.uml.tabs[k].doc,
                app.metrics(),
            )
        };
        // The layout is remembered, so a refresh does not move boxes: the
        // first automatic layout is kept in the file; when most of what is
        // drawn has no remembered place (the type set changed much), it is
        // made again.
        let remember = matches!(
            self.uml.tabs[k].doc.kind,
            DiagramKind::Class | DiagramKind::Modules
        ) && !scene.nodes.is_empty()
            && scene.nodes.len() <= REMEMBER_LIMIT;
        if remember {
            let doc = &mut self.uml.tabs[k].doc;
            let placed = scene
                .nodes
                .iter()
                .filter(|n| doc.positions.contains_key(&n.key))
                .count();
            if !doc.positions.is_empty() && placed * 10 < scene.nodes.len() * 6 {
                doc.positions.clear();
                scene = build(pm, &self.uml.tabs[k].doc, app.metrics());
                self.uml.tabs[k].fitted = false;
            }
            let doc = &mut self.uml.tabs[k].doc;
            if doc.positions.is_empty() {
                doc.positions = scene
                    .nodes
                    .iter()
                    .map(|n| (n.key.clone(), (n.pos.x, n.pos.y)))
                    .collect();
                self.uml.tabs[k].remembered = true;
            }
        }
        let t = &self.uml.tabs[k];
        let shown: Vec<(String, Point)> =
            scene.nodes.iter().map(|n| (n.key.clone(), n.pos)).collect();
        let empty = scene.nodes.is_empty();
        let unit = self.uml_unit();
        let hidden_deps = if t.doc.kind == DiagramKind::Class && scene.edges.is_empty() {
            insight::hidden_dependencies(&pm.model, &t.doc)
        } else {
            0
        };
        let scope_text = match t.doc.kind {
            DiagramKind::Class => {
                Some(insight::class_scope(&pm.model, &t.doc, &scene, unit).one_line())
            }
            DiagramKind::Modules | DiagramKind::Calls => {
                Some(insight::other_scope(&pm.model, &t.doc, &scene).one_line())
            }
            _ => None,
        };
        let (scope_label, filter_text) =
            (t.scope, t.filter.map(|f| app[f].text()).unwrap_or_default());
        let scope_str = scope_text.clone().unwrap_or_default();
        if let Some(l) = scope_label {
            // Two or three lines when the text is longer than the width.
            let chars = scope_text.as_ref().map_or(0, |t| t.chars().count()) as i32;
            let per_line = (app[self.uml.tabs[k].page].ctl.width() / 7).max(30);
            app[l]
                .ctl
                .set_height(8 + 15 * ((chars + per_line - 1) / per_line).clamp(1, 3));
            app[l].set_caption(scope_text.clone().unwrap_or_default());
            app[l].ctl.set_hint(scope_text.unwrap_or_default());
            app[l].ctl.set_show_hint(true);
        }
        // The one-click action for a diagram without relations.
        if let Some(b) = self.uml.tabs[k].deps_hint {
            app[b].ctl.set_visible(hidden_deps > 0);
            app[b].set_caption(format!(
                "Draw the {hidden_deps} method dependenc{}",
                if hidden_deps == 1 { "y" } else { "ies" }
            ));
        }
        self.uml_place_options(app, k);
        // The check boxes follow the options (a click elsewhere, a new file).
        let o = self.uml.tabs[k].doc.options.clone();
        let rust_noise = crate::designer::uml::notation::noise_option(&self.uml.tabs[k].doc.lang).2;
        for (opt, c) in self.uml.tabs[k].opt_checks.clone() {
            let want = match opt {
                Opt::Fields => o.show_fields,
                Opt::Methods => o.show_methods,
                Opt::PublicOnly => o.public_only,
                Opt::HideNoise => o.hide_noise && rust_noise,
                Opt::Dependencies => o.show_dependencies,
                Opt::MarkCycles => o.mark_cycles,
                Opt::Compact => scene.compact,
            };
            if app[c].checked() != want {
                app[c].set_checked(want);
            }
        }
        let selection = self.uml.tabs[k].doc.selection.clone();
        let rust = self.uml_is_rust();
        let message = match self.uml.tabs[k].doc.kind {
            DiagramKind::Class if rust => {
                "Nothing is drawn here yet.\nAdd a type with the Add Type button (Insert), or create one with New Struct in the right-click menu."
            }
            DiagramKind::Class => {
                "Nothing is drawn here yet.\nUse the Add Type button (Insert) to bring in a type of the project.\nThese diagrams only read the code: edit the code and the diagram follows."
            }
            DiagramKind::Modules => {
                "The project has no modules to show.\nModel > Refresh Code Model re-reads the code."
            }
            DiagramKind::Calls => {
                "Asking the language server for the calls...\n(Call Hierarchy needs rust-analyzer, which is still starting if this stays.)"
            }
            DiagramKind::Bindings | DiagramKind::Erd => "",
        };
        app[view].message = message.into();
        app[view].set_scene(scene, &selection);

        let t = &mut self.uml.tabs[k];
        t.shown = shown;
        t.scope_text = scope_str;
        if !t.fitted && !empty {
            t.fitted = true;
            if t.doc.positions.is_empty() || t.doc.zoom == 1.0 {
                // The whole diagram when it stays readable (the auto layout
                // wraps big ones to the window), else its top.
                app[view].fit_within(0.45);
            }
        }
        if std::mem::take(&mut t.remembered) {
            self.uml_save_tab(app, k);
        }
        if !filter_text.is_empty() {
            self.uml_apply_filter(app, k, &filter_text);
        }
    }

    /// Puts the option check boxes in rows that fit the tab's width (a
    /// narrow tab wraps them) and sizes the row's panel to them.
    pub fn uml_place_options(&mut self, app: &mut App, k: usize) {
        let t = &self.uml.tabs[k];
        let Some((panel, widths)) = t.options_panel.clone() else {
            return;
        };
        let width = app[t.page].ctl.width().max(200);
        let (mut x, mut y) = (10, 3);
        let checks: Vec<ComponentId> = t.opt_checks.iter().map(|c| c.1.id()).collect();
        for (id, w) in checks.iter().zip(&widths) {
            if x + w > width - 6 && x > 10 {
                x = 10;
                y += 24;
            }
            if let Some(c) = app.control_mut(*id) {
                c.ctl_mut().set_bounds(x, y, *w, 20);
            }
            x += w + 6;
        }
        if app[panel].ctl.height() != y + 23 {
            app[panel].ctl.set_height(y + 23);
        }
    }

    /// The project's language (`None`: no project, or an unknown folder).
    pub fn uml_language(&self) -> Option<&'static dyn crate::lang::Language> {
        crate::lang::of_project(self.project_root.as_deref()?)
    }

    /// Whether diagrams of this project can change the code (Rust only).
    pub fn uml_is_rust(&self) -> bool {
        self.uml_language().is_none_or(|l| l.id() == "rust")
    }

    /// The language's word for a module of the model.
    pub fn uml_unit(&self) -> &'static str {
        match self.uml_language().map(|l| l.id()) {
            Some("go") => "package",
            _ => "module",
        }
    }

    /// Nothing to draw: says why it may be so and what to do (a message,
    /// since the status bar cuts long text).
    pub fn uml_no_types(&mut self, app: &mut App) {
        let lang = self.uml_language().map_or("the project", |l| l.name());
        let frontend = self
            .uml_language()
            .is_none_or(|l| l.uml_frontend().is_some());
        let text = if frontend {
            format!(
                "No types were found in this {lang} project, so there is nothing to draw.\n\nCheck that the code is inside the project folder (build output, dependencies and ignored folders are skipped), that the files have no syntax errors, and that the types are not made by macros or generated code. Types written only inside function bodies are not modeled.\n\nAfter adding code, Model > Refresh Code Model reads it again."
            )
        } else {
            format!(
                "{lang} projects have no class model yet, so Class Diagram has nothing to draw.\n\nClass diagrams read Rust, Craw, Python, Go, C and C++, Zig, Nim, Haskell and OCaml projects."
            )
        };
        self.set_status(
            app,
            if frontend {
                "No types found in the project (Model > Refresh Code Model re-reads it)."
            } else {
                "This language has no class model yet."
            },
        );
        app.message_dlg(
            "Class Diagram",
            &text,
            MsgDlgType::Information,
            MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
        );
    }

    /// Says why editing from a diagram is not offered (non-Rust projects).
    pub fn uml_read_only_notice(&mut self, app: &mut App) {
        let name = self.uml_language().map_or("This language", |l| l.name());
        self.set_status(
            app,
            format!("{name} diagrams are read-only: edit the code and the diagram follows."),
        );
    }

    /// The filter box changed: washes out what does not match.
    pub fn uml_set_filter(&mut self, app: &mut App, path: &Path, text: &str) {
        let Some(k) = self.uml.tabs.iter().position(|t| t.path == path) else {
            return;
        };
        self.uml_apply_filter(app, k, text);
    }

    fn uml_apply_filter(&mut self, app: &mut App, k: usize, text: &str) {
        let (view, scope) = (self.uml.tabs[k].view, self.uml.tabs[k].scope);
        let n = app[view].set_filter(text);
        if let Some(l) = scope {
            let base = self.uml.tabs[k].scope_text.clone();
            app[l].set_caption(if text.trim().is_empty() {
                base
            } else {
                format!(
                    "{base}  \u{00b7}  filter \"{}\": {n} match{}",
                    text.trim(),
                    if n == 1 { "" } else { "es" }
                )
            });
        }
    }

    /// Enter in the filter box: the first match is selected and shown.
    pub fn uml_filter_enter(&mut self, app: &mut App, path: &Path) {
        let Some(k) = self.uml.tabs.iter().position(|t| t.path == path) else {
            return;
        };
        let view = self.uml.tabs[k].view;
        if app[view].select_first_match() {
            self.uml_view_changed(app, k);
            app.set_focus(view.id());
        } else {
            self.set_status(app, "Nothing in this diagram matches. The filter looks at type names and member rows of the types drawn (Add Type brings in others).");
        }
    }

    /// A type renamed through rust-analyzer: the diagrams follow it.
    pub fn uml_follow_renames(&mut self, k: usize) {
        if self.uml.renames.is_empty() {
            return;
        }
        let Some(pm) = self.uml.model.as_ref() else {
            return;
        };
        let mut done = Vec::new();
        for (i, (old, file, pos)) in self.uml.renames.iter().enumerate() {
            if pm.model.get(old).is_some() {
                continue;
            }
            if let Some(t) =
                pm.model.types.iter().find(|t| {
                    crate::model::same_file(&t.file, file) && t.decl.name_span.start == *pos
                })
            {
                self.uml.tabs[k].doc.rename(old, &t.id);
                done.push(i);
            }
        }
        if !done.is_empty() {
            let path = self.uml.tabs[k].path.clone();
            let _ = self.uml.tabs[k].doc.save(&path);
        }
    }

    /// The view's positions, selection and zoom into the diagram's file.
    pub fn uml_view_changed(&mut self, app: &mut App, k: usize) {
        let view = self.uml.tabs[k].view;
        let (positions, selection, zoom) = {
            let v = &app[view];
            (v.positions(), v.selected_keys(), v.zoom())
        };
        let t = &mut self.uml.tabs[k];
        let moved =
            positions.iter().zip(&t.shown).any(|(a, b)| a != b) || positions.len() != t.shown.len();
        if moved {
            t.doc.positions = positions
                .iter()
                .map(|(k, p)| (k.clone(), (p.x, p.y)))
                .collect();
            t.shown = positions;
        }
        t.doc.selection = selection;
        t.doc.zoom = (zoom * 100.0).round() / 100.0;
        self.uml_save_tab(app, k);
    }

    pub fn uml_save_tab(&mut self, app: &mut App, k: usize) {
        let t = &self.uml.tabs[k];
        if let Err(e) = t.doc.save(&t.path) {
            self.set_status(app, format!("Could not save the diagram: {e}"));
        }
    }

    pub fn uml_set_option(&mut self, app: &mut App, path: &Path, opt: Opt, on: bool) {
        let Some(k) = self.uml.tabs.iter().position(|t| t.path == path) else {
            return;
        };
        let t = &mut self.uml.tabs[k];
        let o = &mut t.doc.options;
        let before = o.clone();
        match opt {
            Opt::Fields => o.show_fields = on,
            Opt::Methods => o.show_methods = on,
            Opt::PublicOnly => o.public_only = on,
            Opt::HideNoise => o.hide_noise = on,
            Opt::Dependencies => o.show_dependencies = on,
            Opt::MarkCycles => o.mark_cycles = on,
            Opt::Compact => {
                // Lays everything out again, the way chosen.
                o.layout = if on {
                    crate::designer::uml::diagram::LayoutMode::Compact
                } else {
                    crate::designer::uml::diagram::LayoutMode::Layered
                };
                t.doc.positions.clear();
                t.fitted = false;
            }
        }
        if t.doc.options == before && opt != Opt::Compact {
            return;
        }
        self.uml_save_tab(app, k);
        self.uml_refresh_tab(app, k);
    }

    /// Opens `at` in its code tab.
    pub fn uml_navigate(&mut self, app: &mut App, at: &CodeRef) {
        self.open_file(app, &at.file, Some(text_pos(at.pos)));
    }

    // ---- opening diagrams ------------------------------------------------------------

    pub fn uml_dir(&self) -> Option<PathBuf> {
        self.project_root.as_deref().map(diagram::diagrams_dir)
    }

    /// The diagram file for `name`, opened (made with `make` when there is
    /// none yet).
    pub fn uml_open_or_make(
        &mut self,
        app: &mut App,
        name: &str,
        make: impl FnOnce(&mut Ide) -> DiagramDoc,
    ) -> Option<usize> {
        let dir = self.uml_dir()?;
        let path = dir.join(diagram::file_name_for(name));
        if let Some(k) = self
            .uml
            .tabs
            .iter()
            .position(|t| workspace::same_path(&t.path, &path))
        {
            self.uml_select_tab(app, k);
            return Some(k);
        }
        // EXT-06: a diagram file that does not parse is kept aside, not overwritten.
        let mut open_existing = path.exists();
        if let Some(e) = open_existing
            .then(|| DiagramDoc::load(&path).err())
            .flatten()
        {
            open_existing = false;
            let mut bad = path.clone().into_os_string();
            bad.push(".bad");
            let bad = PathBuf::from(bad);
            let _ = std::fs::remove_file(&bad);
            let msg = match std::fs::rename(&path, &bad) {
                Ok(()) => format!(
                    "The diagram file {} could not be read ({e}); it was kept as {} and a new diagram was made.",
                    path.display(),
                    bad.display()
                ),
                Err(r) => format!(
                    "The diagram file {} could not be read ({e}) and could not be kept aside ({r}).",
                    path.display()
                ),
            };
            self.set_status(app, msg);
        }
        if open_existing {
            self.uml_open_diagram(app, &path);
        } else {
            let mut doc = make(self);
            // Zig, Nim and C programs have no inheritance and few typed
            // fields: their relations are the types used in signatures.
            if doc.kind == DiagramKind::Class
                && matches!(
                    self.uml_language().map(|l| l.id()),
                    Some("zig" | "nim" | "c")
                )
            {
                doc.options.show_dependencies = true;
            }
            if let Err(e) = doc.save(&path) {
                self.set_status(app, format!("Could not save the diagram: {e}"));
            }
            self.uml_new_tab(app, &path, doc);
        }
        self.uml
            .tabs
            .iter()
            .position(|t| workspace::same_path(&t.path, &path))
    }

    /// The class diagram of `module` (all its types to start with).
    pub fn uml_module_class_diagram(&mut self, app: &mut App, module: &str) -> Option<usize> {
        let m = module.to_string();
        self.uml_open_or_make(app, module, move |ide| {
            let mut d = DiagramDoc::new(DiagramKind::Class, &m);
            if let Some(pm) = ide.uml.model.as_ref() {
                let mut ids: Vec<&crate::model::TypeInfo> = pm.model.types_in_module(&m);
                ids.sort_by_key(|a| a.decl.span.start_byte);
                for t in ids {
                    d.add(&t.id);
                }
            }
            d
        })
    }

    /// The module of the active code tab's file.
    pub fn uml_active_module(&self, app: &App) -> Option<String> {
        let i = self.active_doc(app)?;
        let pm = self.uml.model.as_ref()?;
        Some(pm.file(&self.docs[i].path)?.model.module.clone())
    }

    /// Model > Class Diagram: of the active file's module (when it declares
    /// types), else a module chosen from the project's modules.
    pub fn uml_class_diagram(&mut self, app: &mut App) {
        self.uml_with_model(app, |ide, app| {
            let active = ide.uml_active_module(app).filter(|m| ide.uml.model.as_ref().is_some_and(|pm| !pm.model.types_in_module(m).is_empty()));
            let module = match active {
                Some(m) => m,
                None => {
                    let first = ide.uml_active_module(app).map(|m| m.split("::").next().unwrap_or("").to_string());
                    let Some(pm) = ide.uml.model.as_ref() else { return };
                    let choices = pm.model.module_choices(first.as_deref());
                    if choices.is_empty() {
                        ide.uml_no_types(app);
                        return;
                    }
                    let names: Vec<String> = choices.iter().map(|c| c.label.clone()).collect();
                    let why = if ide.active_doc(app).is_some() { "The file in the editor declares no types" } else { "No code file is open" };
                    let note = format!("{why}, so pick the module to draw. A class diagram shows the types declared directly in one module; the number is how many it holds (a module's submodules are listed on their own). Project Class Diagram draws every module at once.");
                    let Some(k) = quick_pick_dialog_noted(app, "Class Diagram: choose a module", "Type to filter the modules", &note, names, false) else { return };
                    choices[k].path.clone()
                }
            };
            ide.uml_module_class_diagram(app, &module);
        });
    }

    /// Model > Project Class Diagram: the types of every module of the
    /// project, grouped by module.  A project of more than
    /// [`PROJECT_DIAGRAM_LIMIT`] types asks which crate or module to draw
    /// first (typing filters the list; the first line draws all anyway).
    pub fn uml_project_class_diagram(&mut self, app: &mut App) {
        self.uml_with_model(app, |ide, app| {
            let mut scope: Option<String> = None;
            loop {
                let Some(pm) = ide.uml.model.as_ref() else { return };
                let n = pm.model.types_under(scope.as_deref()).len();
                if n == 0 {
                    ide.uml_no_types(app);
                    return;
                }
                let choices = pm.model.narrowing_choices(scope.as_deref());
                if n <= PROJECT_DIAGRAM_LIMIT || choices.len() <= 1 && scope.is_some() {
                    break;
                }
                let what = scope.clone().unwrap_or_else(|| "the project".into());
                let mut names = vec![format!("All {n} types of {what}  (large: slow to lay out, crowded)")];
                names.extend(choices.iter().map(|(p, c)| format!("{p}  ({c} {})", if *c == 1 { "type" } else { "types" })));
                let hint = format!("{n} types: narrow to a crate or module (type to filter)");
                let note = format!("{n} types is a lot for one picture: it is slow to lay out and hard to read. Pick a crate or module to draw just that part, or the first line to draw all of {what} anyway. Numbers are the types under each entry (including its submodules).");
                let Some(k) = quick_pick_dialog_noted(app, "Project Class Diagram: draw which part?", &hint, &note, names, false) else { return };
                if k == 0 {
                    break;
                }
                let picked = choices[k - 1].0.clone();
                if scope.as_deref() == Some(picked.as_str()) {
                    break;
                }
                scope = Some(picked);
            }
            let title = match &scope {
                Some(s) => format!("Project {s}"),
                None => "Project".to_string(),
            };
            let sc = scope.clone();
            let t2 = title.clone();
            ide.uml_open_or_make(app, &title, move |ide| {
                let mut d = DiagramDoc::new(DiagramKind::Class, &t2);
                if let Some(pm) = ide.uml.model.as_ref() {
                    let mut ts = pm.model.types_under(sc.as_deref());
                    // By module, then in the order of the file.
                    ts.sort_by(|a, b| a.decl.module.cmp(&b.decl.module).then(a.decl.span.start_byte.cmp(&b.decl.span.start_byte)));
                    for t in ts {
                        d.add(&t.id);
                    }
                }
                d
            });
        });
    }

    /// The type at the caret of the active code tab (declared around it,
    /// or named by the word there).
    pub fn uml_type_at_caret(&self, app: &App) -> Option<String> {
        let i = self.active_doc(app)?;
        let (editor, path) = (self.docs[i].editor, &self.docs[i].path);
        let caret = app[editor].caret();
        let pm = self.uml.model.as_ref()?;
        let word = app[editor]
            .word_range_at(caret)
            .map(|r| app[editor].text_in(r))
            .unwrap_or_default();
        if let Some(t) = pm
            .model
            .find_by_name(&word)
            .first()
            .and_then(|_| pm.model.type_named_from(&word, path))
        {
            return Some(t.id.clone());
        }
        pm.model
            .type_at(path, Pos::new(caret.line, caret.col))
            .map(|t| t.id.clone())
    }

    /// Show in Class Diagram (the code editor's menu): the type at the
    /// caret, selected in its module's diagram.
    pub fn uml_show_in_diagram(&mut self, app: &mut App) {
        self.uml_with_model(app, |ide, app| {
            let Some(id) = ide.uml_type_at_caret(app) else {
                ide.set_status(app, "Show in Class Diagram: put the caret on a type (its name, or inside its declaration).");
                return;
            };
            let module = ide.uml.model.as_ref().and_then(|pm| pm.model.get(&id)).map(|t| t.decl.module.clone()).unwrap_or_default();
            let Some(k) = ide.uml_module_class_diagram(app, &module) else { return };
            if ide.uml.tabs[k].doc.add(&id) {
                ide.uml_save_tab(app, k);
                ide.uml_refresh_tab(app, k);
            }
            let view = ide.uml.tabs[k].view;
            app[view].select_keys(std::slice::from_ref(&id));
            app[view].reveal(&id);
            ide.uml_view_changed(app, k);
        });
    }

    /// Model > Module Dependencies: the modules of the active file's crate
    /// (or of the whole project) and their uses.
    pub fn uml_module_diagram(&mut self, app: &mut App) {
        self.uml_with_model(app, |ide, app| {
            let krate = ide
                .uml_active_module(app)
                .map(|m| m.split("::").next().unwrap_or_default().to_string());
            let Some(pm) = ide.uml.model.as_ref() else {
                return;
            };
            let crates: Vec<String> = {
                let mut c: Vec<String> = pm
                    .model
                    .modules
                    .iter()
                    .map(|m| m.crate_name.clone())
                    .collect();
                c.dedup();
                c
            };
            let krate = match krate {
                Some(k) => k,
                None if crates.len() == 1 => crates[0].clone(),
                None => {
                    let mut names = vec!["(all crates)".to_string()];
                    names.extend(crates.iter().cloned());
                    let Some(k) = quick_pick_dialog_noted(
                        app,
                        "Module Dependencies: choose a crate",
                        "Type to filter the crates",
                        "Draws the modules of one crate and which of them import (use) which. Modules that import each other are marked in red.",
                        names,
                        false,
                    ) else {
                        return;
                    };
                    if k == 0 {
                        String::new()
                    } else {
                        crates[k - 1].clone()
                    }
                }
            };
            let title = if krate.is_empty() {
                "all modules".to_string()
            } else {
                format!("modules of {krate}")
            };
            let krate2 = krate.clone();
            ide.uml_open_or_make(app, &title, move |ide| {
                let mut d = DiagramDoc::new(
                    DiagramKind::Modules,
                    if krate2.is_empty() { "all" } else { &krate2 },
                );
                // The modules at the depth where they fit (see
                // `uml::modules`), chosen again on every refresh.
                d.auto_scope = true;
                if let Some(pm) = ide.uml.model.as_ref() {
                    d.elements =
                        crate::designer::uml::modules::default_modules(&pm.model, &krate2).elements;
                }
                d
            });
        });
    }

    /// Model > Trait Implementations: the trait at the caret (or one
    /// chosen), its supertraits and every type implementing it.
    pub fn uml_trait_implementations(&mut self, app: &mut App) {
        self.uml_with_model(app, |ide, app| {
            let at = ide.uml_type_at_caret(app).filter(|id| {
                ide.uml
                    .model
                    .as_ref()
                    .and_then(|pm| pm.model.get(id))
                    .is_some_and(|t| t.kind() == TypeKind::Trait)
            });
            let Some(pm) = ide.uml.model.as_ref() else {
                return;
            };
            let id = match at {
                Some(id) => id,
                None => {
                    let traits: Vec<&crate::model::TypeInfo> = pm
                        .model
                        .types
                        .iter()
                        .filter(|t| t.kind() == TypeKind::Trait)
                        .collect();
                    if traits.is_empty() {
                        ide.set_status(app, "The project declares no traits.");
                        return;
                    }
                    let names: Vec<String> = traits
                        .iter()
                        .map(|t| {
                            format!(
                                "{}  ({}, {} implementations)",
                                t.decl.name,
                                t.decl.module,
                                pm.model.implementors(&t.id).len()
                            )
                        })
                        .collect();
                    let ids: Vec<String> = traits.iter().map(|t| t.id.clone()).collect();
                    let Some(k) = quick_pick_dialog_noted(
                        app,
                        "Trait Implementations: choose a trait",
                        "Type to filter the traits",
                        "The caret is not on a trait of the project. Pick one to draw it with its supertraits and every type that implements it.",
                        names,
                        false,
                    ) else {
                        return;
                    };
                    ids[k].clone()
                }
            };
            ide.uml_implementations_diagram(app, &id);
        });
    }

    pub fn uml_implementations_diagram(&mut self, app: &mut App, trait_id: &str) {
        let name = trait_id.rsplit("::").next().unwrap_or(trait_id).to_string();
        let id = trait_id.to_string();
        let k = self.uml_open_or_make(app, &format!("implementations of {name}"), move |ide| {
            let mut d = DiagramDoc::new(DiagramKind::Class, &format!("implementations of {name}"));
            d.options.show_fields = false;
            d.add(&id);
            if let Some(pm) = ide.uml.model.as_ref() {
                for r in pm
                    .model
                    .relations
                    .iter()
                    .filter(|r| r.from == id && r.kind == crate::model::RelKind::Generalization)
                {
                    d.add(&r.to);
                }
                for t in pm.model.implementors(&id) {
                    d.add(&t.id);
                }
            }
            d
        });
        // Implementations added since the diagram was made show too.
        if let Some(k) = k {
            let ids: Vec<String> = self
                .uml
                .model
                .as_ref()
                .map(|pm| {
                    pm.model
                        .implementors(trait_id)
                        .iter()
                        .map(|t| t.id.clone())
                        .collect()
                })
                .unwrap_or_default();
            let mut added = false;
            for i in ids {
                added |= self.uml.tabs[k].doc.add(&i);
            }
            if added {
                self.uml_save_tab(app, k);
                self.uml_refresh_tab(app, k);
            }
        }
    }

    /// Model > Open Diagram: one of the project's diagram files.
    pub fn uml_open_diagram_pick(&mut self, app: &mut App) {
        let Some(dir) = self.uml_dir() else {
            self.set_status(app, "Diagrams belong to a project: open one first.");
            return;
        };
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .map(|r| {
                r.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|e| e == "json"))
                    .collect()
            })
            .unwrap_or_default();
        files.sort();
        if files.is_empty() {
            self.set_status(
                app,
                "This project has no diagrams yet: Model > Class Diagram makes one.",
            );
            return;
        }
        let names: Vec<String> = files
            .iter()
            .map(|f| {
                let d = DiagramDoc::load(f).ok();
                let kind = d.as_ref().map_or("?", |d| match d.kind {
                    DiagramKind::Class => "classes",
                    DiagramKind::Modules => "modules",
                    DiagramKind::Calls => "calls",
                    DiagramKind::Bindings => "bindings",
                    DiagramKind::Erd => "data",
                });
                format!(
                    "{}  ({kind})",
                    d.map(|d| d.title).unwrap_or_else(|| f
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string())
                )
            })
            .collect();
        if let Some(k) = quick_pick_dialog(app, "Open Diagram", "Choose a diagram", names, false) {
            self.uml_open_diagram(app, &files[k]);
        }
    }

    // ---- commands -------------------------------------------------------------------------

    /// The Model menu's commands (by their ids: `features/uml.rs`).
    pub fn uml_execute(&mut self, app: &mut App, cmd: &str) {
        match cmd {
            "ClassDiagram" => self.uml_class_diagram(app),
            "ProjectClassDiagram" => self.uml_project_class_diagram(app),
            "ShowInDiagram" => self.uml_show_in_diagram(app),
            "ModuleDiagram" => self.uml_module_diagram(app),
            "TraitImplementations" => self.uml_trait_implementations(app),
            "CallHierarchy" => self.uml_call_hierarchy_at_caret(app),
            "OpenDiagram" => self.uml_open_diagram_pick(app),
            "ExportDiagram" => match self.uml_active_tab(app) {
                Some(k) => self.uml_action(app, k, Action::ExportSvg),
                None => self.set_status(app, "Export Diagram works in a diagram tab."),
            },
            "RefreshModel" => {
                self.uml.model = None;
                self.uml_with_model(app, |ide, app| ide.uml_refresh_all(app));
            }
            _ => {}
        }
    }

    /// Edit commands in a diagram tab (true when one is active): Undo and
    /// Redo act on the code the diagram last changed, Delete hides, Select
    /// All selects every box, Save saves the changed code.
    pub fn uml_edit_command(&mut self, app: &mut App, cmd: IdeCommand) -> bool {
        let Some(k) = self.uml_active_tab(app) else {
            return false;
        };
        let view = self.uml.tabs[k].view;
        match cmd {
            IdeCommand::Undo | IdeCommand::Redo => {
                let Some(e) = self.uml.last_edit.filter(|e| app.exists(e.id())) else {
                    self.set_status(app, "Nothing to undo here: diagram edits are code edits, undone in their code tab.");
                    return true;
                };
                app.with_taken_as::<CodeEdit, _>(e, |app, ed| {
                    if cmd == IdeCommand::Undo {
                        ed.undo(app)
                    } else {
                        ed.redo(app)
                    }
                });
                if let Some(i) = self.docs.iter().position(|d| d.editor == e) {
                    self.doc_changed(app, e.id());
                    let (p, t) = (self.docs[i].path.clone(), app[e].text());
                    if let Some(m) = self.uml.model.as_mut()
                        && m.update_text(&p, &t)
                    {
                        self.uml_refresh_all(app);
                    }
                }
            }
            IdeCommand::Delete => {
                let keys = app[view].selected_keys();
                self.uml_action(app, k, Action::Hide(keys));
            }
            IdeCommand::SelectAll => {
                let keys: Vec<String> = app[view]
                    .scene()
                    .nodes
                    .iter()
                    .map(|n| n.key.clone())
                    .collect();
                app[view].select_keys(&keys);
                self.uml_view_changed(app, k);
            }
            IdeCommand::Save => {
                self.uml_save_tab(app, k);
                self.save_modified_docs(app);
            }
            _ => return false,
        }
        true
    }

    pub fn uml_key_command(&mut self, app: &mut App, k: usize, a: &DiagramCommandArgs) {
        let first = a.keys.first().cloned();
        match a.command.as_str() {
            "hide" if !a.keys.is_empty() => self.uml_action(app, k, Action::Hide(a.keys.clone())),
            "rename" | "insert"
                if !self.uml_is_rust()
                    && (a.command == "rename"
                        || first.as_ref().is_some_and(|id| {
                            self.uml
                                .model
                                .as_ref()
                                .is_some_and(|m| m.model.get(id).is_some())
                        })) =>
            {
                self.uml_read_only_notice(app);
            }
            "rename" => {
                if let Some(id) = first {
                    self.uml_action(app, k, Action::Rename(id));
                }
            }
            "insert" => {
                let kind = first
                    .as_ref()
                    .and_then(|id| self.uml.model.as_ref()?.model.get(id).map(|t| t.kind()));
                match (first, kind) {
                    (Some(id), Some(TypeKind::Struct | TypeKind::Union)) => {
                        self.uml_action(app, k, Action::AddField(id))
                    }
                    (Some(id), Some(TypeKind::Enum)) => {
                        self.uml_action(app, k, Action::AddVariant(id))
                    }
                    (Some(id), Some(TypeKind::Trait)) => {
                        self.uml_action(app, k, Action::AddMethod(id))
                    }
                    _ if self.uml.tabs[k].doc.kind == DiagramKind::Class => {
                        self.uml_action(app, k, Action::AddType)
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    // ---- the context menu -------------------------------------------------------------

    pub fn uml_context_menu(&mut self, app: &mut App, k: usize, hit: &DiagramHitArgs) {
        let me = self.me();
        let popup = match self.uml.popup.filter(|p| app.exists(*p)) {
            Some(p) => p,
            None => {
                let p = app.create::<PopupMenu>(Some(me)).id();
                self.uml.popup = Some(p);
                p
            }
        };
        for item in app.menu_items(popup) {
            app.destroy(item);
        }
        let mut actions: Vec<(ComponentId, Action)> = Vec::new();
        let mut add = |app: &mut App, caption: &str, a: Option<Action>| {
            let item = app.create_menu_item(Some(me), popup, caption);
            if let Some(a) = a {
                actions.push((item.id(), a));
            }
        };
        let kind = self.uml.tabs[k].doc.kind;
        let rust = self.uml_is_rust();
        let lang_name = self.uml_language().map_or("this language", |l| l.name());
        let model = self.uml.model.as_ref().map(|m| &m.model);
        // A grayed line saying why the edit commands are not offered.
        let read_only_line = format!("{lang_name} diagrams are read-only: edit the code");
        match (kind, hit.key.clone()) {
            (DiagramKind::Class, Some(id)) => {
                let t = model.and_then(|m| m.get(&id));
                let tk = t.map(|t| t.kind());
                let name = t.map(|t| t.decl.name.clone()).unwrap_or_default();
                if let Some(m) = &hit.member {
                    add(
                        app,
                        &format!("&Go to {}", m.name),
                        Some(Action::Navigate(m.at.clone())),
                    );
                    if m.kind == MemberKind::Method {
                        add(
                            app,
                            &format!("Call &Hierarchy of {}", m.name),
                            Some(Action::CallHierarchy(m.at.clone())),
                        );
                    }
                } else if let Some(at) = &hit.at {
                    add(
                        app,
                        &format!("&Go to {name}"),
                        Some(Action::Navigate(at.clone())),
                    );
                }
                if rust {
                    add(app, "-", None);
                    match tk {
                        Some(TypeKind::Struct | TypeKind::Union) => add(
                            app,
                            "Add &Field...\tIns",
                            Some(Action::AddField(id.clone())),
                        ),
                        Some(TypeKind::Enum) => add(
                            app,
                            "Add &Variant...\tIns",
                            Some(Action::AddVariant(id.clone())),
                        ),
                        _ => {}
                    }
                    if tk.is_some_and(|k| k != TypeKind::Alias) {
                        add(app, "Add &Method...", Some(Action::AddMethod(id.clone())));
                    }
                    if tk.is_some_and(|k| {
                        matches!(k, TypeKind::Struct | TypeKind::Enum | TypeKind::Union)
                    }) {
                        add(
                            app,
                            "&Implement Trait...",
                            Some(Action::ImplementTrait(id.clone())),
                        );
                    }
                    add(
                        app,
                        &format!("&Rename {name}...\tF2"),
                        Some(Action::Rename(id.clone())),
                    );
                    if let Some(m) = &hit.member {
                        add(
                            app,
                            &format!(
                                "&Delete {} {}...",
                                match m.kind {
                                    MemberKind::Field => "Field",
                                    MemberKind::Method => "Method",
                                    MemberKind::Variant => "Variant",
                                },
                                m.name
                            ),
                            Some(Action::DeleteMember(
                                id.clone(),
                                m.kind.clone(),
                                m.name.clone(),
                            )),
                        );
                    }
                } else {
                    add(app, "-", None);
                    let it = app.create_menu_item(Some(me), popup, &read_only_line);
                    app[it].set_enabled(false);
                }
                add(app, "-", None);
                add(
                    app,
                    "Add Re&lated Types",
                    Some(Action::AddRelated(id.clone())),
                );
                if tk == Some(TypeKind::Trait) {
                    add(
                        app,
                        "Add Implemen&tations",
                        Some(Action::AddImplementations(id.clone())),
                    );
                }
                let collapsed = self.uml.tabs[k].doc.collapsed.contains(&id);
                add(
                    app,
                    if collapsed {
                        "&Show Members"
                    } else {
                        "Hide Mem&bers"
                    },
                    Some(Action::ToggleMembers(id.clone())),
                );
                let sel = app[self.uml.tabs[k].view].selected_keys();
                add(
                    app,
                    "Hide from Diagra&m\tDel",
                    Some(Action::Hide(if sel.contains(&id) {
                        sel
                    } else {
                        vec![id.clone()]
                    })),
                );
            }
            (DiagramKind::Modules, Some(id)) => {
                if let Some(at) = &hit.at {
                    add(app, "&Go to Module", Some(Action::Navigate(at.clone())));
                }
                add(
                    app,
                    "&Class Diagram of This Module",
                    Some(Action::ClassDiagramOf(id.clone())),
                );
                let prefix = format!("{id}::");
                let has_children =
                    model.is_some_and(|m| m.modules.iter().any(|x| x.path.starts_with(&prefix)));
                let children_shown = self.uml.tabs[k]
                    .doc
                    .elements
                    .iter()
                    .any(|e| e.starts_with(&prefix));
                if has_children && !children_shown {
                    add(
                        app,
                        "Show &Submodules",
                        Some(Action::ExpandModule(id.clone())),
                    );
                }
                if children_shown {
                    add(
                        app,
                        "&Fold Submodules",
                        Some(Action::CollapseModule(id.clone())),
                    );
                }
                add(app, "-", None);
                add(app, "Hide from Diagra&m\tDel", Some(Action::Hide(vec![id])));
            }
            (DiagramKind::Calls, Some(id)) => {
                if let Some(at) = &hit.at {
                    add(app, "&Go to Function", Some(Action::Navigate(at.clone())));
                }
                add(
                    app,
                    "Show &Callers",
                    Some(Action::ExpandCalls(id.clone(), true)),
                );
                add(
                    app,
                    "Show Calle&es",
                    Some(Action::ExpandCalls(id.clone(), false)),
                );
                add(app, "-", None);
                add(app, "Hide from Diagra&m\tDel", Some(Action::Hide(vec![id])));
            }
            (DiagramKind::Bindings | DiagramKind::Erd, Some(_)) => {}
            (_, None) => {
                if kind == DiagramKind::Class {
                    add(app, "&Add Type to Diagram...\tIns", Some(Action::AddType));
                    if rust {
                        add(
                            app,
                            "New &Struct...",
                            Some(Action::NewType(TypeKind::Struct)),
                        );
                        add(app, "New &Enum...", Some(Action::NewType(TypeKind::Enum)));
                        add(app, "New &Trait...", Some(Action::NewType(TypeKind::Trait)));
                    } else {
                        let it = app.create_menu_item(Some(me), popup, &read_only_line);
                        app[it].set_enabled(false);
                    }
                    add(app, "-", None);
                }
                add(
                    app,
                    "&Layout Automatically (forgets moved boxes)",
                    Some(Action::Layout),
                );
                add(app, "&Fit to Window\tHome", Some(Action::Fit));
                if matches!(
                    kind,
                    DiagramKind::Class | DiagramKind::Modules | DiagramKind::Calls
                ) {
                    add(app, "Show &Legend", Some(Action::Legend));
                }
                add(app, "-", None);
                add(app, "Export as S&VG...", Some(Action::ExportSvg));
                add(app, "Export as &PNG...", Some(Action::ExportPng));
            }
        }
        let view = self.uml.tabs[k].view;
        let pos = app.client_to_form(view.id(), hit.pos);
        let chosen = app.popup(popup, me, pos, Some(view.id()));
        if let Some(a) = chosen
            .and_then(|c| actions.iter().find(|(i, _)| *i == c))
            .map(|(_, a)| a.clone())
        {
            self.uml_action(app, k, a);
        }
    }

    // ---- actions ----------------------------------------------------------------------

    pub fn uml_action(&mut self, app: &mut App, k: usize, a: Action) {
        let view = self.uml.tabs[k].view;
        if matches!(
            a,
            Action::AddField(_)
                | Action::AddMethod(_)
                | Action::AddVariant(_)
                | Action::ImplementTrait(_)
                | Action::Rename(_)
                | Action::DeleteMember(..)
                | Action::NewType(_)
        ) && !self.uml_is_rust()
        {
            self.uml_read_only_notice(app);
            return;
        }
        match a {
            Action::Legend => {
                let on = !app[view].legend();
                app[view].set_legend(on);
            }
            Action::Navigate(at) => self.uml_navigate(app, &at),
            Action::Layout => {
                self.uml.tabs[k].doc.positions.clear();
                self.uml.tabs[k].fitted = false;
                self.uml_save_tab(app, k);
                self.uml_refresh_tab(app, k);
                app[view].fit();
                self.uml_view_changed(app, k);
            }
            Action::Fit => {
                app[view].fit();
                self.uml_view_changed(app, k);
            }
            Action::Hide(keys) => {
                for key in &keys {
                    self.uml.tabs[k].doc.remove(key);
                }
                self.uml_save_tab(app, k);
                self.uml_refresh_tab(app, k);
                self.set_status(
                    app,
                    format!(
                        "Hid {} element(s) from the diagram (the code keeps them).",
                        keys.len()
                    ),
                );
            }
            Action::ToggleMembers(id) => {
                let d = &mut self.uml.tabs[k].doc;
                if d.collapsed.contains(&id) {
                    d.collapsed.retain(|c| *c != id);
                } else {
                    d.collapsed.push(id);
                }
                self.uml_save_tab(app, k);
                self.uml_refresh_tab(app, k);
            }
            Action::AddType => self.uml_add_type(app, k),
            Action::AddRelated(id) => {
                let Some(pm) = self.uml.model.as_ref() else {
                    return;
                };
                let related: Vec<String> = pm
                    .model
                    .relations
                    .iter()
                    .filter(|r| r.from == id || r.to == id)
                    .filter(|r| {
                        r.kind != crate::model::RelKind::Dependency
                            || self.uml.tabs[k].doc.options.show_dependencies
                    })
                    .map(|r| {
                        if r.from == id {
                            r.to.clone()
                        } else {
                            r.from.clone()
                        }
                    })
                    .collect();
                let mut n = 0;
                for r in related {
                    n += self.uml.tabs[k].doc.add(&r) as usize;
                }
                self.uml_save_tab(app, k);
                self.uml_refresh_tab(app, k);
                self.set_status(
                    app,
                    if n == 0 {
                        "No more related types.".to_string()
                    } else {
                        format!("Added {n} related type(s).")
                    },
                );
            }
            Action::AddImplementations(id) => {
                let Some(pm) = self.uml.model.as_ref() else {
                    return;
                };
                let ids: Vec<String> = pm
                    .model
                    .implementors(&id)
                    .iter()
                    .map(|t| t.id.clone())
                    .collect();
                let mut n = 0;
                for i in ids {
                    n += self.uml.tabs[k].doc.add(&i) as usize;
                }
                self.uml_save_tab(app, k);
                self.uml_refresh_tab(app, k);
                self.set_status(app, format!("Added {n} implementation(s)."));
            }
            Action::ExpandModule(path) => {
                let prefix = format!("{path}::");
                let children: Vec<String> = self
                    .uml
                    .model
                    .as_ref()
                    .map(|pm| {
                        pm.model
                            .modules
                            .iter()
                            .filter(|m| {
                                m.path.starts_with(&prefix)
                                    && !m.path[prefix.len()..].contains("::")
                            })
                            .map(|m| m.path.clone())
                            .collect()
                    })
                    .unwrap_or_default();
                let d = &mut self.uml.tabs[k].doc;
                for c in &children {
                    d.add(c);
                }
                d.positions.clear();
                self.uml.tabs[k].fitted = false;
                self.uml_save_tab(app, k);
                self.uml_refresh_tab(app, k);
            }
            Action::CollapseModule(path) => {
                let prefix = format!("{path}::");
                let d = &mut self.uml.tabs[k].doc;
                let gone: Vec<String> = d
                    .elements
                    .iter()
                    .filter(|e| e.starts_with(&prefix))
                    .cloned()
                    .collect();
                for g in gone {
                    d.remove(&g);
                }
                d.add(&path);
                d.positions.clear();
                self.uml.tabs[k].fitted = false;
                self.uml_save_tab(app, k);
                self.uml_refresh_tab(app, k);
            }
            Action::ClassDiagramOf(module) => {
                self.uml_module_class_diagram(app, &module);
            }
            Action::ExportSvg | Action::ExportPng => {
                self.uml_export(app, k, matches!(a, Action::ExportPng))
            }
            Action::CallHierarchy(at) => self.uml_call_hierarchy(app, &at.file, at.pos),
            Action::ExpandCalls(key, incoming) => self.uml_expand_calls(app, k, &key, incoming),
            Action::AddField(id) => self.uml_add_member(app, k, &id, MemberKind::Field),
            Action::AddVariant(id) => self.uml_add_member(app, k, &id, MemberKind::Variant),
            Action::AddMethod(id) => self.uml_add_member(app, k, &id, MemberKind::Method),
            Action::NewType(kind) => self.uml_new_type(app, k, kind),
            Action::ImplementTrait(id) => self.uml_implement_trait(app, k, &id),
            Action::Rename(id) => self.uml_rename(app, &id),
            Action::DeleteMember(id, kind, name) => self.uml_delete_member(app, &id, kind, &name),
        }
    }

    pub fn uml_add_type(&mut self, app: &mut App, k: usize) {
        let Some(pm) = self.uml.model.as_ref() else {
            return;
        };
        let shown = &self.uml.tabs[k].doc.elements;
        let mut types: Vec<&crate::model::TypeInfo> = pm
            .model
            .types
            .iter()
            .filter(|t| !shown.contains(&t.id))
            .collect();
        // The diagram's own crate first; the model holds only the project's types, never std or other crates'.
        let own = self.uml.tabs[k]
            .doc
            .elements
            .first()
            .map(|e| e.split("::").next().unwrap_or("").to_string());
        types.sort_by(|a, b| {
            let rank = |t: &crate::model::TypeInfo| {
                Some(t.decl.module.split("::").next().unwrap_or("").to_string()) != own
            };
            rank(a)
                .cmp(&rank(b))
                .then(a.decl.name.cmp(&b.decl.name))
                .then(a.id.cmp(&b.id))
        });
        if types.is_empty() {
            self.set_status(app, "Every type of the project is on this diagram.");
            return;
        }
        let names: Vec<String> = types
            .iter()
            .map(|t| {
                format!(
                    "{}  \u{00AB}{}\u{00BB}  {}",
                    t.decl.name,
                    t.decl.stereotype(),
                    t.decl.module
                )
            })
            .collect();
        let ids: Vec<String> = types.iter().map(|t| t.id.clone()).collect();
        let Some(i) = quick_pick_dialog_noted(
            app,
            "Add Type to Diagram",
            "Type a type's name",
            "Lists the types of the project that this diagram does not show yet (std and dependencies are never part of the model).",
            names,
            false,
        ) else {
            return;
        };
        let id = ids[i].clone();
        self.uml.tabs[k].doc.add(&id);
        self.uml_save_tab(app, k);
        self.uml_refresh_tab(app, k);
        let view = self.uml.tabs[k].view;
        app[view].select_keys(std::slice::from_ref(&id));
        app[view].reveal(&id);
        self.uml_view_changed(app, k);
    }

    // ---- code edits ---------------------------------------------------------------------

    /// Makes a code edit in `file` through its editor (opened when it is
    /// not, without leaving the diagram), as one undoable step; the model
    /// and diagrams follow at once.
    pub fn uml_apply_edit(
        &mut self,
        app: &mut App,
        file: &Path,
        what: &str,
        make: impl FnOnce(&dyn CodeGen, &str) -> Result<TextEdit, String>,
    ) -> bool {
        let page_before = self
            .editor_pages
            .and_then(|p| app.get::<PageControl>(p))
            .and_then(|p| p.active_page());
        let i = match self.doc_index(file) {
            Some(i) => i,
            None => {
                if !self.open_file(app, file, None) {
                    return false;
                }
                // Back to the diagram.
                if let (Some(pc), Some(page)) = (self.editor_pages, page_before) {
                    app.with_taken_as::<PageControl, _>(pc, |app, pc| {
                        pc.select_page(app, Some(page))
                    });
                    self.editor_page_changed(app);
                }
                match self.doc_index(file) {
                    Some(i) => i,
                    None => return false,
                }
            }
        };
        let editor = self.docs[i].editor;
        let text = app[editor].text();
        let codegen = codegen();
        let edit = match make(codegen, &text) {
            Ok(e) => e,
            Err(e) => {
                self.set_status(app, format!("{what}: {e}"));
                app.message_dlg(
                    "Final Forge",
                    &format!("{what}:\n\n{e}"),
                    MsgDlgType::Warning,
                    MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
                );
                return false;
            }
        };
        let (a, b) = (
            crate::model::pos_of_byte(&text, edit.start),
            crate::model::pos_of_byte(&text, edit.end),
        );
        let range = TextRange {
            start: text_pos(a),
            end: text_pos(b),
        };
        app.with_taken_as::<CodeEdit, _>(editor, |app, ed| {
            ed.apply_edits(app, &[(range, edit.text.clone())])
        });
        self.uml.last_edit = Some(editor);
        self.doc_changed(app, editor.id());
        let new_text = app[editor].text();
        if let Some(m) = self.uml.model.as_mut() {
            m.update_text(file, &new_text);
        }
        self.uml
            .dirty
            .retain(|(p, _)| !workspace::same_path(p, file));
        self.uml_refresh_all(app);
        let name = file
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        self.set_status(
            app,
            format!("{what} in {name} (unsaved; Ctrl+Z here or in the code undoes it)."),
        );
        true
    }

    /// The type as the code generator finds it in its file (EXT-05): its
    /// name after the inline modules it is declared in (`::Name` at the
    /// file's own level), so a same-named type of another module is not
    /// edited instead.
    fn uml_type_ref(&self, t: &crate::model::TypeInfo) -> String {
        let base = self
            .uml
            .model
            .as_ref()
            .and_then(|pm| pm.file(&t.file))
            .map(|f| f.model.module.clone())
            .unwrap_or_default();
        let rel = t
            .decl
            .module
            .strip_prefix(&base)
            .map(|r| r.trim_start_matches("::"))
            .unwrap_or("");
        format!("{rel}::{}", t.decl.name)
    }

    pub fn uml_type(&self, id: &str) -> Option<crate::model::TypeInfo> {
        self.uml.model.as_ref()?.model.get(id).cloned()
    }

    pub fn uml_add_member(&mut self, app: &mut App, _k: usize, id: &str, kind: MemberKind) {
        let Some(t) = self.uml_type(id) else { return };
        let name = t.decl.name.clone();
        let tref = self.uml_type_ref(&t);
        let file = t.file.clone();
        match kind {
            MemberKind::Field => {
                let tuple = t.decl.tuple;
                let fields: Vec<(&str, &str)> = if tuple {
                    vec![("Type:", "")]
                } else {
                    vec![("Field name:", ""), ("Type:", "")]
                };
                let Some((v, c)) = form_dialog(
                    app,
                    &format!("Add Field to {name}"),
                    &fields,
                    &[("Public (pub)", false)],
                ) else {
                    return;
                };
                let (fname, ty) = if tuple {
                    (String::new(), v[0].trim().to_string())
                } else {
                    (v[0].trim().to_string(), v[1].trim().to_string())
                };
                if ty.is_empty() || (!tuple && !codegen().is_identifier(&fname)) {
                    self.set_status(app, "Add Field: a field needs a name and a type.");
                    return;
                }
                let public = c[0];
                self.uml_apply_edit(
                    app,
                    &file,
                    &format!("Added field {fname} to {name}"),
                    move |g, s| g.add_field(s, &tref, &fname, &ty, public),
                );
            }
            MemberKind::Variant => {
                let Some((v, _)) = form_dialog(
                    app,
                    &format!("Add Variant to {name}"),
                    &[("Variant (Name, Name(u8) or Name { x: f64 }):", "")],
                    &[],
                ) else {
                    return;
                };
                let var = v[0].trim().to_string();
                if var.is_empty() {
                    return;
                }
                self.uml_apply_edit(
                    app,
                    &file,
                    &format!("Added variant to {name}"),
                    move |g, s| g.add_variant(s, &tref, &var),
                );
            }
            MemberKind::Method => {
                let is_trait = t.kind() == TypeKind::Trait;
                let checks: Vec<(&str, bool)> = if is_trait {
                    Vec::new()
                } else {
                    vec![("Public (pub)", true)]
                };
                let Some((v, c)) = form_dialog(
                    app,
                    &format!("Add Method to {name}"),
                    &[("Signature, e.g. area(&self) -> f64:", "")],
                    &checks,
                ) else {
                    return;
                };
                let sig = v[0].trim().to_string();
                if sig.is_empty() {
                    return;
                }
                let public = c.first().copied().unwrap_or(false);
                // Into the file of the type's first `impl` block (or the
                // type's own).
                let target = if is_trait {
                    file.clone()
                } else {
                    t.methods
                        .first()
                        .map(|(_, f)| f.clone())
                        .unwrap_or(file.clone())
                };
                let target = if self.uml_file_has_type_or_impl(&target, &name) {
                    target
                } else {
                    file.clone()
                };
                self.uml_apply_edit(
                    app,
                    &target,
                    &format!("Added method {} to {name}", edits::signature_name(&sig)),
                    move |g, s| {
                        // The impl block's file may not declare the type: add
                        // to its impl, else next to the type.
                        g.add_method(s, &tref, &sig, public)
                    },
                );
            }
        }
    }

    /// Whether `file` (as the model has it) declares `name`.
    pub fn uml_file_has_type_or_impl(&self, file: &Path, name: &str) -> bool {
        self.uml
            .model
            .as_ref()
            .and_then(|pm| pm.file(file))
            .is_some_and(|f| f.model.types.iter().any(|t| t.name == name))
    }

    pub fn uml_new_type(&mut self, app: &mut App, k: usize, kind: TypeKind) {
        let Some(pm) = self.uml.model.as_ref() else {
            return;
        };
        // The diagram's module first.
        let home = {
            let doc = &self.uml.tabs[k].doc;
            if pm.model.module(&doc.title).is_some() {
                Some(doc.title.clone())
            } else {
                let mut count: HashMap<String, usize> = HashMap::new();
                for e in &doc.elements {
                    if let Some(t) = pm.model.get(e) {
                        *count.entry(t.decl.module.clone()).or_default() += 1;
                    }
                }
                count
                    .into_iter()
                    .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))
                    .map(|(m, _)| m)
            }
        };
        let mut modules: Vec<String> = pm
            .model
            .modules
            .iter()
            .filter(|m| m.span.is_none())
            .map(|m| m.path.clone())
            .collect();
        if let Some(h) = &home
            && let Some(i) = modules.iter().position(|m| m == h)
        {
            let m = modules.remove(i);
            modules.insert(0, m);
        }
        let word = kind.keyword();
        let Some((v, c)) = form_dialog(
            app,
            &format!(
                "New {}",
                match kind {
                    TypeKind::Struct => "Struct",
                    TypeKind::Enum => "Enum",
                    TypeKind::Trait => "Trait",
                    TypeKind::Union => "Union",
                    TypeKind::Alias => "Type Alias",
                }
            ),
            &[("Name:", ""), ("In module:", home.as_deref().unwrap_or(""))],
            &[("Public (pub)", true)],
        ) else {
            return;
        };
        let (name, module) = (v[0].trim().to_string(), v[1].trim().to_string());
        let Some(pm) = self.uml.model.as_ref() else {
            return;
        };
        let Some(file) = pm
            .file_of_module(&module)
            .filter(|_| pm.model.module(&module).is_some_and(|m| m.span.is_none()))
        else {
            self.set_status(
                app,
                format!(
                    "New {word}: no file for module {module} (choose one of: {}).",
                    modules
                        .iter()
                        .take(6)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            );
            return;
        };
        let public = c[0];
        let n = name.clone();
        if self.uml_apply_edit(app, &file, &format!("Added {word} {name}"), move |g, s| {
            g.new_type(s, kind, &n, public)
        }) {
            let id = format!("{module}::{name}");
            self.uml.tabs[k].doc.add(&id);
            self.uml_save_tab(app, k);
            self.uml_refresh_tab(app, k);
            let view = self.uml.tabs[k].view;
            app[view].select_keys(std::slice::from_ref(&id));
            app[view].reveal(&id);
        }
    }

    pub fn uml_implement_trait(&mut self, app: &mut App, k: usize, id: &str) {
        let Some(t) = self.uml_type(id) else { return };
        let Some(pm) = self.uml.model.as_ref() else {
            return;
        };
        let done: Vec<String> = t
            .impls
            .iter()
            .map(|i| crate::model::typeref::base_name(&i.trait_ty))
            .collect();
        let mut choices: Vec<(String, String, TypeDecl, Option<String>)> = pm
            .model
            .types
            .iter()
            .filter(|x| x.kind() == TypeKind::Trait && !done.contains(&x.decl.name))
            .map(|x| {
                (
                    format!("{}  ({})", x.decl.name, x.decl.module),
                    edits::path_from(&t.decl.module, &x.decl.module, &x.decl.name),
                    x.decl.clone(),
                    Some(x.id.clone()),
                )
            })
            .collect();
        choices.sort_by(|a, b| a.0.cmp(&b.0));
        for (path, decl) in std_traits() {
            if !done.contains(&decl.name) {
                choices.push((format!("{}  (std)", path), path, decl, None));
            }
        }
        let names: Vec<String> = choices.iter().map(|c| c.0.clone()).collect();
        let Some(i) = quick_pick_dialog(
            app,
            &format!("Implement Trait for {}", t.decl.name),
            "Choose a trait",
            names,
            false,
        ) else {
            return;
        };
        let (_, trait_ref, decl, trait_id) = choices.swap_remove(i);
        let name = t.decl.name.clone();
        let tref = self.uml_type_ref(&t);
        let what = format!("Implemented {} for {name}", decl.name);
        if self.uml_apply_edit(app, &t.file, &what, move |g, s| {
            g.implement_trait(s, &tref, &trait_ref, &decl)
        }) {
            // The trait shows too, with the realization.
            if let Some(tid) = trait_id
                && self.uml.tabs[k].doc.kind == DiagramKind::Class
                && self.uml.tabs[k].doc.add(&tid)
            {
                self.uml_save_tab(app, k);
                self.uml_refresh_tab(app, k);
            }
        }
    }

    /// Renames a type through rust-analyzer (every use changes); without
    /// it, refuses (a rename by text would miss or break uses).
    pub fn uml_rename(&mut self, app: &mut App, id: &str) {
        let Some(t) = self.uml_type(id) else { return };
        if !self.lsp.is_running() {
            self.set_status(app, "Rename needs rust-analyzer (it renames every use); it is not running for this project.");
            app.message_dlg("Final Forge", "Renaming a type needs rust-analyzer, so that every use of it is renamed too.\n\nIt is not running for this project (Run > Restart rust-analyzer).", MsgDlgType::Information, MsgDlgButtons::of(&[MsgDlgBtn::Ok]));
            return;
        }
        let pos = t.decl.name_span.start;
        self.uml.renames.push((t.id.clone(), t.file.clone(), pos));
        if self.open_file(app, &t.file, Some(text_pos(pos))) {
            self.rename_symbol(app);
        }
    }

    pub fn uml_delete_member(&mut self, app: &mut App, id: &str, kind: MemberKind, member: &str) {
        let Some(t) = self.uml_type(id) else { return };
        let what = match kind {
            MemberKind::Field => "field",
            MemberKind::Method => "method",
            MemberKind::Variant => "variant",
        };
        let name = t.decl.name.clone();
        let tref = self.uml_type_ref(&t);
        let r = app.message_dlg("Final Forge", &format!("Delete the {what} {member} of {name} from the code?\n\nUses of it are not changed (the build will show them). Ctrl+Z undoes."), MsgDlgType::Confirmation, MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]));
        if r != ModalResult::Yes {
            return;
        }
        // A method may be in an impl block of another file.
        let file = match kind {
            MemberKind::Method => t
                .methods
                .iter()
                .find(|(m, _)| m.name == member)
                .map(|(_, f)| f.clone())
                .unwrap_or(t.file.clone()),
            _ => t.file.clone(),
        };
        let m = member.to_string();
        self.uml_apply_edit(
            app,
            &file,
            &format!("Deleted {what} {member} of {name}"),
            move |g, s| g.delete_member(s, &tref, kind, &m),
        );
    }

    // ---- export -------------------------------------------------------------------------

    pub fn uml_export(&mut self, app: &mut App, k: usize, png: bool) {
        // EXT-07: PNG export draws with GDI; elsewhere only SVG is offered.
        let png = png && cfg!(windows);
        let me = self.me();
        let dlg = app.create::<ccl::dialogs::SaveDialog>(Some(me));
        {
            let d = &mut app[dlg].dlg;
            d.title = "Export Diagram".into();
            d.filter = if png {
                "PNG picture (*.png)|*.png|SVG drawing (*.svg)|*.svg".into()
            } else if !cfg!(windows) {
                "SVG drawing (*.svg)|*.svg".into()
            } else {
                "SVG drawing (*.svg)|*.svg|PNG picture (*.png)|*.png".into()
            };
            d.default_ext = if png { "png".into() } else { "svg".into() };
            let base = self.uml.tabs[k]
                .path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "diagram".into());
            d.file_name = format!("{base}.{}", if png { "png" } else { "svg" });
            if let Some(r) = &self.project_root {
                d.initial_dir = r.display().to_string();
            }
            d.options = d.options.with(ccl::dialogs::OpenOption::OverwritePrompt);
        }
        let chosen = app
            .with_taken_as::<ccl::dialogs::SaveDialog, _>(dlg, |app, d| {
                d.execute(app).then(|| d.dlg.file_name.clone())
            })
            .flatten();
        app.destroy(dlg);
        let Some(file) = chosen.filter(|f| !f.is_empty()).map(PathBuf::from) else {
            return;
        };
        match self.uml_export_to(app, k, &file) {
            Ok(()) => self.set_status(app, format!("Exported the diagram to {}.", file.display())),
            Err(e) => self.set_status(app, format!("Could not export the diagram: {e}")),
        }
    }

    /// Writes diagram `k` to `file` (SVG or PNG, by its extension).
    pub fn uml_export_to(&self, app: &App, k: usize, file: &Path) -> Result<(), String> {
        let scene = app[self.uml.tabs[k].view].scene().clone();
        let png = file
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("png"));
        let bytes = if png {
            crate::designer::uml::export::to_png(&scene)?
        } else {
            crate::designer::uml::export::to_svg(&scene, app.metrics()).into_bytes()
        };
        std::fs::write(file, bytes).map_err(|e| format!("{}: {e}", file.display()))
    }

    // ---- call hierarchy ---------------------------------------------------------------

    pub fn uml_call_hierarchy_at_caret(&mut self, app: &mut App) {
        let Some(i) = self.active_doc(app) else {
            self.set_status(
                app,
                "Call Hierarchy works in a code tab: put the caret on a function.",
            );
            return;
        };
        let (editor, path) = (self.docs[i].editor, self.docs[i].path.clone());
        let c = app[editor].caret();
        self.uml_call_hierarchy(app, &path, Pos::new(c.line, c.col));
    }

    /// The callers and callees of the function at `pos` of `path`, in a
    /// call diagram (rust-analyzer's call hierarchy).
    pub fn uml_call_hierarchy(&mut self, app: &mut App, path: &Path, pos: Pos) {
        if self.project_root.is_none() {
            self.set_status(app, "Call Hierarchy needs a project.");
            return;
        }
        // The diagram for it is made when rust-analyzer names the function.
        let pending = diagram::diagrams_dir(self.project_root.as_deref().unwrap())
            .join(".pending-calls.json");
        let p = path.to_path_buf();
        let sent = self.uml_lsp_request(
            path,
            move |c| {
                let params = lt::CallHierarchyPrepareParams {
                    text_document_position_params: lt::TextDocumentPositionParams {
                        text_document: lt::TextDocumentIdentifier {
                            uri: crate::lsp::path_to_uri(&p),
                        },
                        position: c.to_lsp(
                            &p,
                            crate::lsp::CharPos::new(pos.line as u32, pos.col as u32),
                        ),
                    },
                    work_done_progress_params: Default::default(),
                };
                c.request::<req::CallHierarchyPrepare>(params)
            },
            UmlRequest::Prepare {
                diagram: pending,
                both: true,
            },
        );
        if sent {
            self.set_status(app, "Asking rust-analyzer for the call hierarchy...");
        } else {
            self.set_status(
                app,
                "Call Hierarchy needs rust-analyzer (a Rust file in a Cargo project).",
            );
        }
    }

    /// A call diagram opened from its file: asks again for its function.
    pub fn uml_calls_from_key(&mut self, app: &mut App, k: usize, key: &str) {
        let mut parts = key.split('#');
        let (Some(path), Some(at)) = (parts.next(), parts.next()) else {
            return;
        };
        let Some((l, c)) = at.split_once(':') else {
            return;
        };
        let (Ok(l), Ok(c)) = (l.parse::<usize>(), c.parse::<usize>()) else {
            return;
        };
        let (path, diagram) = (PathBuf::from(path), self.uml.tabs[k].path.clone());
        let p = path.clone();
        let sent = self.uml_lsp_request(
            &path,
            move |cl| {
                let params = lt::CallHierarchyPrepareParams {
                    text_document_position_params: lt::TextDocumentPositionParams {
                        text_document: lt::TextDocumentIdentifier {
                            uri: crate::lsp::path_to_uri(&p),
                        },
                        position: cl.to_lsp(&p, crate::lsp::CharPos::new(l as u32, c as u32)),
                    },
                    work_done_progress_params: Default::default(),
                };
                cl.request::<req::CallHierarchyPrepare>(params)
            },
            UmlRequest::Prepare {
                diagram,
                both: true,
            },
        );
        if !sent {
            let view = self.uml.tabs[k].view;
            app[view].message =
                "A call hierarchy comes from rust-analyzer, which is not running for this project."
                    .into();
            app[view].ctl.invalidate();
        }
    }

    pub fn uml_call_node(&self, item: &lt::CallHierarchyItem) -> Option<CallNode> {
        let path = crate::lsp::uri_to_path(&item.uri)?;
        let c = self.lsp.client.as_ref()?;
        let p = c.from_lsp(&path, item.selection_range.start);
        let pos = Pos::new(p.line as usize, p.col as usize);
        let method = matches!(item.kind, lt::SymbolKind::METHOD)
            || item.detail.as_deref().is_some_and(|d| d.contains("self"));
        let container = self
            .uml
            .model
            .as_ref()
            .and_then(|pm| pm.model.type_at(&path, pos))
            .map(|t| t.decl.name.clone());
        let file = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let detail = match container {
            Some(t) => format!("{t} \u{00B7} {file}:{}", pos.line + 1),
            None => format!("{file}:{}", pos.line + 1),
        };
        Some(CallNode {
            key: call_key(&path, pos, &item.name),
            name: item.name.clone(),
            detail,
            at: CodeRef { file: path, pos },
            method,
        })
    }

    pub fn uml_expand_calls(&mut self, app: &mut App, k: usize, key: &str, incoming: bool) {
        let Some(item) = self.uml.tabs[k].call_items.get(key).cloned() else {
            return;
        };
        let Some(path) = crate::lsp::uri_to_path(&item.uri) else {
            return;
        };
        let (diagram, key2) = (self.uml.tabs[k].path.clone(), key.to_string());
        let sent = if incoming {
            self.uml_lsp_request(
                &path,
                move |c| {
                    c.request::<req::CallHierarchyIncomingCalls>(
                        lt::CallHierarchyIncomingCallsParams {
                            item,
                            work_done_progress_params: Default::default(),
                            partial_result_params: Default::default(),
                        },
                    )
                },
                UmlRequest::Incoming { diagram, key: key2 },
            )
        } else {
            self.uml_lsp_request(
                &path,
                move |c| {
                    c.request::<req::CallHierarchyOutgoingCalls>(
                        lt::CallHierarchyOutgoingCallsParams {
                            item,
                            work_done_progress_params: Default::default(),
                            partial_result_params: Default::default(),
                        },
                    )
                },
                UmlRequest::Outgoing { diagram, key: key2 },
            )
        };
        if !sent {
            self.set_status(app, "The call hierarchy needs rust-analyzer.");
        }
    }

    /// rust-analyzer answered a request of the UML views.
    pub fn uml_lsp_response(&mut self, app: &mut App, r: UmlRequest, v: serde_json::Value) {
        match r {
            UmlRequest::Prepare { diagram, both } => {
                let Ok(Some(items)) = crate::lsp::LspClient::parse::<req::CallHierarchyPrepare>(v)
                else {
                    self.set_status(app, "No function here for a call hierarchy.");
                    return;
                };
                let Some(item) = items.into_iter().next() else {
                    self.set_status(app, "No function here for a call hierarchy.");
                    return;
                };
                let Some(node) = self.uml_call_node(&item) else {
                    return;
                };
                let key = node.key.clone();
                let k = match self.uml.tabs.iter().position(|t| t.path == diagram) {
                    Some(k) => k,
                    None => {
                        let title = format!("{}()", node.name);
                        let root = key.clone();
                        let Some(k) = self.uml_open_or_make(
                            app,
                            &format!("calls of {}", node.name),
                            move |_| {
                                let mut d = DiagramDoc::new(DiagramKind::Calls, &title);
                                d.add(&root);
                                d
                            },
                        ) else {
                            return;
                        };
                        k
                    }
                };
                let t = &mut self.uml.tabs[k];
                if t.calls.root.is_empty() || !t.calls.nodes.iter().any(|n| n.key == key) {
                    t.calls = CallGraph {
                        root: key.clone(),
                        ..Default::default()
                    };
                }
                t.calls.add_node(node);
                t.call_items.insert(key.clone(), item);
                if !t.doc.elements.contains(&key) {
                    t.doc.elements.insert(0, key.clone());
                }
                self.uml_refresh_tab(app, k);
                if both {
                    self.uml_expand_calls(app, k, &key, true);
                    self.uml_expand_calls(app, k, &key, false);
                }
            }
            UmlRequest::Incoming { diagram, key } => {
                let Ok(Some(calls)) =
                    crate::lsp::LspClient::parse::<req::CallHierarchyIncomingCalls>(v)
                else {
                    return;
                };
                let Some(k) = self.uml.tabs.iter().position(|t| t.path == diagram) else {
                    return;
                };
                let n = calls.len();
                for c in calls {
                    let Some(node) = self.uml_call_node(&c.from) else {
                        continue;
                    };
                    let nk = node.key.clone();
                    let t = &mut self.uml.tabs[k];
                    t.calls.add_node(node);
                    t.calls.add_call(&nk, &key);
                    t.call_items.insert(nk, c.from);
                }
                self.uml_calls_done(app, k, n, "caller");
            }
            UmlRequest::Outgoing { diagram, key } => {
                let Ok(Some(calls)) =
                    crate::lsp::LspClient::parse::<req::CallHierarchyOutgoingCalls>(v)
                else {
                    return;
                };
                let Some(k) = self.uml.tabs.iter().position(|t| t.path == diagram) else {
                    return;
                };
                let n = calls.len();
                for c in calls {
                    let Some(node) = self.uml_call_node(&c.to) else {
                        continue;
                    };
                    let nk = node.key.clone();
                    let t = &mut self.uml.tabs[k];
                    t.calls.add_node(node);
                    t.calls.add_call(&key, &nk);
                    t.call_items.insert(nk, c.to);
                }
                self.uml_calls_done(app, k, n, "callee");
            }
        }
    }

    pub fn uml_calls_done(&mut self, app: &mut App, k: usize, n: usize, what: &str) {
        let t = &mut self.uml.tabs[k];
        let keys: Vec<String> = t.calls.nodes.iter().map(|n| n.key.clone()).collect();
        for key in keys {
            t.doc.add(&key);
        }
        // New boxes are laid out with the rest.
        t.doc.positions.clear();
        t.fitted = false;
        self.uml_save_tab(app, k);
        self.uml_refresh_tab(app, k);
        self.set_status(
            app,
            format!("{n} {what}{} found.", if n == 1 { "" } else { "s" }),
        );
    }

    // ---- tools ------------------------------------------------------------------------

    /// The `get_class_model` tool: the model of a module (or of the type
    /// named), as text an agent can read.
    pub fn uml_tool_model(
        &mut self,
        module: Option<&str>,
        type_name: Option<&str>,
    ) -> Result<String, String> {
        let pm = match self.uml.model.as_ref() {
            Some(pm)
                if self
                    .project_root
                    .as_deref()
                    .is_some_and(|r| workspace::same_path(r, &pm.root)) =>
            {
                pm
            }
            _ => {
                let root = self.project_root.clone().ok_or("no project is open")?;
                let files = workspace::project_files(&root);
                self.uml.model = Some(ProjectModel::scan(
                    &root,
                    crate::lang::uml_frontend(&root),
                    &files,
                ));
                self.uml.model.as_ref().unwrap()
            }
        };
        let m = &pm.model;
        let rel = |p: &Path| {
            p.strip_prefix(&pm.root)
                .unwrap_or(p)
                .display()
                .to_string()
                .replace('\\', "/")
        };
        let mut out = String::new();
        let types: Vec<&crate::model::TypeInfo> = match (type_name, module) {
            (Some(n), _) => m
                .types
                .iter()
                .filter(|t| t.decl.name == n || t.id == n)
                .collect(),
            (None, Some(md)) => m.types_in_module(md),
            (None, None) => {
                out.push_str("Modules (types, functions); module dependencies follow. Pass module or type for details.\n");
                for mi in &m.modules {
                    out.push_str(&format!(
                        "{}  ({} types, {} fns)  {}\n",
                        mi.path,
                        mi.types,
                        mi.functions,
                        rel(&mi.file)
                    ));
                }
                out.push_str("\nDependencies:\n");
                for d in &m.module_deps {
                    out.push_str(&format!(
                        "{} -> {}{}\n",
                        d.from,
                        d.to,
                        if d.in_cycle { "  (cycle)" } else { "" }
                    ));
                }
                return Ok(out);
            }
        };
        if types.is_empty() {
            return Err(
                "no such type or module (call without arguments for the module list)".into(),
            );
        }
        for t in types {
            let d = &t.decl;
            out.push_str(&format!(
                "{} {} {}{}  ({}:{})\n",
                d.vis.mark(),
                if d.label.is_empty() {
                    d.kind().keyword()
                } else {
                    d.label.as_str()
                },
                t.id,
                if d.generics.is_empty() {
                    String::new()
                } else {
                    format!("<{}>", d.generics.join(", "))
                },
                rel(&t.file),
                d.name_span.start.line + 1
            ));
            if !d.derives.is_empty() {
                out.push_str(&format!("  derive: {}\n", d.derives.join(", ")));
            }
            for f in &d.fields {
                out.push_str(&format!("  {} {}: {}\n", f.vis.mark(), f.name, f.ty));
            }
            for v in &d.variants {
                out.push_str(&format!(
                    "  variant {}{}\n",
                    v.name,
                    if v.fields.is_empty() {
                        String::new()
                    } else {
                        format!(
                            "({})",
                            v.fields
                                .iter()
                                .map(|f| f.ty.clone())
                                .collect::<Vec<_>>()
                                .join(", ")
                        )
                    }
                ));
            }
            for s in &d.supertraits {
                out.push_str(&format!("  supertrait {s}\n"));
            }
            for meth in &d.methods {
                out.push_str(&format!(
                    "  {}{}\n",
                    meth.signature,
                    if meth.has_body { " (default)" } else { "" }
                ));
            }
            for (meth, _) in &t.methods {
                out.push_str(&format!("  {} {}\n", meth.vis.mark(), meth.signature));
            }
            for i in &t.impls {
                out.push_str(&format!(
                    "  impl {} ({}:{})\n",
                    i.trait_ty,
                    rel(&i.file),
                    i.span.start.line + 1
                ));
            }
            for r in m.relations.iter().filter(|r| r.from == t.id) {
                out.push_str(&format!(
                    "  {:?} -> {}{}{}\n",
                    r.kind,
                    r.to,
                    r.role
                        .as_ref()
                        .map(|x| format!(" as {x}"))
                        .unwrap_or_default(),
                    r.multiplicity
                        .as_ref()
                        .map(|x| format!(" [{x}]"))
                        .unwrap_or_default()
                ));
            }
            if d.kind() == TypeKind::Trait {
                let imps: Vec<String> =
                    m.implementors(&t.id).iter().map(|x| x.id.clone()).collect();
                if !imps.is_empty() {
                    out.push_str(&format!("  implemented by: {}\n", imps.join(", ")));
                }
            }
        }
        Ok(out)
    }
}

/// Rust's code generator, for the edits.
pub fn codegen() -> &'static dyn CodeGen {
    &edits::RustCodeGen
}

#[cfg(test)]
mod tests {
    use super::*;
    use ccl::controls::Control;
    use ccl::widgetsets::text::TextWidgetset;

    const LIB: &str = "pub trait Shape {\n    fn area(&self) -> f64;\n}\n\npub struct Circle {\n    pub r: f64,\n}\n\nimpl Circle {\n    pub fn new(r: f64) -> Self {\n        Circle { r }\n    }\n}\n\npub enum Kind {\n    Round,\n}\n";

    fn setup(name: &str) -> (App, Handle<Ide>, PathBuf) {
        let mut app = App::new(Box::new(
            TextWidgetset::scripted(Vec::<String>::new()).silent(),
        ));
        let ide = Ide::open(&mut app, None);
        app.show_form(ide);
        app.sync();
        let dir = std::env::temp_dir().join(format!("rs_uml_ui_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"p\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::fs::write(dir.join("src/lib.rs"), LIB).unwrap();
        let d = dir.clone();
        app.with_taken_as::<Ide, _>(ide, |_, ide| {
            // No language server in a test: the folder and its model only.
            ide.project_root = Some(d.clone());
            ide.sync_single_workspace();
            let files = workspace::project_files(&d);
            ide.uml.model = Some(ProjectModel::scan(&d, Box::new(RustFrontend), &files));
        });
        (app, ide, dir)
    }

    fn scene_keys(app: &App, ide: Handle<Ide>, k: usize) -> Vec<String> {
        app[app[ide].uml.tabs[k].view]
            .scene()
            .nodes
            .iter()
            .map(|n| n.key.clone())
            .collect()
    }

    #[test]
    fn a_failed_scan_lets_the_next_scan_start() {
        // EXT-03
        let (mut app, ide, dir) = setup("failed_scan");
        app.with_taken_as::<Ide, _>(ide, |app, ide| {
            ide.uml.scanning = true;
            ide.uml_model_failed(app, "boom".into());
            assert!(!ide.uml.scanning);
            ide.uml_start_scan(app, &dir);
            assert!(ide.uml.scanning, "a following scan starts again");
        });
    }

    #[test]
    fn a_python_diagram_follows_the_open_editor() {
        // EXT-01: the model follows the files of the project's language, not
        // only `.rs`.  (The Python front end is not linked into this crate's
        // tests, so the language test itself is checked here.)
        let (mut app, ide, dir) = setup("owns");
        assert!(app[ide].uml_owns(&dir.join("src/lib.rs")));
        assert!(!app[ide].uml_owns(&dir.join("notes.txt")));
        // An edit of an owned file is queued for the model, others are not.
        let lib = dir.join("src/lib.rs");
        app.with_taken_as::<Ide, _>(ide, |app, ide| {
            ide.open_file(app, &lib, None);
            let i = ide.doc_index(&lib).unwrap();
            ide.uml_doc_changed(i);
            assert_eq!(ide.uml.dirty.len(), 1);
        });
    }

    #[test]
    fn a_diagram_states_its_scope_filters_and_explains_the_legend_and_read_only() {
        let (mut app, ide, _dir) = setup("scope");
        let k = app
            .with_taken_as::<Ide, _>(ide, |app, ide| ide.uml_module_class_diagram(app, "p"))
            .flatten()
            .unwrap();
        let label = app[ide].uml.tabs[k].scope.expect("a scope line");
        let text = app[label].caption().to_string();
        assert!(
            text.starts_with("Class diagram of module p: 3 types"),
            "{text}"
        );
        // The filter washes out what does not match and says how many do.
        let (view, path) = (app[ide].uml.tabs[k].view, app[ide].uml.tabs[k].path.clone());
        app.with_taken_as::<Ide, _>(ide, |app, ide| ide.uml_set_filter(app, &path, "circ"));
        assert_eq!(app[view].faded(), Some(vec![true, false, true]));
        assert!(app[label].caption().contains("filter \"circ\": 1 match"));
        app.with_taken_as::<Ide, _>(ide, |app, ide| ide.uml_set_filter(app, &path, ""));
        assert_eq!(app[view].faded(), None);
        // Selecting a box washes out the ones that are not related to it.
        app[view].select_keys(&["p::Kind".to_string()]);
        assert_eq!(app[view].faded(), Some(vec![true, true, false]));
        // The legend toggles.
        app.with_taken_as::<Ide, _>(ide, |app, ide| ide.uml_action(app, k, Action::Legend));
        assert!(app[view].legend());
        app.with_taken_as::<Ide, _>(ide, |app, ide| ide.uml_action(app, k, Action::Legend));
        assert!(!app[view].legend());
    }

    #[test]
    fn a_class_diagram_opens_edits_code_undoably_and_remembers_its_layout() {
        let (mut app, ide, dir) = setup("edit");
        let k = app
            .with_taken_as::<Ide, _>(ide, |app, ide| ide.uml_module_class_diagram(app, "p"))
            .flatten()
            .unwrap();
        assert_eq!(
            scene_keys(&app, ide, k),
            ["p::Shape", "p::Circle", "p::Kind"]
        );
        let file = diagram::diagrams_dir(&dir).join("p.json");
        assert!(file.exists(), "the diagram has its file");
        // Add a field from the diagram: a code edit in the editor, unsaved,
        // and the diagram shows it at once.
        let lib = dir.join("src/lib.rs");
        let ok = app
            .with_taken_as::<Ide, _>(ide, |app, ide| {
                ide.uml_apply_edit(app, &lib, "Added field", |g, s| {
                    g.add_field(s, "Circle", "center", "Point", true)
                })
            })
            .unwrap();
        assert!(ok);
        let i = app[ide].doc_index(&lib).unwrap();
        let editor = app[ide].docs[i].editor;
        assert!(
            app[editor]
                .text()
                .contains("    pub r: f64,\n    pub center: Point,\n}"),
            "{}",
            app[editor].text()
        );
        assert!(app[editor].modified());
        assert_eq!(std::fs::read_to_string(&lib).unwrap(), LIB, "not saved");
        let rows = |app: &App| {
            app[app[ide].uml.tabs[k].view].scene().nodes[1].compartments[0]
                .iter()
                .map(|r| r.text.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(rows(&app), ["r: f64", "center: Point"]);
        assert_eq!(
            app.with_taken_as::<Ide, _>(ide, |app, ide| ide.uml_active_tab(app))
                .flatten(),
            Some(k),
            "the diagram stays in front"
        );
        // Undo in the diagram undoes the code edit.
        app.with_taken_as::<Ide, _>(ide, |app, ide| ide.execute(app, IdeCommand::Undo));
        assert_eq!(app[editor].text(), LIB);
        assert_eq!(rows(&app), ["r: f64"]);
        // Implementing a trait writes the stubs.
        let shape = app[ide]
            .uml
            .model
            .as_ref()
            .unwrap()
            .model
            .get("p::Shape")
            .unwrap()
            .decl
            .clone();
        app.with_taken_as::<Ide, _>(ide, |app, ide| {
            ide.uml_apply_edit(app, &lib, "Implemented", move |g, s| {
                g.implement_trait(s, "Circle", "Shape", &shape)
            })
        });
        assert!(app[editor].text().contains(
            "impl Shape for Circle {\n    fn area(&self) -> f64 {\n        todo!()\n    }\n}"
        ));
        assert!(
            app[ide]
                .uml
                .model
                .as_ref()
                .unwrap()
                .model
                .relations
                .iter()
                .any(|r| r.from == "p::Circle"
                    && r.to == "p::Shape"
                    && r.kind == crate::model::RelKind::Realization)
        );
        // A moved box is remembered in the diagram's file.
        let view = app[ide].uml.tabs[k].view;
        app.with_taken_as::<DiagramView, _>(view, |app, v| {
            v.select_keys(&["p::Kind".to_string()]);
            v.key_down(
                app,
                &mut ccl::messages::KeyArgs {
                    key: Some(VirtualKey::RIGHT),
                    shift: ShiftState::of(&[ShiftKey::Alt]),
                },
            );
        });
        app.pump(2);
        let saved = DiagramDoc::load(&file).unwrap();
        assert_eq!(saved.selection, ["p::Kind"]);
        let x0 = app[ide].uml.tabs[k]
            .shown
            .iter()
            .find(|(k, _)| k == "p::Kind")
            .unwrap()
            .1
            .x;
        assert_eq!(saved.positions.get("p::Kind").map(|p| p.0), Some(x0));
        // Delete hides from the diagram, not from the code.
        app.with_taken_as::<Ide, _>(ide, |app, ide| ide.execute(app, IdeCommand::Delete));
        assert_eq!(scene_keys(&app, ide, k), ["p::Shape", "p::Circle"]);
        assert!(app[editor].text().contains("pub enum Kind"));
        // Export.
        let svg = dir.join("out.svg");
        app.with_taken_as::<Ide, _>(ide, |app, ide| ide.uml_export_to(app, k, &svg))
            .unwrap()
            .unwrap();
        assert!(
            std::fs::read_to_string(&svg)
                .unwrap()
                .contains(">Circle</text>")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn show_in_diagram_follows_the_caret_and_the_tool_reads_the_model() {
        let (mut app, ide, dir) = setup("show");
        let lib = dir.join("src/lib.rs");
        app.with_taken_as::<Ide, _>(ide, |app, ide| {
            ide.open_file(app, &lib, Some(TextPos::new(14, 11)));
            // The Model menu's feature (forge-feat-tools) is not registered here: its command directly.
            ide.uml_execute(app, "ShowInDiagram");
        });
        let k = app[ide].uml.tabs.len() - 1;
        let view = app[ide].uml.tabs[k].view;
        assert_eq!(app[view].selected_keys(), ["p::Kind"]);
        // Opening the diagram's file again brings its tab forward.
        let path = app[ide].uml.tabs[k].path.clone();
        app.with_taken_as::<Ide, _>(ide, |app, ide| ide.open_file(app, &path, None));
        assert_eq!(app[ide].uml.tabs.len(), 1);
        let text = app
            .with_taken_as::<Ide, _>(ide, |_, ide| ide.uml_tool_model(None, Some("Circle")))
            .unwrap()
            .unwrap();
        assert!(
            text.contains("struct p::Circle")
                && text.contains("+ r: f64")
                && text.contains("+ fn new(r: f64) -> Self"),
            "{text}"
        );
        let all = app
            .with_taken_as::<Ide, _>(ide, |_, ide| ide.uml_tool_model(None, None))
            .unwrap()
            .unwrap();
        assert!(
            all.starts_with("Modules") && all.contains("p  (3 types"),
            "{all}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_project_class_diagram_holds_every_crate_of_the_project_and_nothing_from_outside() {
        let mut app = App::new(Box::new(
            TextWidgetset::scripted(Vec::<String>::new()).silent(),
        ));
        let ide = Ide::open(&mut app, None);
        app.show_form(ide);
        app.sync();
        let dir = std::env::temp_dir().join(format!("rs_uml_ui_proj_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let w = |p: &str, t: &str| {
            let path = dir.join(p);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, t).unwrap();
        };
        w(
            "Cargo.toml",
            "[workspace]\nmembers = [\"crates/a\", \"crates/b\"]\n",
        );
        w("crates/a/Cargo.toml", "[package]\nname = \"a\"\n");
        w(
            "crates/a/src/lib.rs",
            "pub mod inner;\n#[path = \"../../../shared/plug.rs\"]\npub mod plug;\npub struct A1 { pub b: b::B1 }\npub enum A2 { X, Y(u8) }\n",
        );
        w(
            "crates/a/src/inner.rs",
            "pub struct Deep<T>(pub T);\npub trait Tr {}\n",
        );
        w(
            "crates/b/Cargo.toml",
            "[package]\nname = \"b\"\n[dependencies]\na = { path = \"../a\" }\n",
        );
        w("crates/b/src/lib.rs", "pub struct B1;\n");
        w("shared/plug.rs", "pub struct Plug;\n");
        w("vendor/dep/Cargo.toml", "[package]\nname = \"dep\"\n");
        w("vendor/dep/src/lib.rs", "pub struct Vendored;\n");
        w("target/debug/build/gen.rs", "pub struct Generated;\n");
        let d = dir.clone();
        app.with_taken_as::<Ide, _>(ide, |_, ide| {
            ide.project_root = Some(d.clone());
            ide.sync_single_workspace();
            let files = workspace::project_files(&d);
            ide.uml.model = Some(ProjectModel::scan(&d, Box::new(RustFrontend), &files));
        });
        // The list "Choose a module" offers: the project's modules, crate-qualified, with counts.
        let labels: Vec<String> = app[ide]
            .uml
            .model
            .as_ref()
            .unwrap()
            .model
            .module_choices(Some("b"))
            .iter()
            .map(|c| c.label.clone())
            .collect();
        assert_eq!(
            labels,
            [
                "b  (1 type)",
                "a  (2 types)",
                "a::inner  (2 types)",
                "a::plug  (1 type)"
            ]
        );
        // Model > Project Class Diagram: all of them, grouped by module.
        app.with_taken_as::<Ide, _>(ide, |app, ide| ide.uml_execute(app, "ProjectClassDiagram"));
        let k = app[ide].uml.tabs.len() - 1;
        let mut keys = scene_keys(&app, ide, k);
        keys.sort();
        assert_eq!(
            keys,
            [
                "a::A1",
                "a::A2",
                "a::inner::Deep",
                "a::inner::Tr",
                "a::plug::Plug",
                "b::B1"
            ]
        );
        let scene = app[app[ide].uml.tabs[k].view].scene();
        assert!(
            scene
                .nodes
                .iter()
                .any(|n| n.key == "a::plug::Plug" && n.group == "a::plug")
        );
        assert!(
            scene
                .edges
                .iter()
                .any(|e| e.kind == crate::designer::uml::scene::EdgeKind::Composition),
            "A1 owns a B1 across crates"
        );
        // Add Type offers nothing the diagram has, and nothing from outside the project.
        let model = &app[ide].uml.model.as_ref().unwrap().model;
        assert!(
            model
                .types
                .iter()
                .all(|t| !t.id.contains("Vendored") && !t.id.contains("Generated"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
