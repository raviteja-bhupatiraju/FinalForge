use super::*;

impl Ide {
    /// F11: the Object Inspector, or back to what was being edited.
    pub fn toggle_inspector(&mut self, app: &mut App) {
        let Some(grid) = self.inspector else { return };
        if app.screen.focused == Some(grid.id()) {
            let active = self
                .rfm_group(app)
                .and_then(|p| app.get::<PageControl>(p))
                .and_then(|p| p.active_page());
            let text_tab = self
                .rfm_memo
                .filter(|_| active.is_some() && active == self.rfm_page.map(|p| p.id()));
            match self.active_editor(app).or(text_tab) {
                Some(e) => {
                    app.set_focus(e.id());
                }
                None => self.focus_designer(app),
            }
            return;
        }
        // Closed with its tab: it comes back (laid out before it can take the keyboard).
        if !self.pane_visible(app, "inspector") {
            self.show_pane(app, "inspector");
            app.sync();
        }
        if let Some(p) = self.inspector_pages {
            let page = app.control(grid.id()).and_then(|c| c.ctl().parent());
            app.with_taken_as::<PageControl, _>(p, |app, pc| pc.select_page(app, page));
        }
        app.set_focus(grid.id());
    }

    pub fn focus_designer(&mut self, app: &mut App) {
        if let Some(s) = self.surface {
            app.set_focus(s.id());
        }
    }

    pub fn structure_clicked(&mut self, app: &mut App, index: i32) {
        if index < 0 {
            return;
        }
        if let Some(id) = self.tree_ids.get(index as usize).copied() {
            self.with_surface(app, |app, s| s.select_one(app, id));
            self.refresh(app);
        }
    }

    /// A data module is designed: the palette offers non-visual
    /// components only (visual controls can't go on it); a form gets them
    /// all back.
    pub fn sync_palette_to_root(&mut self, app: &mut App, root: ComponentId) {
        let data_module = super::super::is_data_module(app, root);
        if self.palette_for_data_module == Some(data_module) {
            return;
        }
        self.palette_for_data_module = Some(data_module);
        let hidden: std::collections::HashSet<String> = if data_module {
            self.palette_classes
                .iter()
                .filter(|c| {
                    app.classes
                        .construct(c)
                        .is_some_and(|comp| comp.as_control().is_some())
                })
                .cloned()
                .collect()
        } else {
            Default::default()
        };
        if let Some(p) = self
            .palette
            .and_then(|p| app.get_mut::<ComponentPalette>(p))
        {
            p.set_hidden(hidden);
        }
    }

    pub fn filter_palette(&mut self, app: &mut App, text: &str) {
        if let Some(p) = self
            .palette
            .and_then(|p| app.get_mut::<ComponentPalette>(p))
        {
            p.set_filter(text);
        }
    }

    pub fn filter_inspector(&mut self, app: &mut App, text: &str) {
        for g in [self.inspector, self.events].into_iter().flatten() {
            let t = text.to_string();
            app.with_taken_as::<PropertyGrid, _>(g, |app, pg| pg.set_filter(app, t));
        }
    }

    /// The inspector's view options: 0 all (A-Z), 1 modified only, 2 pin the selected property.
    pub fn inspector_view(&mut self, app: &mut App, events: bool, mode: u8, on: bool) {
        let g = if events { self.events } else { self.inspector };
        if let Some(g) = g {
            app.with_taken_as::<PropertyGrid, _>(g, |app, pg| match mode {
                0 => pg.set_grouped(app, !on),
                1 => pg.set_modified_only(app, on),
                _ => {
                    if let Some(n) = pg
                        .selected_row()
                        .filter(|r| {
                            r.top
                                && r.member.is_none()
                                && !super::super::propgrid::is_category_row(r)
                        })
                        .map(|r| r.name.clone())
                    {
                        pg.toggle_pin(app, &n);
                    }
                }
            });
            self.save_inspector_view(app, events);
        }
    }

    /// Puts the selected row's value (or name) of the grid on the clipboard.
    pub fn copy_inspector_row(&mut self, app: &mut App, events: bool, value: bool) {
        let Some(g) = (if events { self.events } else { self.inspector }) else {
            return;
        };
        let ok = app.with_taken_as::<PropertyGrid, _>(g, |app, pg| pg.copy_selected(app, value));
        if ok == Some(true) {
            self.set_status(
                app,
                if value {
                    "Property value copied."
                } else {
                    "Property name copied."
                },
            );
        }
    }

    /// "Arrange by Category" of the Properties (or Events) grid.
    pub fn arrange_inspector_by_category(&mut self, app: &mut App, events: bool, on: bool) {
        let g = if events { self.events } else { self.inspector };
        if let Some(g) = g {
            app.with_taken_as::<PropertyGrid, _>(g, |app, pg| {
                pg.set_sort(
                    app,
                    if on {
                        ccl::propgrid::PropertySort::Categorized
                    } else {
                        ccl::propgrid::PropertySort::Alphabetical
                    },
                );
            });
        }
    }

    pub fn set_events_mode(&mut self, app: &mut App, events: bool) {
        self.show_events = events;
        if let Some(pages) = self.inspector_pages {
            let target = app
                .get::<PageControl>(pages)
                .map(|p| p.pages(app))
                .and_then(|p| p.get(usize::from(events)).copied());
            app.with_taken_as::<PageControl, _>(pages, |app, pc| {
                pc.select_page(app, target);
            });
        }
        self.refresh(app);
    }

    /// The component the inspector shows.
    pub fn inspected(&self, app: &mut App) -> Option<ComponentId> {
        let root = self.design_root?;
        Some(
            self.with_surface(app, |_, s| s.designer.selected())
                .flatten()
                .unwrap_or(root),
        )
    }

    /// A value was entered in the object inspector.
    pub fn property_edited(&mut self, app: &mut App, path: &str, text: &str) {
        self.property_edited_for(app, &[], path, text);
    }

    /// A value was entered for `targets` (empty: the selection), which may
    /// no longer be the selection when an editor commits late.
    pub fn property_edited_for(
        &mut self,
        app: &mut App,
        targets: &[ComponentId],
        path: &str,
        text: &str,
    ) {
        let targets: Vec<ComponentId> =
            targets.iter().copied().filter(|t| app.exists(*t)).collect();
        let Some(target) = targets.first().copied().or_else(|| self.inspected(app)) else {
            return;
        };
        // The "Use <Module>..." entry of a reference list.
        if let Some(module) = text
            .trim()
            .strip_prefix("Use ")
            .and_then(|t| t.strip_suffix("..."))
        {
            self.use_entry_chosen(app, target, path, module.trim());
            return;
        }
        let old_name = path
            .eq_ignore_ascii_case("Name")
            .then(|| app.get_dyn(target).map(|c| c.name().to_string()))
            .flatten();
        // The handler an event had, to clean up its code when it goes.
        let old_handler = (inspector::kind_of(app, target, path) == Some(PropKind::Event))
            .then(|| {
                let v = app.get_dyn(target).and_then(|c| c.get_path(path))?;
                v.as_method().flatten()
            })
            .flatten()
            .filter(|old| old != text.trim());
        let mut ids = if targets.is_empty() {
            self.with_surface(app, |_, s| s.designer.selection().to_vec())
                .unwrap_or_default()
        } else {
            targets.clone()
        };
        if ids.is_empty() {
            ids.push(target);
        }
        let result = self
            .with_surface(app, |app, s| s.set_property_all(app, &ids, path, text))
            .unwrap_or(Ok(()));
        match result {
            Ok(()) => {
                self.set_status(app, format!("{path} = {text}"));
                self.live_data_edited(app, &ids, path);
                self.uses_after_edit(app, text);
                if let Some(old) = old_name {
                    self.uses_note_rename(app, target, &old, text.trim());
                }
                if let Some(old) = old_handler {
                    self.handler_renamed(app, &old, text.trim());
                }
            }
            Err(e) => self.set_status(app, format!("{path}: {e}")),
        }
        self.refresh(app);
    }

    /// An event's handler changed from `old` to `new` (empty: cleared).
    /// When no event uses `old` any more, its code follows Delphi: a
    /// renamed handler is renamed in the code file, and a cleared one is
    /// removed only if its body is empty – code you wrote is never deleted.
    pub fn handler_renamed(&mut self, app: &mut App, old: &str, new: &str) {
        if self.form_handlers(app).iter().any(|h| h.0 == old) {
            return;
        }
        let Some(rfm) = self
            .with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten()
        else {
            return;
        };
        let unit = crate::lang::form_units_for(std::path::Path::new(&rfm))
            .unit_path(std::path::Path::new(&rfm));
        if !self.flush_doc(app, &unit) {
            self.set_status(
                app,
                format!(
                    "{} has unsaved changes that could not be saved; nothing was changed in it.",
                    unit.display()
                ),
            );
            return;
        }
        let before = std::fs::read_to_string(&unit).unwrap_or_default();
        if self.handler_renamed_on_disk(app, &unit, old, new) {
            let after = std::fs::read_to_string(&unit).unwrap_or_default();
            let step = self.with_surface(app, |_, s| s.designer.last_step());
            if let Some(step) = step.flatten().filter(|_| before != after) {
                self.handler_code.push(HandlerCode {
                    step,
                    unit: unit.clone(),
                    old: old.to_string(),
                    new: new.to_string(),
                    before,
                    after,
                    undone: false,
                });
            }
            self.reload_doc(app, &unit);
        }
    }

    /// Brings the handlers' code in line with the undo steps that renamed or removed them.
    pub fn handler_code_follow(&mut self, app: &mut App) {
        if self.handler_code.is_empty() {
            return;
        }
        let mut notes = std::mem::take(&mut self.handler_code);
        let Some(applied) = self.with_surface(app, |_, s| {
            notes.retain(|n| s.designer.step_applied(n.step).is_some());
            let on = |n: &HandlerCode| s.designer.step_applied(n.step) == Some(true);
            notes.iter().map(on).collect::<Vec<bool>>()
        }) else {
            self.handler_code = notes;
            return;
        };
        for (n, on) in notes.iter_mut().zip(&applied).rev() {
            if !on && !n.undone {
                n.undone = true;
                self.handler_code_undo(app, n);
            }
        }
        for (n, on) in notes.iter_mut().zip(&applied) {
            if *on && n.undone {
                n.undone = false;
                self.handler_code_redo(app, n);
            }
        }
        self.handler_code = notes;
    }

    /// The event of `n` has its old handler again: so does the code, unless what the user wrote
    /// since leaves no place for it.
    fn handler_code_undo(&mut self, app: &mut App, n: &HandlerCode) {
        let unit = n.unit.as_path();
        let units = crate::lang::form_units_for(unit);
        let done = (|| {
            if !self.flush_doc(app, unit) {
                return Err("it has unsaved changes that could not be saved".to_string());
            }
            let now = std::fs::read_to_string(unit).map_err(|e| e.to_string())?;
            if units.handler_line(&now, &n.old).is_some() {
                return Ok(());
            }
            let edited = || "it was edited since".to_string();
            if now != n.after && !n.new.is_empty() {
                return match units.rename_handler(unit, &n.new, &n.old) {
                    Ok(true) => Ok(()),
                    Ok(false) => Err(edited()),
                    Err(e) => Err(e.to_string()),
                };
            }
            let text = crate::vcs::diff::reapply(&n.after, &n.before, &now).ok_or_else(edited)?;
            ccl::fsutil::write_atomic(unit, text).map_err(|e| e.to_string())?;
            if !units.generated_files(unit).is_empty() {
                self.sync_form_struct(app, unit);
            }
            Ok(())
        })();
        let file = unit.file_name().unwrap_or_default().to_string_lossy();
        match done {
            Ok(()) => {
                self.reload_doc(app, unit);
                self.set_status(app, format!("{} is back in {file}.", n.old));
            }
            Err(why) => self.set_status_as(
                app,
                notifications::Severity::Warning,
                "Form Designer",
                None,
                format!(
                    "{} could not be brought back in {file}: {why}; the file was not changed.",
                    n.old
                ),
            ),
        }
    }

    /// The edit of `n` was made again: the code follows as it did the first time.
    fn handler_code_redo(&mut self, app: &mut App, n: &mut HandlerCode) {
        if self.form_handlers(app).iter().any(|h| h.0 == n.old) {
            return;
        }
        if !self.flush_doc(app, &n.unit) {
            self.set_status(
                app,
                format!(
                    "{} has unsaved changes that could not be saved; nothing was changed in it.",
                    n.unit.display()
                ),
            );
            return;
        }
        let before = std::fs::read_to_string(&n.unit).unwrap_or_default();
        if self.handler_renamed_on_disk(app, &n.unit, &n.old, &n.new) {
            n.after = std::fs::read_to_string(&n.unit).unwrap_or_default();
            n.before = before;
            self.reload_doc(app, &n.unit);
        }
    }

    /// The code-file part of [`handler_renamed`]; returns whether the file
    /// changed.
    pub fn handler_renamed_on_disk(
        &mut self,
        app: &mut App,
        unit: &std::path::Path,
        old: &str,
        new: &str,
    ) -> bool {
        let file = unit
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_default();
        let units = crate::lang::form_units_for(unit);
        if !new.is_empty() {
            match units.rename_handler(unit, old, new) {
                Ok(true) => self.set_status(app, format!("Renamed {old} to {new} in {file}.")),
                Ok(false) => return false,
                Err(e) => self.set_status(app, format!("Could not update {}: {e}", unit.display())),
            }
            return true;
        }
        if units.handler_has_code(unit, old) {
            self.set_status(
                app,
                format!("{old} is no longer used; its code stays in {file}."),
            );
            return false;
        }
        match units.remove_handler(unit, old) {
            Ok(true) => self.set_status(app, format!("Removed the empty {old} from {file}.")),
            Ok(false) => return false,
            Err(e) => self.set_status(app, format!("Could not update {}: {e}", unit.display())),
        }
        true
    }

    /// Sets the selected row of the properties (or events) grid back to the
    /// class default (an event to no handler).
    pub fn reset_property(&mut self, app: &mut App, events: bool) {
        let grid = if events { self.events } else { self.inspector };
        let Some(g) = grid else { return };
        let Some((path, def)) = app.get::<PropertyGrid>(g).and_then(|pg| {
            let p = pg.selected_row().map(|r| r.path.clone())?;
            pg.default_text(app, &p).map(|d| (p, d))
        }) else {
            self.set_status(app, "Select a property to reset.");
            return;
        };
        self.property_edited(app, &path, &def);
    }

    /// The selected row of the Properties grid when a binding can set it:
    /// the inspected component and the property.
    pub fn bindable_row(&mut self, app: &mut App) -> Option<(ComponentId, String)> {
        let target = self.inspected(app)?;
        let row = self
            .inspector
            .and_then(|g| app.get::<PropertyGrid>(g))
            .and_then(|pg| pg.selected_row().cloned())?;
        let ok = row.member.is_none()
            && !super::super::propgrid::is_category_row(&row)
            && row.path != "Name"
            && row.kind.is_some_and(super::super::bindings::bindable_kind);
        ok.then_some((target, row.path))
    }

    /// Enables the binding commands of the Properties grid's menu for the
    /// row it opens on.
    pub fn update_binding_menu(&mut self, app: &mut App) {
        let Some((bind, edit, remove)) = self.binding_menu else {
            return;
        };
        let row = self.bindable_row(app);
        let bound = row
            .as_ref()
            .is_some_and(|(t, p)| super::super::bindings::binding_for(app, *t, p).is_some());
        for (id, on) in [
            (bind, row.is_some() && !bound),
            (edit, bound),
            (remove, bound),
        ] {
            if let Some(mi) = app.get_mut::<MenuItem>(id) {
                mi.set_enabled(on);
            }
        }
    }

    /// Bind... (Edit Binding... on a bound row): the Bind dialog of the
    /// selected property of the Properties grid.
    pub fn bind_selected_row(&mut self, app: &mut App) {
        let Some((target, path)) = self.bindable_row(app) else {
            self.set_status(
                app,
                "Select a property to bind (a value, not an event or a group).",
            );
            return;
        };
        self.bind_property(app, target, &path);
    }

    /// The Bind dialog of `target.property`, once the IDE is back; OK
    /// binds it (one undo step).
    pub fn bind_property(&mut self, app: &mut App, target: ComponentId, property: &str) {
        let (Some(surface), Some(root)) = (self.surface, self.design_root) else {
            return;
        };
        let (me, property) = (self.me(), property.to_string());
        app.defer_until_back(me, move |app| {
            let r =
                super::super::bindings::run_bind_dialog(app, surface.id(), root, target, &property);
            app.with_taken_as::<Ide, _>(me, |app, ide| {
                ide.refresh(app);
                match r {
                    Some(Ok(b)) => {
                        let d = super::super::bindings::describe(app, b);
                        ide.set_status(app, format!("Bound: {d}."));
                    }
                    Some(Err(e)) => ide.set_status(app, e),
                    None => {}
                }
            });
        });
    }

    /// Remove Binding: the binding of the selected property goes (one undo
    /// step).
    pub fn remove_selected_binding(&mut self, app: &mut App) {
        let Some(b) = self
            .bindable_row(app)
            .and_then(|(t, p)| super::super::bindings::binding_for(app, t, &p))
        else {
            self.set_status(app, "The selected property is not bound.");
            return;
        };
        let d = super::super::bindings::describe(app, b);
        match self.with_surface(app, |app, s| s.remove_binding(app, b)) {
            Some(Ok(())) => self.set_status(app, format!("Removed the binding {d}.")),
            Some(Err(e)) => self.set_status(app, e),
            None => {}
        }
        self.refresh(app);
    }

    /// Revert to Inherited: the selected row of the properties or events
    /// grid (`Some(events)`), or every property of the selected component
    /// (`None`: the designer's menu), back to what the ancestor form has.
    pub fn revert_to_inherited(&mut self, app: &mut App, grid: Option<bool>) {
        let Some(target) = self.inspected(app) else {
            return;
        };
        let path = match grid {
            Some(events) => {
                let g = if events { self.events } else { self.inspector };
                let Some(p) = g
                    .and_then(|g| app.get::<PropertyGrid>(g))
                    .and_then(|pg| pg.selected_row().map(|r| r.path.clone()))
                else {
                    self.set_status(app, "Select a property to revert.");
                    return;
                };
                Some(p)
            }
            None => None,
        };
        let name = app
            .get_dyn(target)
            .map(|c| c.name().to_string())
            .unwrap_or_default();
        let what = path
            .as_ref()
            .map_or_else(|| name.clone(), |p| format!("{name}.{p}"));
        match self.with_surface(app, |app, s| {
            s.revert_to_inherited(app, target, path.as_deref())
        }) {
            Some(Ok(true)) => self.set_status(app, format!("{what} is inherited again.")),
            Some(Ok(false)) => {
                self.set_status(app, format!("{what} overrides nothing of the ancestor."))
            }
            Some(Err(e)) => self.set_status(app, e),
            None => {}
        }
        self.refresh(app);
    }

    /// The "..." button of a property: string lists, collections, colors.
    pub fn property_dialog(&mut self, app: &mut App, path: &str, kind: PropKind) {
        let Some(target) = self.inspected(app) else {
            return;
        };
        let current = app.get_dyn(target).and_then(|c| c.get_path(path));
        match kind {
            // FieldDefs, Params, SQL, Script, MasterFields.
            _ if super::super::data_editors::handles_property(app, target, path, kind) => {
                let (Some(surface), Some(root)) = (self.surface, self.design_root) else {
                    return;
                };
                if let Some(note) = super::super::data_editors::property_editor(
                    app,
                    surface.id(),
                    root,
                    target,
                    path,
                ) {
                    self.set_status(app, note);
                }
                self.call_feature(app, "qbe.open_pending_dataset", &[]);
            }
            PropKind::Strings
                if path.eq_ignore_ascii_case("Exposed")
                    && app.get::<ccl::frames::Frame>(target).is_some() =>
            {
                self.exposed_editor(app, target)
            }
            PropKind::Strings
                if path.eq_ignore_ascii_case("Items")
                    && super::super::items_editor::handles(app, target) =>
            {
                let Some(surface) = self.surface else { return };
                if let Err(e) = super::super::items_editor::edit_items(app, surface.id(), target) {
                    self.set_status(app, format!("Items: {e}"));
                }
            }
            PropKind::Strings => {
                let lines = current.and_then(|v| v.as_list()).unwrap_or_default();
                if let Some(new) =
                    edit_lines_dialog(app, &format!("String List Editor - {path}"), lines)
                {
                    self.property_edited(app, path, &new.join("\n"));
                }
            }
            PropKind::Collection
                if (path.eq_ignore_ascii_case("Fields")
                    && super::super::fields_editor::is_data_set(app, target))
                    || (path.eq_ignore_ascii_case("Columns")
                        && super::super::fields_editor::is_db_grid(app, target)) =>
            {
                let verb = if path.eq_ignore_ascii_case("Fields") {
                    super::super::Verb::FieldsEditor
                } else {
                    super::super::Verb::ColumnsEditor
                };
                self.run_verb(app, &verb);
            }
            PropKind::Collection => {
                // The collection editors with a live preview (editors2): the
                // Chart and TaskDialog editors for theirs.
                let (Some(surface), Some(root)) = (self.surface, self.design_root) else {
                    return;
                };
                let (me, verb) = (
                    self.me(),
                    super::super::editors2::collection_verb(app, target, path),
                );
                app.defer_until_back(me, move |app| {
                    let msg =
                        super::super::editors2::run_dialog(app, surface.id(), root, target, &verb);
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        if let Some(m) = msg {
                            ide.set_status(app, m);
                        }
                        ide.refresh(app);
                    });
                });
            }
            PropKind::Int => {
                // ImageIndex: a picture of the image list it picks from.
                let Some(il) = super::super::image_list_for(app, target) else {
                    self.set_status(app, format!("{path}: set Images first (of this component, or of its menu, tool bar or page control)."));
                    return;
                };
                let images: Vec<ccl::graphics::Image> = app
                    .get::<ccl::imglist::ImageList>(il)
                    .map(|l| {
                        (0..l.count() as i32)
                            .filter_map(|i| l.get(i).cloned())
                            .collect()
                    })
                    .unwrap_or_default();
                let now = current.and_then(|v| v.as_int()).unwrap_or(-1) as i32;
                let name = app
                    .get_dyn(target)
                    .map(|c| c.name().to_string())
                    .unwrap_or_default();
                let list = app
                    .get_dyn(il)
                    .map(|c| c.name().to_string())
                    .unwrap_or_default();
                if let Some(i) = super::super::picture::image_index_dialog(
                    app,
                    &format!("{name}.{path} - {list}"),
                    images,
                    now,
                ) {
                    self.property_edited(app, path, &i.to_string());
                }
            }
            PropKind::Str
                if path
                    .rsplit('.')
                    .next()
                    .is_some_and(|l| l.eq_ignore_ascii_case("Filter")) =>
            {
                self.filter_editor(app, target, path)
            }
            PropKind::Str
                if path.rsplit('.').next().is_some_and(|l| {
                    ["IconName", "NavIcon", "LeadingIcon"]
                        .iter()
                        .any(|n| l.eq_ignore_ascii_case(n))
                }) =>
            {
                let now = current
                    .and_then(|v| v.as_str().map(str::to_string))
                    .unwrap_or_default();
                let name = app
                    .get_dyn(target)
                    .map(|c| c.name().to_string())
                    .unwrap_or_default();
                if let Some(spec) = super::super::icon_picker::icon_picker_dialog(
                    app,
                    &format!("Icon Picker - {name}.{path}"),
                    &now,
                ) {
                    self.property_edited(app, path, &spec);
                }
            }
            PropKind::Str => self.file_name_editor(app, target, path),
            PropKind::Object => self.font_editor(app, target, path),
            PropKind::Picture => {
                let picture = match current {
                    Some(Value::Picture(p)) => p,
                    _ => None,
                };
                let name = app
                    .get_dyn(target)
                    .map(|c| c.name().to_string())
                    .unwrap_or_default();
                if let Some(new) = super::super::picture::picture_editor_dialog(
                    app,
                    &format!("Picture Editor - {name}.{path}"),
                    picture,
                ) {
                    let p = path.to_string();
                    match self.with_surface(app, |app, s| {
                        s.set_property_value(app, target, &p, Value::Picture(new))
                    }) {
                        Some(Err(e)) => self.set_status(app, format!("{path}: {e}")),
                        _ => self.set_status(app, format!("{path} edited.")),
                    }
                }
            }
            PropKind::Color => {
                let Some(d) = self.color_dialog else { return };
                if let Some(Value::Color(c)) = current
                    && let Some(cd) = app.get_mut::<ColorDialog>(d)
                {
                    cd.color = c;
                }
                if app
                    .with_taken_as::<ColorDialog, _>(d, |app, dlg| dlg.execute(app))
                    .unwrap_or(false)
                {
                    let c = app.get::<ColorDialog>(d).map_or(Color::BLACK, |d| d.color);
                    self.property_edited(app, path, &c.to_rfm());
                }
            }
            _ => {}
        }
        self.refresh(app);
    }

    /// Double click on an event row: name a handler after the component and
    /// the event, as Delphi does, in Rust's case (`button1_click`).
    pub fn create_event_handler(&mut self, app: &mut App, path: &str) {
        let Some(target) = self.inspected(app) else {
            return;
        };
        let current = app
            .get_dyn(target)
            .and_then(|c| c.get_path(path))
            .and_then(|v| v.as_method().flatten());
        let name = match current {
            Some(name) => name,
            None => {
                let comp = if Some(target) == self.design_root {
                    "Form".to_string()
                } else {
                    app.get_dyn(target)
                        .map(|c| c.name().to_string())
                        .unwrap_or_default()
                };
                let event = path.rsplit('.').next().unwrap_or(path);
                // A frame's handlers carry its name: they share the
                // program's handlers with the forms' (`search_box_edit1_change`).
                let frame = self
                    .design_root
                    .filter(|_| self.design_root_class(app) == "Frame")
                    .and_then(|r| app.get_dyn(r))
                    .map(|c| c.name().to_string())
                    .filter(|_| Some(target) != self.design_root)
                    .unwrap_or_default();
                // An inherited form's handlers carry its name too, so they
                // never clash with its ancestor's (`form2_button1_click`).
                let (frame, comp) = match self
                    .design_root
                    .filter(|r| super::super::inherit::is_inherited_form(*r))
                    .and_then(|r| app.get_dyn(r))
                {
                    Some(f) => (
                        f.name().to_string(),
                        if Some(target) == self.design_root {
                            String::new()
                        } else {
                            comp
                        },
                    ),
                    None => (frame, comp),
                };
                let units = self
                    .with_surface(app, |_, s| s.designer.file_name.clone())
                    .flatten()
                    .map_or(crate::lang::default_units(), |f| {
                        crate::lang::form_units_for(std::path::Path::new(&f))
                    });
                // After a frame's (or ancestor form's) name the component's starts a word: `Frame1Edit1Change`, not `Frame1edit1Change`
                // (components of a language that names them as values are lower case: `edit1`).
                let comp = if frame.is_empty() {
                    comp
                } else {
                    let mut c = comp.chars();
                    c.next()
                        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                        .unwrap_or_default()
                };
                let name = units.handler_name(&format!(
                    "{frame}{comp}{}",
                    event.strip_prefix("On").unwrap_or(event)
                ));
                self.property_edited(app, path, &name);
                name
            }
        };
        // The ancestor's handler: its code is in the ancestor's unit.
        if let Some(root) = self.design_root
            && super::super::inherit::handler_is_inherited(app, target, path, &name)
        {
            match super::super::inherit::ancestor_handler(root, &name) {
                Some((unit, line)) => {
                    self.open_file(app, &unit, Some(ccl::extra::TextPos { line, col: 0 }));
                    self.set_status(app, format!("{path} = {name}, the ancestor's handler. Name another handler for the event to override it here."));
                }
                None => self.set_status(
                    app,
                    format!("{path} = {name}, the ancestor's handler (in its unit)."),
                ),
            }
            return;
        }
        let class = app
            .get_dyn(target)
            .map(|c| c.class_name())
            .unwrap_or_default();
        let args = super::super::codegen::event_args_type_for(app, class, path);
        // Shared with components of another class: the sender stays general.
        let sender = self
            .form_handlers(app)
            .into_iter()
            .find(|h| h.0 == name)
            .map_or_else(
                || super::super::codegen::sender_type_for(app, class),
                |h| h.3,
            );
        self.open_code(app, Some((name, path.to_string(), args, sender)));
        // A Craw form: its "handler not defined" warnings are checked again now the stub exists.
        self.features_form_handlers_changed(app);
    }
}
