//! File > Use Data Module (Alt+F11; Delphi's File > Use Unit, for data
//! modules) and what hangs on it: the form's `Uses` list and its node in
//! the Structure view, "Bind to ..." quick actions and the pre-binding of
//! a data control dropped on a form that uses one data source, the
//! `Module.Component` choices of the Object Inspector, renames and
//! deletes that follow the project's other forms, and the message for a
//! used module that is not in the project.  The model is
//! [`crate::designer::uses`].

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use ccl::checklst::CheckListBox;
use ccl::stdctrls::Label;

use super::*;
use crate::designer::uses::{self, ModuleInfo, Rename};

/// A line of the Use Data Module dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsesEntry {
    pub name: String,
    pub caption: String,
    pub detail: String,
    pub checked: bool,
    /// Used by the form but not in the project.
    pub missing: bool,
}

/// What the dialog was closed with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UsesAnswer {
    /// OK: whether each entry is ticked.
    Apply(Vec<bool>),
    /// "Locate...": add the module's file to the project.
    Locate,
}

type DialogHook = Box<dyn FnMut(&[UsesEntry]) -> Option<UsesAnswer>>;

thread_local! {
    /// Answers the dialog instead of running it (tests: a modal loop has no user).
    static DIALOG_HOOK: RefCell<Option<DialogHook>> = const { RefCell::new(None) };
}

/// Makes the Use Data Module dialog answer with `f` (tests); `None` restores it.
pub fn set_uses_dialog_hook(f: Option<DialogHook>) {
    DIALOG_HOOK.with(|h| *h.borrow_mut() = f);
}

/// The dialog, built but not run: the form and its list of modules.
pub fn build_uses_dialog(
    app: &mut App,
    title: &str,
    entries: &[UsesEntry],
) -> (Handle<Form>, Handle<CheckListBox>) {
    let f = app.create_form::<Form>();
    {
        let form = app.get_mut::<Form>(f).unwrap();
        form.form.set_caption(title);
        form.form.ctl.set_size(640, 420);
        form.form.set_position(Position::MainFormCenter);
    }
    let bottom = app.create_control::<Panel>(Some(f.id()), f.id());
    {
        let p = app.get_mut::<Panel>(bottom).unwrap();
        p.ctl.set_height(44);
        p.ctl.set_align(Align::Bottom);
        p.bevel_outer = BevelKind::None;
    }
    let head = app.create_control::<Label>(Some(f.id()), f.id());
    {
        let l = app.get_mut::<Label>(head).unwrap();
        l.ctl.set_caption("Tick the data modules this form uses; the Object Inspector then offers their data sources and datasets.");
        l.ctl.set_height(36);
        l.ctl.set_align(Align::Top);
        l.set_word_wrap(true);
    }
    let detail = app.create_control::<Label>(Some(f.id()), f.id());
    {
        let l = app.get_mut::<Label>(detail).unwrap();
        l.ctl.set_height(54);
        l.ctl.set_align(Align::Bottom);
        l.set_word_wrap(true);
    }
    let list = app.create_control::<CheckListBox>(Some(f.id()), f.id());
    {
        let l = app.get_mut::<CheckListBox>(list).unwrap();
        l.ctl.set_align(Align::Client);
        for e in entries {
            let i = l.add(e.caption.clone());
            l.set_checked(i, e.checked);
        }
        l.set_item_index(if entries.is_empty() { -1 } else { 0 });
    }
    let (lid, did) = (list.id(), detail.id());
    let details: Vec<String> = entries.iter().map(|e| e.detail.clone()).collect();
    let show = move |app: &mut App| {
        let i = app.get::<CheckListBox>(lid).map_or(-1, |l| l.item_index());
        let text = usize::try_from(i)
            .ok()
            .and_then(|i| details.get(i).cloned())
            .unwrap_or_default();
        if let Some(l) = app.get_mut::<Label>(did) {
            l.ctl.set_caption(text);
        }
    };
    show(app);
    let show2 = show.clone();
    app.get_mut::<CheckListBox>(list)
        .unwrap()
        .on_selection_change
        .set(move |app, _, _| show2(app));
    // The buttons: OK, Cancel, and Locate for a module the project lost.
    for (caption, left, result, retry) in [
        ("OK", 332, ModalResult::Ok, false),
        ("Cancel", 432, ModalResult::Cancel, false),
        ("Locate...", 8, ModalResult::Retry, true),
    ] {
        if retry && !entries.iter().any(|e| e.missing) {
            continue;
        }
        let b = app.create_control::<Button>(Some(f.id()), bottom.id());
        let btn = app.get_mut::<Button>(b).unwrap();
        btn.ctl.set_caption(caption);
        btn.ctl.set_bounds(left, 8, 94, 28);
        btn.modal_result = result;
        btn.default = result == ModalResult::Ok;
        btn.cancel = result == ModalResult::Cancel;
    }
    app.sync();
    (f, list)
}

/// What each entry of a dialog built by [`build_uses_dialog`] is ticked as.
pub fn read_uses_dialog(app: &App, list: Handle<CheckListBox>) -> Vec<bool> {
    app.get::<CheckListBox>(list)
        .map(|l| (0..l.items().len()).map(|i| l.checked(i)).collect())
        .unwrap_or_default()
}

pub fn run_uses_dialog(app: &mut App, title: &str, entries: &[UsesEntry]) -> Option<UsesAnswer> {
    if let Some(mut hook) = DIALOG_HOOK.with(|h| h.borrow_mut().take()) {
        let a = hook(entries);
        DIALOG_HOOK.with(|h| *h.borrow_mut() = Some(hook));
        return a;
    }
    let (f, list) = build_uses_dialog(app, title, entries);
    let r = app.show_modal(f.id());
    let ticks = read_uses_dialog(app, list);
    app.destroy(f);
    match r {
        ModalResult::Ok => Some(UsesAnswer::Apply(ticks)),
        ModalResult::Retry => Some(UsesAnswer::Locate),
        _ => None,
    }
}

/// What applying a choice of modules did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UsesChange {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    /// Modules that stay used: a control still refers to them (module, `Component.Property`s).
    pub kept: Vec<(String, Vec<String>)>,
}

impl Ide {
    /// `text` entered for `path` of the selection, as the Object Inspector
    /// does it (a reference list's "Use <Module>..." entry, a typed
    /// `Module.Component`, a rename).
    pub fn inspector_edit(&mut self, app: &mut App, path: &str, text: &str) {
        self.property_edited(app, path, text);
    }

    /// The folder of the project of the designed form.
    pub fn uses_project_dir(&self, app: &mut App) -> Option<PathBuf> {
        let file = self
            .with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten()?;
        let p = Path::new(&file);
        let cargo = p
            .ancestors()
            .skip(1)
            .take(6)
            .find(|d| d.join("Cargo.toml").is_file())
            .map(|d| d.to_path_buf());
        self.project_root
            .clone()
            .filter(|r| p.starts_with(r))
            .or(cargo)
            .or_else(|| p.parent().map(|d| d.to_path_buf()))
    }

    pub fn uses_form_file(&self, app: &mut App) -> Option<PathBuf> {
        self.with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten()
            .map(PathBuf::from)
    }

    /// The modules the designed form uses.
    pub fn current_uses(&self, app: &App) -> Vec<String> {
        self.design_root
            .map(|r| uses::design_uses(app, r))
            .unwrap_or_default()
    }

    /// The project's data modules other than the designed one.
    pub fn uses_modules(&mut self, app: &mut App) -> Vec<ModuleInfo> {
        let (Some(dir), file) = (self.uses_project_dir(app), self.uses_form_file(app)) else {
            return Vec::new();
        };
        uses::project_modules(&dir, file.as_deref())
    }

    /// File > Use Data Module...
    pub fn use_data_module(&mut self, app: &mut App) {
        let Some(root) = self.design_root else { return };
        if self.uses_project_dir(app).is_none() {
            self.set_status(app, "Save the form in a project first: Use Data Module lists the project's data modules.");
            return;
        }
        let modules = self.uses_modules(app);
        let used = self.current_uses(app);
        let mut entries: Vec<UsesEntry> = modules
            .iter()
            .map(|m| UsesEntry {
                name: m.name.clone(),
                caption: m.name.clone(),
                detail: describe(m),
                checked: used.iter().any(|u| u.eq_ignore_ascii_case(&m.name)),
                missing: false,
            })
            .collect();
        for u in &used {
            if !modules.iter().any(|m| m.name.eq_ignore_ascii_case(u)) {
                entries.push(UsesEntry { name: u.clone(), caption: format!("{u}  (missing from the project)"), detail: format!("{u} is not in the project: untick it to remove it from Uses, or Locate... to add its file."), checked: true, missing: true });
            }
        }
        if entries.is_empty() {
            self.set_status(app, "The project has no data module: File > New Data Module (or New Database Data Module) makes one.");
            return;
        }
        let form = app
            .get_dyn(root)
            .map(|c| c.name().to_string())
            .unwrap_or_default();
        match run_uses_dialog(app, &format!("Use Data Module - {form}"), &entries) {
            Some(UsesAnswer::Apply(ticks)) => {
                let wanted: Vec<String> = entries
                    .iter()
                    .zip(ticks)
                    .filter(|(_, t)| *t)
                    .map(|(e, _)| e.name.clone())
                    .collect();
                self.apply_uses(app, &wanted);
            }
            Some(UsesAnswer::Locate) => self.explorer_add_existing(app),
            None => {}
        }
        self.refresh(app);
    }

    /// Makes the form use exactly `wanted` (one undo step).  A module that
    /// a control still refers to stays used and is reported.
    pub fn apply_uses(&mut self, app: &mut App, wanted: &[String]) -> UsesChange {
        let mut change = UsesChange::default();
        let Some(root) = self.design_root else {
            return change;
        };
        let current = uses::design_uses(app, root);
        let text = self
            .with_surface(app, |app, s| s.snapshot(app))
            .unwrap_or_default();
        let mut next: Vec<String> = Vec::new();
        for u in &current {
            if wanted.iter().any(|w| w.eq_ignore_ascii_case(u)) {
                next.push(u.clone());
                continue;
            }
            let refs: Vec<String> = uses::references(&text, Some(u))
                .iter()
                .map(uses::Reference::describe)
                .collect();
            if refs.is_empty() {
                change.removed.push(u.clone());
            } else {
                next.push(u.clone());
                change.kept.push((u.clone(), refs));
            }
        }
        for w in wanted {
            if !next.iter().any(|n| n.eq_ignore_ascii_case(w)) {
                next.push(w.clone());
                change.added.push(w.clone());
            }
        }
        if next != current {
            self.with_surface(app, |app, s| {
                s.checkpoint(app);
                uses::set_design_uses(app, root, next);
                s.after_change(app);
            });
        }
        for (m, refs) in &change.kept {
            let msg = format!(
                "[uses] {m} is still used by {}: clear those properties first, then remove it from Uses.",
                refs.join(", ")
            );
            self.add_message(app, msg.clone(), None);
            self.set_status(app, msg);
        }
        if change.kept.is_empty() {
            let msg = match (change.added.is_empty(), change.removed.is_empty()) {
                (false, true) => format!("Uses {}.", change.added.join(", ")),
                (true, false) => format!("No longer uses {}.", change.removed.join(", ")),
                (false, false) => format!(
                    "Uses {}; no longer {}.",
                    change.added.join(", "),
                    change.removed.join(", ")
                ),
                (true, true) => "The form's data modules are unchanged.".to_string(),
            };
            self.set_status(app, msg);
        }
        self.refresh(app);
        change
    }

    /// Adds `module` to the form's `Uses` (no question asked).
    pub fn add_use(&mut self, app: &mut App, module: &str) -> bool {
        let Some(root) = self.design_root else {
            return false;
        };
        let mut cur = uses::design_uses(app, root);
        if cur.iter().any(|u| u.eq_ignore_ascii_case(module)) {
            return false;
        }
        cur.push(module.to_string());
        self.with_surface(app, |app, s| {
            uses::set_design_uses(app, root, cur);
            s.after_change(app);
        });
        true
    }

    /// The Object Inspector took "Use <Module>..." for `path` of `target`:
    /// the module is used from now on, and set when it offers exactly one
    /// fitting component.
    pub fn use_entry_chosen(
        &mut self,
        app: &mut App,
        target: ComponentId,
        path: &str,
        module: &str,
    ) {
        let Some(root) = self.design_root else { return };
        let known = self.uses_modules(app);
        let Some(name) = known
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case(module))
            .map(|m| m.name.clone())
        else {
            self.set_status(
                app,
                format!("{module} is not a data module of the project."),
            );
            return;
        };
        self.add_use(app, &name);
        let prefix = format!("{name}.");
        let fitting: Vec<String> =
            crate::designer::propgrid::ref_candidates(app, root, target, path)
                .into_iter()
                .filter(|c| c.starts_with(&prefix))
                .collect();
        match fitting.as_slice() {
            [one] => {
                let one = one.clone();
                let r = self.with_surface(app, |app, s| s.set_property(app, target, path, &one));
                match r {
                    Some(Err(e)) => self.set_status(app, format!("{path}: {e}")),
                    _ => self.set_status(app, format!("Uses {name}; {path} = {one}")),
                }
            }
            _ => self.set_status(
                app,
                format!("Uses {name}: pick one of its components for {path} in the list."),
            ),
        }
        self.refresh(app);
    }

    /// If `text` (just entered in the Object Inspector) names a component
    /// of a project module, the module is used.
    pub fn uses_after_edit(&mut self, app: &mut App, text: &str) {
        let Some((m, c)) = text.trim().split_once('.') else {
            return;
        };
        if m.is_empty() || c.is_empty() || c.contains('.') {
            return;
        }
        let Some(name) = crate::designer::livedata::module_copies()
            .into_iter()
            .map(|c| c.0)
            .find(|n| n.eq_ignore_ascii_case(m))
        else {
            return;
        };
        if self.add_use(app, &name) {
            self.set_status(app, format!("{name} was added to Uses."));
        }
    }

    /// After a form is loaded: the modules it refers to are in its `Uses`
    /// (older forms did not list them), and a used module the project does
    /// not have is told, once, with what to do.
    pub fn uses_after_load(&mut self, app: &mut App, path: &str) {
        let Some(root) = self.design_root else { return };
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        let Some(dir) = self.uses_project_dir(app) else {
            return;
        };
        let modules = uses::project_modules(&dir, Some(Path::new(path)));
        let known: Vec<String> = modules.iter().map(|m| m.name.clone()).collect();
        let wanted = uses::effective_uses(&text, &known);
        if wanted != uses::design_uses(app, root) {
            self.with_surface(app, |app, s| {
                uses::set_design_uses(app, root, wanted.clone());
                // Not an edit of the user's: the form stays unmodified.
                s.designer.saved = Some(s.snapshot(app));
                s.designer.modified = false;
            });
        }
        let form = app
            .get_dyn(root)
            .map(|c| c.name().to_string())
            .unwrap_or_default();
        for u in wanted
            .iter()
            .filter(|u| !known.iter().any(|k| k.eq_ignore_ascii_case(u)))
        {
            let msg = format!(
                "[uses] {form} uses the data module {u}, which is not in the project. Locate: File > Use Data Module... > Locate (adds its file); Remove: untick it there. Until then its data sources are unresolved."
            );
            self.add_message(app, msg.clone(), None);
            self.set_status(app, format!("{form} uses the missing data module {u}: double-click Uses in the Structure view to locate or remove it."));
        }
    }

    /// Save All of a form that uses data modules: each module's unit lists
    /// its components (so the program registers their classes, and their
    /// engines link), from the copy of the module loaded beside the form.
    /// Returns the unit files that changed.
    pub fn uses_sync_modules(&mut self, app: &mut App, form_file: &Path) -> Option<Vec<PathBuf>> {
        let Some(root) = self.design_root else {
            return Some(Vec::new());
        };
        let mut changed = Vec::new();
        let modules = self.uses_modules(app);
        for used in uses::design_uses(app, root) {
            let Some(info) = modules.iter().find(|m| m.name.eq_ignore_ascii_case(&used)) else {
                continue;
            };
            let Some((name, mroot)) = crate::designer::livedata::module_copies()
                .into_iter()
                .find(|c| c.0.eq_ignore_ascii_case(&used))
            else {
                continue;
            };
            let units = crate::lang::form_units_for(&info.file);
            let unit = units.unit_path(&info.file);
            if !unit.exists() || unit == units.unit_path(form_file) {
                continue;
            }
            let before = std::fs::read_to_string(&unit).ok();
            if !self.flush_doc(app, &unit) {
                self.set_status(
                    app,
                    format!(
                        "{} has unsaved changes that could not be saved; nothing was changed in it.",
                        unit.display()
                    ),
                );
                return None;
            }
            let fields = crate::designer::form_fields(app, mroot);
            if let Err(e) = units.sync_components(&unit, &name, &fields) {
                self.set_status(app, format!("Could not update {}: {e}", unit.display()));
                return None;
            }
            self.reload_doc(app, &unit);
            if std::fs::read_to_string(&unit).ok() != before {
                changed.push(unit);
            }
        }
        Some(changed)
    }

    /// Before the form is written: its `Uses` covers every reference.
    pub fn uses_before_save(&mut self, app: &mut App) {
        let Some(root) = self.design_root else { return };
        let Some(dir) = self.uses_project_dir(app) else {
            return;
        };
        let text = self
            .with_surface(app, |app, s| s.snapshot(app))
            .unwrap_or_default();
        let known: Vec<String> = uses::project_modules(&dir, self.uses_form_file(app).as_deref())
            .into_iter()
            .map(|m| m.name)
            .collect();
        let wanted = uses::effective_uses(&text, &known);
        if wanted != uses::design_uses(app, root) {
            uses::set_design_uses(app, root, wanted);
        }
    }

    /// A component (or the module itself) of the designed data module was renamed.
    pub fn uses_note_rename(&mut self, app: &mut App, target: ComponentId, old: &str, new: &str) {
        let Some(root) = self
            .design_root
            .filter(|r| crate::designer::is_data_module(app, *r))
        else {
            return;
        };
        if old == new || old.is_empty() || new.is_empty() {
            return;
        }
        let r = if target == root {
            Rename::Module {
                old: old.to_string(),
                new: new.to_string(),
            }
        } else {
            let module = app
                .get_dyn(root)
                .map(|c| c.name().to_string())
                .unwrap_or_default();
            Rename::Component {
                module,
                old: old.to_string(),
                new: new.to_string(),
            }
        };
        self.with_surface(app, |_, s| {
            if let Some(step) = s.designer.last_step() {
                s.designer.renames.note(step, r);
            }
        });
        self.set_status(app, format!("Renamed {old} to {new}: the project's forms that refer to it are updated when the data module is saved."));
    }

    /// After the data module at `path` was saved: its renames (and those undone since the last
    /// save) reach the project's other forms (the files; a form open in the designer is
    /// this one).  Returns the files changed.
    pub fn uses_after_save(&mut self, app: &mut App, path: &str) -> Vec<PathBuf> {
        let renames: Vec<Rename> = self
            .with_surface(app, |_, s| s.designer.renames.take_pending())
            .unwrap_or_default();
        if renames.is_empty() {
            return Vec::new();
        }
        let Some(dir) = self.uses_project_dir(app) else {
            return Vec::new();
        };
        let mut changed = Vec::new();
        for f in uses::project_rfms(&dir) {
            if f.as_path() == Path::new(path) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&f) else {
                continue;
            };
            let mut t = text.clone();
            for r in &renames {
                t = match r {
                    Rename::Module { old, new } => uses::rename_module_in(&t, old, new).0,
                    Rename::Component { module, old, new } => {
                        uses::rename_component_in(&t, module, old, new).0
                    }
                };
            }
            if t != text {
                match ccl::fsutil::write_atomic(&f, &t) {
                    Ok(()) => {
                        self.reload_doc(app, &f);
                        changed.push(f);
                    }
                    Err(e) => {
                        let msg = io_message("update the references in", &f, &e);
                        self.add_message(app, format!("[uses] {msg}"), None);
                        self.set_status(app, msg);
                    }
                }
            }
        }
        if !changed.is_empty() {
            let names: Vec<String> = changed
                .iter()
                .filter_map(|f| f.file_name().map(|n| n.to_string_lossy().to_string()))
                .collect();
            let msg = format!(
                "[uses] Updated the references to the renamed data module components in {}.",
                names.join(", ")
            );
            self.add_message(app, msg.clone(), None);
            self.set_status(app, msg);
        }
        changed
    }

    /// What to say before the file `path` is deleted or removed: the forms
    /// that use it, when it is a data module.
    pub fn uses_delete_warning(&mut self, app: &mut App, path: &Path) -> Option<String> {
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("rfm"))
        {
            return None;
        }
        let module = uses::scan_module(&std::fs::read_to_string(path).ok()?, path)?;
        let dir = self
            .uses_project_dir(app)
            .or_else(|| self.project_root.clone())?;
        let users = uses::users_of(&dir, &module.name);
        if users.is_empty() {
            return None;
        }
        let list: Vec<String> = users
            .iter()
            .map(|u| {
                if u.refs.is_empty() {
                    u.form.clone()
                } else {
                    format!("{} ({})", u.form, u.refs.join(", "))
                }
            })
            .collect();
        Some(format!(
            "{} is a data module that these forms use: {}.\n\nThey will not find its components any more (they show a message when opened).",
            module.name,
            list.join("; ")
        ))
    }

    // ---- quick actions on a data control ---------------------------------

    /// The data sources of the used modules that control `target` could
    /// show (`Module.Source`).
    pub fn bind_candidates(&self, app: &App, target: ComponentId) -> Vec<String> {
        let Some(root) = self.design_root else {
            return Vec::new();
        };
        if target == root
            || !app.control(target).is_some()
            || !app
                .get_dyn(target)
                .is_some_and(|c| c.has_prop("DataSource") && c.as_data_set().is_none())
        {
            return Vec::new();
        }
        crate::designer::propgrid::ref_candidates(app, root, target, "DataSource")
            .into_iter()
            .filter(|c| c.contains('.'))
            .collect()
    }

    /// The key of the designer's popup entries made here (the menu is
    /// rebuilt when it changes).
    pub fn uses_popup_key(&self, app: &App, target: Option<ComponentId>) -> String {
        let binds = target
            .map(|t| self.bind_candidates(app, t))
            .unwrap_or_default();
        format!("\u{1}uses {}", binds.join(","))
    }

    /// "Use Data Module..." and "Bind to ..." in the designer's context menu.
    pub fn uses_popup_items(
        &mut self,
        app: &mut App,
        popup: ComponentId,
        target: Option<ComponentId>,
    ) {
        let me = self.me();
        if let Some(t) = target {
            for name in self.bind_candidates(app, t).into_iter().take(8) {
                let item = app.create_menu_item(Some(me), popup, &format!("Bind to {name}"));
                if let Some(mi) = app.get_mut::<MenuItem>(item) {
                    mi.on_click.set(move |app, _, _| {
                        let n = name.clone();
                        app.with_taken_as::<Ide, _>(me, |app, ide| ide.bind_to_source(app, t, &n));
                    });
                }
            }
        }
        let item = app.create_menu_item(Some(me), popup, "Use Data &Module...");
        if let Some(mi) = app.get_mut::<MenuItem>(item) {
            mi.on_click.set(move |app, _, _| {
                app.with_taken_as::<Ide, _>(me, |app, ide| {
                    ide.execute(app, IdeCommand::UseDataModule)
                });
            });
        }
    }

    /// Sets `target`'s `DataSource` to the module's data source `qualified`.
    pub fn bind_to_source(&mut self, app: &mut App, target: ComponentId, qualified: &str) -> bool {
        let r = self.with_surface(app, |app, s| {
            s.set_property(app, target, "DataSource", qualified)
        });
        match r {
            Some(Ok(())) => {
                self.uses_after_edit(app, qualified);
                self.set_status(app, format!("DataSource = {qualified}"));
                self.refresh(app);
                true
            }
            Some(Err(e)) => {
                self.set_status(app, format!("DataSource: {e}"));
                false
            }
            None => false,
        }
    }

    /// A control was dropped on the form: when the form uses exactly one
    /// data source of its modules, a data control starts bound to it.
    pub fn uses_prebind_dropped(&mut self, app: &mut App, id: ComponentId) {
        let Some(root) = self.design_root else { return };
        if crate::designer::is_data_module(app, root) {
            return;
        }
        let unset = app
            .get_dyn(id)
            .and_then(|c| c.get_prop("DataSource"))
            .is_some_and(|v| v.as_ref().flatten().is_none());
        let cands = self.bind_candidates(app, id);
        if !unset || cands.len() != 1 {
            return;
        }
        let one = cands[0].clone();
        let name = app
            .get_dyn(id)
            .map(|c| c.name().to_string())
            .unwrap_or_default();
        let r = self.with_surface(app, |app, s| {
            inspector::apply(app, root, id, "DataSource", &one).map(|()| s.after_change(app))
        });
        if let Some(Ok(())) = r {
            self.set_status(app, format!("{name} is bound to {one} (the only data source of the data modules this form uses)."));
        }
    }
}

pub fn describe(m: &ModuleInfo) -> String {
    let sets: Vec<String> = m
        .datasets
        .iter()
        .map(|d| format!("{} ({})", d.name, d.class))
        .collect();
    let sources: Vec<String> = m
        .sources
        .iter()
        .map(|s| {
            format!(
                "{}{}",
                s.name,
                s.dataset
                    .as_ref()
                    .map(|d| format!(" -> {d}"))
                    .unwrap_or_default()
            )
        })
        .collect();
    format!(
        "{}\nDatasets: {}\nData sources: {}",
        m.name,
        if sets.is_empty() {
            "none".into()
        } else {
            sets.join(", ")
        },
        if sources.is_empty() {
            "none".into()
        } else {
            sources.join(", ")
        }
    )
}
