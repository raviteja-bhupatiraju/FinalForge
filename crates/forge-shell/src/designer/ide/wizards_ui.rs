//! File > New > Other (the New Items wizards), File > New Form and New
//! Frame in a project, View > Forms, the Project page of the palette (the
//! project's user components) and a frame's Exposed editor.

use std::path::{Path, PathBuf};

use super::*;
use crate::designer::wizard_cats::{self, Category, Row};
use crate::designer::wizards::{self, Wizard};
use ccl::checklst::CheckListBox;
use ccl::stdctrls::Label;

impl Ide {
    /// Replaces the designed root with a new `class` (`Form`, `Frame`,
    /// `DataModule`) named `name`.
    pub fn reset_design_root(&mut self, app: &mut App, class: &str, name: &str) {
        let me = self.me();
        if let Some(s) = self.surface.take() {
            if let Some(m) = app.control(s).and_then(|c| c.ctl().popup_menu) {
                app.destroy(m);
            }
            // DESIGN-14: the preview form goes with the surface.
            app.with_taken_as::<DesignSurface, _>(s, |app, sf| sf.close_preview(app));
            app.destroy(s);
        }
        if let Some(r) = self.design_root.take() {
            app.destroy(r);
        }
        let host = self.host.unwrap();
        let comp = app
            .classes
            .construct(class)
            .filter(|c| c.as_form().is_some())
            .unwrap_or_else(|| Box::new(Form::default()));
        let root = app.insert_boxed(comp, None);
        if let Some(f) = app.form_mut(root) {
            let o = Self::design_origin();
            f.base_mut().set_name(name);
            if ccl::component::same_class(class, "Form") {
                f.form_mut().set_caption(name);
                f.ctl_mut().set_bounds(o.x, o.y, 480, 360);
            } else {
                f.ctl_mut().set_position(o.x, o.y);
            }
        }
        app.embed_form(root, host.id());
        let surface = app.create::<DesignSurface>(Some(me));
        app.set_parent(surface.id(), Some(host.id()));
        DesignSurface::attach(app, surface, root);
        self.hook_surface(app, surface);
        self.surface = Some(surface);
        self.design_root = Some(root);
        self.rfm_shown = None;
        self.form.set_caption(format!("Final Forge - {name}"));
        self.set_form_shown(app, true);
        self.refresh_rfm_page(app);
        self.refresh(app);
        app.set_focus(surface.id());
    }

    /// The class of the designed root (`Form`).
    pub fn design_root_class(&self, app: &App) -> &'static str {
        self.design_root
            .and_then(|r| app.get_dyn(r))
            .map_or("Form", |c| c.class_name())
    }

    /// The project the IDE has open (of a language with forms: Rust, Nim,
    /// Zig): the Projects folder, else the designed form's.
    pub fn current_project(&self, app: &mut App) -> Option<PathBuf> {
        self.project_root
            .clone()
            .filter(|r| crate::lang::of_project(r).is_some_and(|l| l.form_units().is_some()))
            .or_else(|| {
                let form = self
                    .with_surface(app, |_, s| s.designer.file_name.clone())
                    .flatten()?;
                crate::lang::form_project(Path::new(&form)).map(|(d, _)| d)
            })
    }

    /// The language of a new project for the designed form (File > Save
    /// of a form not in a project yet): asked when more than Rust can have
    /// forms; `None` when canceled.
    pub fn choose_form_language(
        &self,
        app: &mut App,
    ) -> Option<&'static dyn crate::lang::Language> {
        let languages = crate::lang::form_languages();
        if languages.len() < 2 {
            return languages.first().copied();
        }
        let names: Vec<String> = languages
            .iter()
            .map(|l| {
                let found = l
                    .toolchain()
                    .and_then(|t| t.locate(&self.settings.tool_paths(l.id()).toolchain))
                    .is_some();
                format!(
                    "{}{}",
                    l.name(),
                    if found {
                        ""
                    } else {
                        "  (its build tool is not installed)"
                    }
                )
            })
            .collect();
        quick_pick_dialog(
            app,
            "New Project",
            "The language of the form's code",
            names,
            false,
        )
        .map(|i| languages[i])
    }

    /// File > New Form, New Data Module, New Frame: a new unit of the open
    /// project (outside a project, New Form gives a fresh `Form1`).
    pub fn new_unit(&mut self, app: &mut App, kind: Wizard) {
        let Some(dir) = self.current_project(app) else {
            if kind == Wizard::Form {
                if self.confirm_discard(app) {
                    self.new_form(app);
                    self.set_status(app, "New form (File > Save All puts it in a project).");
                }
            } else {
                self.set_status(app, format!("A {} is part of a project: open one (File > Open Project) or make one first.", kind.title()));
            }
            return;
        };
        if !self.confirm_discard(app) {
            return;
        }
        let made = if kind == Wizard::InheritedForm {
            // Delphi's Inheritable Items: a form of the project to inherit.
            let forms = crate::designer::inherit::inheritable_forms(&dir.join("src"));
            if forms.is_empty() {
                self.set_status(
                    app,
                    "The project has no form to inherit: File > New Form makes one.",
                );
                return;
            }
            let names: Vec<String> = forms
                .iter()
                .map(|(f, n)| format!("{n}  ({})", super::super::workspace::relative(&dir, f)))
                .collect();
            let Some(i) = quick_pick_dialog(
                app,
                "Inherit From",
                "Type the form to inherit",
                names,
                false,
            ) else {
                return;
            };
            crate::designer::inherit::add_inherited_form(&dir, &forms[i].0)
        } else {
            wizards::add_unit_to_project(&dir, kind)
        };
        match made {
            Ok(rfm) => {
                self.open_file(app, &rfm, None);
                self.refresh_explorer(app);
                self.refresh_project_components(app);
                let what = match kind {
                    Wizard::Frame => {
                        " Design it, list what it shows in Exposed, and place it on forms from the Project page of the palette."
                    }
                    Wizard::DataModule => {
                        " Forms of the project use its components as DataModule.Name."
                    }
                    Wizard::InheritedForm => {
                        " It has its ancestor's components (marked in the designer) and saves only what it changes."
                    }
                    _ => "",
                };
                self.set_status(
                    app,
                    format!("Added {} to the project.{what}", rfm.display()),
                );
            }
            Err(e) => self.set_status(
                app,
                format!(
                    "Could not add the {} to {}: {e}",
                    kind.title(),
                    dir.display()
                ),
            ),
        }
    }

    /// File > New > Other: the New Items gallery.  A new project starts in
    /// the scratch folder, as Lazarus's `project1` does: no folder to
    /// choose until File > Save, and the next new project reuses it.
    pub fn new_items(&mut self, app: &mut App) {
        self.new_items_on(app, false);
    }

    /// New Items; `projects`: on the project templates (File > New Project...), whatever category was left last.
    pub fn new_items_on(&mut self, app: &mut App, projects: bool) {
        if let Some(k) = self.feature_setting(CATEGORY_SETTING) {
            set_remembered_category(k);
        }
        if projects {
            remember_projects_category();
        }
        let picked = new_items_dialog(app);
        // The category stays for the next time, whatever was chosen.
        let key = category_key();
        if self.feature_setting(CATEGORY_SETTING) != Some(key.as_str()) {
            self.set_feature_setting(app, CATEGORY_SETTING, key);
        }
        let Some(kind) = picked else { return };
        // A tour goes where the learner keeps it, not in the scratch folder.
        if let Wizard::Tour(t) = kind {
            self.open_language_tour(app, Some(t.lang));
            return;
        }
        if !kind.makes_project() {
            self.new_unit(app, kind);
            return;
        }
        if !self.confirm_discard(app) || !self.confirm_close_docs(app) {
            return;
        }
        self.close_project_now(app);
        let dir = match Self::clear_scratch() {
            Ok(d) => d,
            Err(e) => {
                self.set_status(
                    app,
                    format!(
                        "Could not empty the temporary project folder {}: {e}",
                        Self::scratch_dir().display()
                    ),
                );
                return;
            }
        };
        match self.make_project(app, kind, &dir) {
            Ok(msg) => {
                Self::drop_foreign_target(&dir);
                self.scratch_project = Some(dir);
                self.scratch_made = Some(std::time::SystemTime::now());
                let install = if kind == Wizard::DynamicPackage {
                    " Save it, then Component > Install Package puts its components on the palette."
                } else {
                    ""
                };
                self.set_status(app, format!("{msg} It is in a temporary folder: File > Save puts it where you choose.{install}"));
            }
            Err(e) => self.set_status(app, e),
        }
    }

    /// At start, with no real project to go back to: the empty Windows application (File > New
    /// Items > Application) in the scratch folder, as Delphi starts with a new application.
    pub fn open_empty_application(&mut self, app: &mut App) -> bool {
        let Ok(dir) = Self::clear_scratch() else {
            return false;
        };
        match self.make_project(app, Wizard::Application, &dir) {
            Ok(_) => {
                Self::drop_foreign_target(&dir);
                self.scratch_project = Some(dir);
                self.scratch_made = Some(std::time::SystemTime::now());
                true
            }
            Err(e) => {
                self.set_status(app, e);
                false
            }
        }
    }

    /// File > Workspace > New Project in Workspace: like [`Ide::make_project`], but the project becomes another
    /// root of the window (a window with no folder open just opens it).
    pub fn make_project_in_workspace(
        &mut self,
        app: &mut App,
        kind: Wizard,
        dir: &Path,
    ) -> Result<String, String> {
        self.new_project_as_root = self.project_root.is_some();
        let r = self.make_project(app, kind, dir);
        self.new_project_as_root = false;
        r
    }

    /// Makes a New Items project (`kind.makes_project()`) in `dir` and
    /// opens it, with no questions asked (New Items asks first; the
    /// assistant and the MCP tools call this directly): what was made.
    pub fn make_project(
        &mut self,
        app: &mut App,
        kind: Wizard,
        dir: &Path,
    ) -> Result<String, String> {
        if crate::lang::of_project(dir).is_some() {
            return Err(format!("{} already holds a project.", dir.display()));
        }
        // TRUST-27: a folder that already held files is not trusted by making a project in it.
        let was_empty = super::features::trust::folder_is_empty(dir);
        let made = match kind {
            Wizard::MdiApplication => wizards::mdi_application(dir),
            Wizard::ButtonDemo => wizards::button_demo(dir),
            Wizard::TodoSample => wizards::todo_sample(dir),
            Wizard::PythonLabSample => wizards::python_lab_sample(dir),
            Wizard::GallerySample => crate::designer::gallery::gallery_sample(dir),
            Wizard::PolyglotSample => wizards::polyglot_sample(dir),
            Wizard::DynamicPackage => wizards::dynamic_package(dir),
            Wizard::Template(t) => crate::designer::templates::create(t, dir),
            Wizard::App(a) => crate::designer::apps::create(a, dir),
            Wizard::Pro(t) if t.makes_project() => {
                crate::designer::templates_pro::create_project(t, dir)
            }
            Wizard::Tour(t) => crate::lang::tours::create(t.lang, dir),
            Wizard::Lang(t) => crate::lang::by_id(t.lang)
                .ok_or_else(|| std::io::Error::other(format!("no language {}", t.lang)))
                .and_then(|l| l.create_from_template(t.key, dir)),
            Wizard::Application => wizards::application(dir),
            _ => {
                return Err(format!(
                    "A {} is not a project: it is added to the open one.",
                    kind.title()
                ));
            }
        }
        .map_err(|e| {
            format!(
                "Could not make the {} in {}: {e}",
                kind.title(),
                dir.display()
            )
        })?;
        // A project the IDE made in an empty folder is trusted.
        if was_empty {
            self.trust_created_folder(app, dir);
        }
        // New Project in Workspace: the folder joins the window as a root; nothing is replaced or closed.
        if std::mem::take(&mut self.new_project_as_root) && self.add_root_folder(app, dir) {
            self.set_active_root(app, dir);
            self.open_file(app, &made, None);
            return Ok(format!(
                "Made the {} in {} and added it to the workspace.",
                kind.title(),
                dir.display()
            ));
        }
        let runs = match kind {
            Wizard::Template(t) => Some(t.runs()),
            // A program with a form opens in the designer.
            Wizard::Lang(t) if !t.form => Some(t.runs),
            Wizard::Tour(_) => Some(true),
            _ => None,
        };
        if let Some(runs) = runs {
            // A project without forms: the designer has none to show.
            self.new_form(app);
            self.set_form_shown(app, false);
            self.folder_opened = true;
            self.set_project_root(app, Some(dir.to_path_buf()));
            self.open_file(app, &made, None);
            let run = if runs {
                "F9 builds and runs it"
            } else {
                "Ctrl+F9 builds it"
            };
            let readme = if matches!(kind, Wizard::Template(_)) || dir.join("README.md").exists() {
                "; README.md says more"
            } else {
                ""
            };
            return Ok(format!(
                "Made the {} in {}: {run}{readme}.",
                kind.title(),
                dir.display()
            ));
        }
        if kind == Wizard::DynamicPackage {
            self.folder_opened = true;
            self.set_project_root(app, Some(dir.to_path_buf()));
            self.open_file(app, &dir.join("src").join("lib.rs"), None);
            return Ok(format!("Made {}.", made.display()));
        }
        self.open_project_dir(app, dir);
        Ok(format!(
            "Made the {} in {}. F9 builds and runs it.",
            kind.title(),
            dir.display()
        ))
    }

    /// View > Forms: a form, data module or frame of the project, to design.
    pub fn view_forms(&mut self, app: &mut App) {
        let Some(dir) = self.current_project(app) else {
            self.set_status(
                app,
                "View Forms lists the forms of a project: open one first.",
            );
            return;
        };
        let forms: Vec<PathBuf> = super::super::workspace::project_files(&dir)
            .into_iter()
            .filter(|f| super::rfm_edit::is_rfm(f))
            .collect();
        let names: Vec<String> = forms
            .iter()
            .map(|f| {
                let head = std::fs::read_to_string(f)
                    .ok()
                    .and_then(|t| {
                        t.lines()
                            .next()
                            .map(|l| l.trim().trim_start_matches("object ").to_string())
                    })
                    .unwrap_or_default();
                format!("{}  ({head})", super::super::workspace::relative(&dir, f))
            })
            .collect();
        if let Some(i) = quick_pick_dialog(app, "View Form", "Type a form name", names, true) {
            self.open_file(app, &forms[i], None);
        }
    }

    /// The project's frames as user components (class `T` + the frame's
    /// name) on the palette's Project page, so its forms can hold them.
    pub fn refresh_project_components(&mut self, app: &mut App) {
        let Some(dir) = self.current_project(app) else {
            return;
        };
        let mut classes = Vec::new();
        for f in super::super::workspace::project_files(&dir.join("src"))
            .into_iter()
            .filter(|f| super::rfm_edit::is_rfm(f))
        {
            let Ok(text) = std::fs::read_to_string(&f) else {
                continue;
            };
            let Some((name, class)) = text
                .lines()
                .next()
                .and_then(|l| l.trim().strip_prefix("object "))
                .and_then(|r| r.split_once(':'))
            else {
                continue;
            };
            if !ccl::component::same_class(class.trim(), "Frame") {
                continue;
            }
            let user_class = name.trim().to_string();
            ccl::frames::register_user_component(&mut app.classes, &user_class, &text);
            classes.push(user_class);
        }
        let Some(p) = self
            .palette
            .and_then(|p| app.get_mut::<ComponentPalette>(p))
        else {
            return;
        };
        let cats = p.categories_mut();
        cats.retain(|c| c.name != "Project");
        if !classes.is_empty() {
            cats.insert(
                0,
                crate::designer::palette::PaletteCategory {
                    name: "Project".into(),
                    classes,
                    expanded: true,
                },
            );
        }
        if let Some(pc) = self.palette.and_then(|p| app.control_mut(p)) {
            pc.ctl_mut().invalidate();
        }
    }

    /// The "..." of a frame's `Exposed`: its components' properties and
    /// events to tick, each under the name forms see.
    pub fn exposed_editor(&mut self, app: &mut App, target: ComponentId) {
        let Some(root) = self.design_root else { return };
        let current: Vec<String> = app
            .get::<ccl::frames::Frame>(target)
            .map(|f| f.exposed().to_vec())
            .unwrap_or_default();
        let mut candidates: Vec<(String, String)> = Vec::new();
        for id in app.registry.owned_by(root) {
            let Some(c) = app.get_dyn(id) else { continue };
            if c.name().is_empty() {
                continue;
            }
            for p in c.prop_list() {
                if p.stored
                    && p.kind != ccl::reflect::PropKind::Object
                    && !matches!(
                        p.name,
                        "Name"
                            | "Left"
                            | "Top"
                            | "Width"
                            | "Height"
                            | "Tag"
                            | "TabOrder"
                            | "Align"
                            | "Anchors"
                    )
                {
                    candidates.push((c.name().to_string(), p.name.to_string()));
                }
            }
        }
        let name = app
            .get_dyn(target)
            .map(|c| c.name().to_string())
            .unwrap_or_default();
        if let Some(lines) =
            exposed_dialog(app, &format!("Exposed by {name}"), &candidates, &current)
        {
            let text = lines.join("\n");
            self.property_edited(app, "Exposed", &text);
            self.set_status(app, format!("{name} exposes {} member(s).", lines.len()));
        }
    }
}

thread_local! {
    /// The category New Items opened on last (Ide::new_items keeps it in the settings).
    static NEW_ITEMS_CATEGORY: std::cell::Cell<Category> = const { std::cell::Cell::new(Category::All) };
    /// The size New Items had when it closed last.
    static NEW_ITEMS_SIZE: std::cell::Cell<Option<(i32, i32)>> = const { std::cell::Cell::new(None) };
}

/// The setting that remembers New Items' category.
pub(super) const CATEGORY_SETTING: &str = "newitems.category";

/// Opens New Items on the category a setting remembered (`all`, `files`, `lang:go`); an unknown
/// one is ignored.
pub fn set_remembered_category(key: &str) {
    if let Some(c) = Category::parse(key) {
        NEW_ITEMS_CATEGORY.with(|k| k.set(c));
    }
}

/// File > New Project...: New Items opens on the project templates (every wizard), not on the units of the open project.
pub fn remember_projects_category() {
    NEW_ITEMS_CATEGORY.with(|k| k.set(Category::All));
}

/// The category New Items is on now, to remember.
pub fn category_key() -> String {
    NEW_ITEMS_CATEGORY.with(|k| k.get()).key()
}

/// The wizards a search finds across every category (words in the title, the description or the
/// languages, all of them).
pub fn search_items(text: &str) -> Vec<Wizard> {
    wizard_cats::search(text)
}

/// The New Items gallery: which wizard to run.  A tree of categories on the left, by language
/// (Rust, Go, Nim, ...: only those that have templates, a polyglot template under each of its
/// languages), All languages, and the Files that are added to the open project; the wizards of
/// the category in the middle, the selected one described on the right.  The search box above
/// finds a wizard in any category; the dialog can be resized and remembers its size and its
/// category.
pub fn new_items_dialog(app: &mut App) -> Option<Wizard> {
    let f = app.create_form::<Form>();
    let me = f.id();
    let (width, height) = NEW_ITEMS_SIZE.with(|s| s.get()).unwrap_or((820, 480));
    {
        let form = &mut app[f];
        form.form.set_caption("New Items");
        form.form.ctl.set_size(width, height);
        form.form
            .ctl
            .set_constraints(ccl::controls::SizeConstraints {
                min_width: 640,
                min_height: 340,
                ..Default::default()
            });
        form.form.set_position(Position::MainFormCenter);
        form.form.set_border_style(FormBorderStyle::Sizeable);
        form.form.set_border_icons(ccl::forms::BorderIcons::of(&[
            ccl::forms::BorderIcon::SystemMenu,
            ccl::forms::BorderIcon::Maximize,
        ]));
    }
    app.sync();
    let (cw, ch) = (
        app[f].form.client_width().max(560),
        app[f].form.client_height().max(300),
    );
    let all_sides = Anchors::of(&[
        AnchorKind::Left,
        AnchorKind::Top,
        AnchorKind::Right,
        AnchorKind::Bottom,
    ]);
    let cats: std::rc::Rc<Vec<Category>> = std::rc::Rc::new(wizard_cats::categories());
    let category = std::rc::Rc::new(std::cell::Cell::new(NEW_ITEMS_CATEGORY.with(|k| k.get())));
    if !cats.contains(&category.get()) {
        category.set(Category::All);
    }
    let shown = std::rc::Rc::new(std::cell::RefCell::new(wizard_cats::rows(category.get())));

    let search_label = app.create_control::<Label>(Some(me), me);
    {
        let l = &mut app[search_label];
        l.ctl.set_bounds(12, 17, 56, 20);
        l.set_caption("&Search:");
    }
    let search = crate::designer::filterbox::filter_box(app, me, me, "");
    {
        let e = &mut app[search];
        e.ctl.set_bounds(72, 12, cw - 84, 26);
        e.ctl.set_anchors(Anchors::of(&[
            AnchorKind::Left,
            AnchorKind::Top,
            AnchorKind::Right,
        ]));
        e.ctl.set_hint(
            "Type words of a project, a language or a file kind: every category is searched.",
        );
    }
    app[search_label].set_focus_control(Some(search.id()));

    // The categories: All languages, one per language that has templates, Files.
    let tree_w = 176;
    ccl::icons::register_all();
    let images = app.create::<ccl::imglist::ImageList>(Some(me));
    let tree = app.create_control::<ccl::comctrls::TreeView>(Some(me), me);
    {
        let glyphs: Vec<i32> = cats
            .iter()
            .map(|c| {
                let g = match c {
                    Category::All => "layers",
                    Category::Files => "folder",
                    Category::Language(id) => crate::lang::project_langs::glyph(id),
                };
                app[images].add_icon_name(g)
            })
            .collect();
        let t = &mut app[tree];
        t.images = Some(images.id());
        t.ctl.set_bounds(12, 46, tree_w, ch - 46 - 48);
        t.ctl.set_anchors(Anchors::of(&[
            AnchorKind::Left,
            AnchorKind::Top,
            AnchorKind::Bottom,
        ]));
        t.set_read_only(true);
        t.set_hint(
            "The languages that have templates. A template that uses two languages is under both.",
        );
        let mut selected = None;
        for (i, c) in cats.iter().enumerate() {
            let n = t.items_mut().add(None, c.name());
            if let Some(node) = t.items_mut().get_mut(n) {
                node.image_index = glyphs[i];
                node.selected_index = glyphs[i];
                node.data = i as u64;
            }
            if *c == category.get() {
                selected = Some(n);
            }
        }
        t.set_selected(selected);
    }
    let list_x = 12 + tree_w + 8;
    let list_w = ((cw - list_x - 12) * 11 / 20).clamp(220, 440);
    let pane_h = ch - 46 - 48;
    let list = app.create_control::<ListBox>(Some(me), me);
    {
        let l = &mut app[list];
        l.ctl.set_bounds(list_x, 46, list_w, pane_h);
        l.ctl.set_anchors(Anchors::of(&[
            AnchorKind::Left,
            AnchorKind::Top,
            AnchorKind::Bottom,
        ]));
        l.items_mut().set_from_vec(
            shown
                .borrow()
                .iter()
                .map(|r| wizard_cats::row_label(*r, category.get()))
                .collect(),
        );
        l.set_item_index(0);
    }
    let left = list_x + list_w + 12;
    let heading = app.create_control::<Label>(Some(me), me);
    {
        let l = &mut app[heading];
        l.ctl.set_bounds(left, 46, cw - left - 12, 44);
        l.set_word_wrap(true);
        l.ctl.set_anchors(Anchors::of(&[
            AnchorKind::Left,
            AnchorKind::Top,
            AnchorKind::Right,
        ]));
        l.ctl.set_font(
            Font {
                size: 12,
                ..l.ctl.font().clone()
            }
            .with_style(FontStyle::Bold),
        );
        l.set_show_accel_char(false);
    }
    let langs = app.create_control::<Label>(Some(me), me);
    {
        let l = &mut app[langs];
        l.ctl.set_bounds(left, 94, cw - left - 12, 20);
        l.ctl.set_anchors(Anchors::of(&[
            AnchorKind::Left,
            AnchorKind::Top,
            AnchorKind::Right,
        ]));
        l.ctl.set_font(Font {
            size: 9,
            color: Color::GRAY_TEXT,
            ..l.ctl.font().clone()
        });
        l.set_show_accel_char(false);
    }
    let info = app.create_control::<Label>(Some(me), me);
    {
        let l = &mut app[info];
        l.ctl.set_bounds(left, 120, cw - left - 12, pane_h - 74);
        l.ctl.set_anchors(all_sides);
        l.set_word_wrap(true);
        l.set_show_accel_char(false);
    }
    // What the detail shows for a wizard.
    let describe = move |app: &mut App, w: Option<Wizard>, searching: bool| match w {
        Some(w) => {
            app[heading].set_caption(w.title());
            let line = wizard_cats::language_line(w);
            app[langs].set_caption(if line.is_empty() {
                "Added to the open project".to_string()
            } else {
                format!("Language: {line}")
            });
            app[info].set_caption(w.description());
        }
        None => {
            app[heading].set_caption(if searching { "Nothing found" } else { "" });
            app[langs].set_caption("");
            app[info].set_caption(if searching {
                "No project, file or sample matches. Try fewer or other words, or clear the search."
            } else {
                ""
            });
        }
    };
    describe(app, shown.borrow().first().and_then(|r| r.wizard()), false);
    // What the list shows now: a category, or what the search found (each with its languages).
    let refill = {
        let (shown, category) = (shown.clone(), category.clone());
        move |app: &mut App, text: &str| {
            let searching = !text.trim().is_empty();
            let (items, cat) = if searching {
                (
                    search_items(text).into_iter().map(Row::Item).collect(),
                    Category::All,
                )
            } else {
                (wizard_cats::rows(category.get()), category.get())
            };
            *shown.borrow_mut() = items;
            let shown = shown.borrow();
            let l = &mut app[list];
            l.items_mut().set_from_vec(
                shown
                    .iter()
                    .map(|r| wizard_cats::row_label(*r, cat))
                    .collect(),
            );
            l.set_item_index(if shown.is_empty() { -1 } else { 0 });
            describe(app, shown.first().and_then(|r| r.wizard()), searching);
        }
    };
    {
        let (refill, cats, category) = (refill.clone(), cats.clone(), category.clone());
        app[tree].on_change.set(move |app, sender, _| {
            let Some(t) = sender.downcast_mut::<ccl::comctrls::TreeView>() else {
                return;
            };
            let Some(c) = t
                .selected()
                .and_then(|n| t.items().get(n))
                .and_then(|n| cats.get(n.data as usize))
                .copied()
            else {
                return;
            };
            category.set(c);
            NEW_ITEMS_CATEGORY.with(|k| k.set(c));
            // A category is chosen: the search is over.
            app[search].set_text("");
            refill(app, "");
        });
    }
    {
        let refill = refill.clone();
        app[search].on_change.set(move |app, sender, _| {
            let text = sender
                .downcast_mut::<ccl::searchbox::SearchBox>()
                .map(|e| e.text())
                .unwrap_or_default();
            refill(app, &text);
        });
    }
    // Down in the search box goes to the list.
    app[search].ctl.on_key_down.set(move |app, _, args| {
        if args.key == Some(VirtualKey::DOWN) {
            args.key = None;
            app.set_focus(list.id());
        }
    });
    {
        let shown = shown.clone();
        app[list].on_selection_change.set(move |app, sender, _| {
            let i = sender
                .downcast_mut::<ListBox>()
                .map_or(-1, |l| l.item_index());
            if let Some(w) = usize::try_from(i)
                .ok()
                .and_then(|i| shown.borrow().get(i).copied())
                .and_then(Row::wizard)
            {
                describe(app, Some(w), false);
            }
        });
    }
    app[list].on_dbl_click.set(move |app, _, _| {
        if let Some(form) = app.form_mut(me) {
            form.set_modal_result(ModalResult::Ok);
        }
    });
    for (caption, result, from_right) in [
        ("OK", ModalResult::Ok, 198),
        ("Cancel", ModalResult::Cancel, 100),
    ] {
        let b = app.create_control::<Button>(Some(me), me);
        let btn = &mut app[b];
        btn.ctl.set_caption(caption);
        btn.modal_result = result;
        btn.default = result == ModalResult::Ok;
        btn.cancel = result == ModalResult::Cancel;
        btn.ctl.set_bounds(cw - from_right, ch - 38, 86, 26);
        btn.ctl
            .set_anchors(Anchors::of(&[AnchorKind::Right, AnchorKind::Bottom]));
    }
    app.sync();
    // The search box has the focus: typing finds a wizard at once; Down moves to the list.
    app.set_focus(search.id());
    let r = app.show_modal(me);
    let chosen = (r == ModalResult::Ok)
        .then(|| usize::try_from(app[list].item_index()).ok())
        .flatten()
        .and_then(|i| shown.borrow().get(i).copied())
        .and_then(Row::wizard);
    if let Some(form) = app.control(me) {
        let size = form.ctl().size();
        NEW_ITEMS_SIZE.with(|s| s.set(Some((size.cx, size.cy))));
    }
    app.destroy(f);
    chosen
}

/// The Exposed editor: `candidates` are `(component, property)`; `current`
/// the lines exposed now (`Text=Edit1.Text`).  Returns the new lines.
pub fn exposed_dialog(
    app: &mut App,
    title: &str,
    candidates: &[(String, String)],
    current: &[String],
) -> Option<Vec<String>> {
    let parsed: Vec<ccl::frames::ExposedLine> = current
        .iter()
        .filter_map(|l| ccl::frames::parse_exposed(l))
        .collect();
    // The name each candidate is exposed under: as now, else the
    // property's own name when no other component has it, else the
    // component's name and the property's.
    let names: Vec<String> = candidates
        .iter()
        .map(|(c, p)| {
            parsed
                .iter()
                .find(|l| l.inner.eq_ignore_ascii_case(c) && l.path.eq_ignore_ascii_case(p))
                .map(|l| l.name.clone())
                .unwrap_or_else(|| {
                    let shared = candidates.iter().filter(|(_, q)| q == p).count() > 1;
                    match (shared, p.strip_prefix("On")) {
                        (false, _) => p.clone(),
                        (true, Some(ev)) => format!("On{c}{ev}"),
                        (true, None) => format!("{c}{p}"),
                    }
                })
        })
        .collect();
    let names = std::rc::Rc::new(std::cell::RefCell::new(names));
    let f = app.create_form::<Form>();
    let me = f.id();
    {
        let form = &mut app[f];
        form.form.set_caption(title);
        form.form.ctl.set_size(520, 420);
        form.form.set_position(Position::MainFormCenter);
    }
    let hint = app.create_control::<Label>(Some(me), me);
    app[hint].ctl.set_bounds(12, 10, 490, 20);
    app[hint]
        .set_caption("Tick what the forms that use this component see; select one to rename it.");
    let list = app.create_control::<CheckListBox>(Some(me), me);
    {
        let l = &mut app[list];
        l.ctl.set_bounds(12, 34, 490, 300);
        l.ctl.set_anchors(Anchors::of(&[
            AnchorKind::Left,
            AnchorKind::Top,
            AnchorKind::Right,
            AnchorKind::Bottom,
        ]));
        for (i, (c, p)) in candidates.iter().enumerate() {
            l.add(format!("{c}.{p}  as  {}", names.borrow()[i]));
            let on = parsed
                .iter()
                .any(|x| x.inner.eq_ignore_ascii_case(c) && x.path.eq_ignore_ascii_case(p));
            l.set_checked(i, on);
        }
    }
    let label = app.create_control::<Label>(Some(me), me);
    app[label].ctl.set_bounds(12, 348, 80, 22);
    app[label].set_caption("Exposed as:");
    app[label]
        .ctl
        .set_anchors(Anchors::of(&[AnchorKind::Left, AnchorKind::Bottom]));
    let edit = app.create_control::<Edit>(Some(me), me);
    app[edit].ctl.set_bounds(96, 345, 220, 24);
    app[edit]
        .ctl
        .set_anchors(Anchors::of(&[AnchorKind::Left, AnchorKind::Bottom]));
    {
        let names = names.clone();
        app[list].on_selection_change.set(move |app, sender, _| {
            let i = sender
                .downcast_mut::<CheckListBox>()
                .map_or(-1, |l| l.item_index());
            let n = usize::try_from(i)
                .ok()
                .and_then(|i| names.borrow().get(i).cloned())
                .unwrap_or_default();
            app[edit].set_text(n);
        });
    }
    {
        let names = names.clone();
        let candidates = candidates.to_vec();
        app[edit].on_change.set(move |app, sender, _| {
            let text = sender
                .downcast_mut::<Edit>()
                .map(|e| e.text().trim().to_string())
                .unwrap_or_default();
            let i = app[list].item_index();
            let Ok(i) = usize::try_from(i) else { return };
            if text.is_empty()
                || !ccl::component::is_valid_ident(&text)
                || names.borrow()[i] == text
            {
                return;
            }
            names.borrow_mut()[i] = text;
            let l = &mut app[list];
            let checks: Vec<bool> = (0..candidates.len()).map(|k| l.checked(k)).collect();
            l.set_items(
                candidates
                    .iter()
                    .zip(names.borrow().iter())
                    .map(|((c, p), n)| format!("{c}.{p}  as  {n}"))
                    .collect(),
            );
            for (k, on) in checks.into_iter().enumerate() {
                l.set_checked(k, on);
            }
            l.set_item_index(i as i32);
        });
    }
    for (caption, result, x) in [
        ("OK", ModalResult::Ok, 326),
        ("Cancel", ModalResult::Cancel, 416),
    ] {
        let b = app.create_control::<Button>(Some(me), me);
        let btn = &mut app[b];
        btn.ctl.set_caption(caption);
        btn.modal_result = result;
        btn.default = result == ModalResult::Ok;
        btn.cancel = result == ModalResult::Cancel;
        btn.ctl.set_bounds(x, 344, 86, 26);
        btn.ctl
            .set_anchors(Anchors::of(&[AnchorKind::Right, AnchorKind::Bottom]));
    }
    app.sync();
    let r = app.show_modal(me);
    let out = (r == ModalResult::Ok).then(|| {
        let l = &app[list];
        let names = names.borrow();
        l.checked_indexes()
            .into_iter()
            .map(|i| format!("{}={}.{}", names[i], candidates[i].0, candidates[i].1))
            .collect()
    });
    app.destroy(f);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_search_finds_a_wizard_on_any_page() {
        let find = |text: &str| {
            search_items(text)
                .into_iter()
                .map(|w| w.title().to_string())
                .collect::<Vec<_>>()
        };
        assert!(
            find("data module")
                .iter()
                .any(|t| t.contains("Data Module")),
            "{:?}",
            find("data module")
        );
        // All the words, on any page (tours are samples; forms are files).
        assert!(find("tour nim").iter().any(|t| t.contains("Nim")));
        assert!(find("zzqq").is_empty());
        // Titles with the word come before descriptions that only mention it.
        let form = find("form");
        let titled = form
            .iter()
            .take_while(|t| t.to_lowercase().contains("form"))
            .count();
        assert!(
            titled >= 2
                && form[titled..]
                    .iter()
                    .all(|t| !t.to_lowercase().contains("form")),
            "{form:?}"
        );
        assert_eq!(
            search_items("").len(),
            Wizard::all().len(),
            "an empty search matches everything"
        );
    }

    /// The category New Items was left on is remembered and comes back; an unknown one is ignored.
    #[test]
    fn the_gallery_remembers_its_category() {
        set_remembered_category("files");
        assert_eq!(category_key(), "files");
        set_remembered_category("lang:cobol");
        assert_eq!(
            category_key(),
            "files",
            "an unknown category leaves it as it was"
        );
        let mut app = App::headless();
        let main = app.create_form::<Form>();
        app.show_form(main);
        let seen: std::rc::Rc<std::cell::RefCell<Vec<(usize, usize)>>> = Default::default();
        let log = seen.clone();
        app.on_idle.set(move |app, _| {
            let Some(f) = app.screen.active_form().filter(|f| *f != main.id()) else {
                return;
            };
            // The tree has a node per category and the list shows only the remembered language's wizards.
            let nodes = app
                .registry
                .owned_by(f)
                .into_iter()
                .filter_map(|c| app.get::<ccl::comctrls::TreeView>(c))
                .map(|t| t.items().count())
                .next()
                .unwrap_or(0);
            let rows = app
                .registry
                .owned_by(f)
                .into_iter()
                .filter_map(|c| app.get::<ListBox>(c))
                .map(|l| l.items().len())
                .next()
                .unwrap_or(0);
            log.borrow_mut().push((nodes, rows));
            app.key_down(VirtualKey::ESCAPE, ShiftState::default());
        });
        assert!(new_items_dialog(&mut app).is_none());
        let (nodes, rows) = seen.borrow()[0];
        assert_eq!(nodes, wizard_cats::categories().len());
        // The remembered category's rows (the common types, a separator, then the language's own extras; Go's and the other
        // languages' in crates of their own are checked in the integration tests).
        assert_eq!(rows, wizard_cats::rows(Category::Files).len());
        set_remembered_category("all");
    }

    /// The gallery is a window that can be resized, and its search box has the focus.
    #[test]
    fn the_gallery_can_be_resized_and_starts_in_its_search_box() {
        let mut app = App::headless();
        let main = app.create_form::<Form>();
        app.show_form(main);
        let seen: std::rc::Rc<std::cell::RefCell<Vec<(bool, bool)>>> = Default::default();
        let log = seen.clone();
        app.on_idle.set(move |app, _| {
            let Some(f) = app.screen.active_form().filter(|f| *f != main.id()) else {
                return;
            };
            let sizeable = app
                .get::<Form>(f)
                .is_some_and(|f| f.form.border_style() == FormBorderStyle::Sizeable);
            let in_search = app.focused().is_some_and(|c| {
                app.get::<Edit>(c).is_some() || app.get::<ccl::searchbox::SearchBox>(c).is_some()
            });
            log.borrow_mut().push((sizeable, in_search));
            app.key_down(VirtualKey::ESCAPE, ShiftState::default());
        });
        assert!(new_items_dialog(&mut app).is_none());
        assert_eq!(seen.borrow().first(), Some(&(true, true)));
    }
}
