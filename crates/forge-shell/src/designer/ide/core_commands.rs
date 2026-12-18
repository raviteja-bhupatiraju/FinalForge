use super::*;

impl Ide {
    pub fn set_toggle(&mut self, app: &mut App, cmd: IdeCommand, on: bool) {
        for &(c, id) in &self.toggles {
            if c == cmd
                && let Some(b) = app.get_mut::<ToolButton>(id)
            {
                b.set_down(on);
            }
        }
        for &(c, id) in &self.menu_toggles {
            if c != cmd {
                continue;
            }
            if let Some(m) = app.get_mut::<MenuItem>(id) {
                m.set_checked(on);
            } else if app.exists(id) {
                // The item is out of the registry while its own click is handled: its mark is set
                // when it is back (else the item just clicked stays as it was).
                app.defer_until_back(id, move |app| {
                    if let Some(m) = app.get_mut::<MenuItem>(id) {
                        m.set_checked(on);
                    }
                });
            }
        }
        self.refresh_ribbon(app);
    }

    /// Runs a menu or tool bar command.
    pub fn execute(&mut self, app: &mut App, cmd: IdeCommand) {
        // Restricted Mode (workspace trust): building and running what the project defines.
        if let Some(what) = features::trust::restricted_builtin(cmd)
            && !self.require_workspace_trust(app, what)
        {
            return;
        }
        // A feature may run a built-in command its own way.
        if self.features_claim(app, cmd) {
            return;
        }
        if matches!(
            cmd,
            IdeCommand::Undo
                | IdeCommand::Redo
                | IdeCommand::Cut
                | IdeCommand::Copy
                | IdeCommand::Paste
                | IdeCommand::SelectAll
                | IdeCommand::Delete
        ) && self.editor_command(app, cmd)
        {
            return;
        }
        // In a diagram tab, the edit commands act on the diagram.
        if matches!(
            cmd,
            IdeCommand::Undo
                | IdeCommand::Redo
                | IdeCommand::SelectAll
                | IdeCommand::Delete
                | IdeCommand::Save
        ) && self.uml_edit_command(app, cmd)
        {
            return;
        }
        // In the Data Diagram, they act on its datasets.
        if matches!(
            cmd,
            IdeCommand::Undo | IdeCommand::Redo | IdeCommand::SelectAll | IdeCommand::Delete
        ) && self.erd_edit_command(app, cmd)
        {
            return;
        }
        // Undo and Redo in the Projects tree are of its file operations.
        if matches!(cmd, IdeCommand::Undo | IdeCommand::Redo)
            && self.explorer.is_some_and(|t| app.focused() == Some(t.id()))
        {
            if cmd == IdeCommand::Undo {
                self.project_undo(app)
            } else {
                self.project_redo(app)
            }
            return;
        }
        // Save in a code tab saves that file.
        if cmd == IdeCommand::Save
            && let Some(i) = self.active_doc(app)
        {
            self.save_doc(app, i);
            return;
        }
        // Save As in a code tab writes that file under another name (not the form).
        if cmd == IdeCommand::SaveAs
            && let Some(i) = self.active_doc(app)
        {
            self.save_doc_as(app, i);
            return;
        }
        // In a file of a language other than the project's, the language commands go to its own server.
        let active = self.active_doc(app).map(|i| self.docs[i].path.clone());
        if let Some((path, l)) = active.and_then(|p| self.other_session(&p).map(|l| (p, l))) {
            let language = matches!(
                cmd,
                IdeCommand::OpenCode
                    | IdeCommand::FindReferences
                    | IdeCommand::GotoImplementation
                    | IdeCommand::RenameSymbol
                    | IdeCommand::FormatDocument
                    | IdeCommand::QuickFix
                    | IdeCommand::GotoSymbol
            );
            if language {
                let mut handled = false;
                self.with_session(app, l, &path, |ide, app| {
                    handled = cmd != IdeCommand::OpenCode || ide.lsp_definition_at_caret(app);
                    if cmd != IdeCommand::OpenCode {
                        ide.execute(app, cmd);
                    }
                });
                if handled {
                    return;
                }
            }
        }
        if cmd == IdeCommand::OpenCode && self.lsp_definition_at_caret(app) {
            return;
        }
        // After Close Project there is no form to save, view or change.
        let form_command = matches!(
            cmd,
            IdeCommand::Save
                | IdeCommand::SaveAs
                | IdeCommand::Revert
                | IdeCommand::Run
                | IdeCommand::ToggleView
                | IdeCommand::OpenCode
                | IdeCommand::OpenFormText
                | IdeCommand::TabOrder
                | IdeCommand::UseDataModule
                | IdeCommand::ViewBindings
                | IdeCommand::ViewBindingsDesigner
                | IdeCommand::ViewDataDiagram
                | IdeCommand::BindVisually
                | IdeCommand::RemoveFromProject
                | IdeCommand::BuildInstaller
                | IdeCommand::UseGtk
                | IdeCommand::OpenProjectInVsCode
        );
        if self.form_closed && form_command && self.active_doc(app).is_none() {
            self.set_status(
                app,
                "No form is open: File > New Items, New Form or Open Project.",
            );
            return;
        }
        match cmd {
            IdeCommand::New => self.new_unit(app, super::super::wizards::Wizard::Form),
            IdeCommand::NewDataModule => {
                self.new_unit(app, super::super::wizards::Wizard::DataModule)
            }
            IdeCommand::NewDatabaseDataModule => self.new_database_data_module(app),
            IdeCommand::UseDataModule => self.use_data_module(app),
            IdeCommand::ConnectToDatabase => self.connect_to_database(app),
            IdeCommand::RefreshFromDatabase => self.refresh_from_database(app),
            IdeCommand::NewFrame => self.new_unit(app, super::super::wizards::Wizard::Frame),
            IdeCommand::NewItems => self.new_items(app),
            IdeCommand::NewProjectItems => self.new_items_on(app, true),
            IdeCommand::ViewForms => self.view_forms(app),
            IdeCommand::UseGtk => self.toggle_gtk(app),
            IdeCommand::FetchGtkRuntime => self.fetch_gtk_runtime(app),
            IdeCommand::RemoveFromProject => self.remove_from_project(app),
            IdeCommand::BuildInstaller => self.build_installer(app),
            // A form opens in the designer, anything else in a code tab.
            IdeCommand::Open => {
                let d = self.open_dialog.unwrap();
                if app
                    .with_taken_as::<OpenDialog, _>(d, |app, dlg| dlg.execute(app))
                    .unwrap_or(false)
                {
                    let path = app.get::<OpenDialog>(d).unwrap().file_name().to_string();
                    self.open_file(app, std::path::Path::new(&path), None);
                }
            }
            // A form in the scratch project is saved where you choose.
            IdeCommand::Save if self.in_scratch_project(app) => {
                self.save_scratch_project(app);
            }
            IdeCommand::Save => {
                let current = self
                    .with_surface(app, |_, s| s.designer.file_name.clone())
                    .flatten();
                match current {
                    Some(p) => {
                        self.save(app, &p);
                    }
                    None => self.execute(app, IdeCommand::SaveAs),
                }
            }
            IdeCommand::SaveAs => {
                let d = self.save_dialog.unwrap();
                if app
                    .with_taken_as::<SaveDialog, _>(d, |app, dlg| dlg.execute(app))
                    .unwrap_or(false)
                {
                    let path = app.get::<SaveDialog>(d).unwrap().file_name().to_string();
                    let old = self
                        .with_surface(app, |_, s| s.designer.file_name.clone())
                        .flatten();
                    if self.save(app, &path)
                        && let Some(old) = old
                    {
                        self.carry_code(
                            app,
                            std::path::Path::new(&old),
                            std::path::Path::new(&path),
                        );
                    }
                }
            }
            IdeCommand::SaveAll => self.save_all(app),
            IdeCommand::ToggleMessages => {
                let on = self
                    .messages_pane
                    .and_then(|p| app.control(p.id()))
                    .is_some_and(|c| c.ctl().visible());
                self.set_messages_visible(app, !on);
                self.save_layout(app);
            }
            IdeCommand::ResetLayout => self.reset_layout(app),
            IdeCommand::Exit => {
                if self.confirm_discard(app) && self.confirm_close_docs(app) {
                    self.shutdown(app);
                    app.terminate();
                }
            }
            IdeCommand::Undo => {
                self.with_surface(app, |app, s| s.undo(app));
            }
            IdeCommand::Redo => {
                self.with_surface(app, |app, s| s.redo(app));
            }
            IdeCommand::Copy | IdeCommand::Cut => {
                let text = self
                    .with_surface(app, |app, s| s.copy_selection(app))
                    .flatten();
                match text {
                    Some(t) => {
                        // On the system clipboard as .rfm text, as Delphi
                        // puts DFM text there: it pastes into another IDE
                        // or a text editor.
                        app.set_clipboard_text(&t);
                        self.clipboard = Some(t);
                        if cmd == IdeCommand::Cut {
                            self.with_surface(app, |app, s| s.delete_selection(app));
                            self.set_status(app, "Cut to the clipboard.");
                        } else {
                            self.set_status(app, "Copied to the clipboard.");
                        }
                    }
                    None => self.set_status(app, "Select the components to copy."),
                }
            }
            IdeCommand::Paste => match Some(app.clipboard_text())
                .filter(|t| t.trim_start().starts_with("object "))
                .or_else(|| self.clipboard.clone())
            {
                Some(t) => match self.with_surface(app, |app, s| s.paste(app, &t)) {
                    Some(Ok(ids)) => {
                        self.set_status(app, format!("Pasted {} component(s).", ids.len()))
                    }
                    Some(Err(e)) => self.set_status(app, format!("Paste failed: {e}")),
                    None => {}
                },
                None => self.set_status(app, "The clipboard is empty."),
            },
            IdeCommand::Delete => {
                let refused = self.with_surface(app, |app, s| {
                    s.delete_selection(app);
                    s.designer.last_error.clone()
                });
                // An inherited form keeps its ancestor's components.
                if let Some(e) = refused.flatten() {
                    self.set_status(app, e.clone());
                    app.message_dlg(
                        "Final Forge",
                        &e,
                        MsgDlgType::Information,
                        MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
                    );
                }
            }
            IdeCommand::SelectAll => {
                self.with_surface(app, |app, s| s.select_all(app));
            }
            IdeCommand::BringToFront => {
                self.with_surface(app, |app, s| s.bring_to_front(app));
            }
            IdeCommand::SendToBack => {
                self.with_surface(app, |app, s| s.send_to_back(app));
            }
            IdeCommand::AlignLefts => {
                self.with_surface(app, |app, s| s.align(app, AlignCommand::Lefts));
            }
            IdeCommand::AlignTops => {
                self.with_surface(app, |app, s| s.align(app, AlignCommand::Tops));
            }
            IdeCommand::AlignRights => {
                self.with_surface(app, |app, s| s.align(app, AlignCommand::Rights));
            }
            IdeCommand::AlignBottoms => {
                self.with_surface(app, |app, s| s.align(app, AlignCommand::Bottoms));
            }
            IdeCommand::SameWidth => {
                self.with_surface(app, |app, s| s.align(app, AlignCommand::SameWidth));
            }
            IdeCommand::SameHeight => {
                self.with_surface(app, |app, s| s.align(app, AlignCommand::SameHeight));
            }
            IdeCommand::AlignHCenters
            | IdeCommand::AlignVCenters
            | IdeCommand::CenterHorizontally
            | IdeCommand::CenterVertically
            | IdeCommand::SpaceEquallyHorizontally
            | IdeCommand::SpaceEquallyVertically
            | IdeCommand::ShrinkWidth
            | IdeCommand::GrowWidth
            | IdeCommand::ShrinkHeight
            | IdeCommand::GrowHeight => {
                let a = match cmd {
                    IdeCommand::AlignHCenters => AlignCommand::HorizontalCenters,
                    IdeCommand::AlignVCenters => AlignCommand::VerticalCenters,
                    IdeCommand::CenterHorizontally => AlignCommand::CenterHorizontallyInWindow,
                    IdeCommand::CenterVertically => AlignCommand::CenterVerticallyInWindow,
                    IdeCommand::SpaceEquallyHorizontally => AlignCommand::SpaceEquallyHorizontally,
                    IdeCommand::SpaceEquallyVertically => AlignCommand::SpaceEquallyVertically,
                    IdeCommand::ShrinkWidth => AlignCommand::ShrinkWidthToSmallest,
                    IdeCommand::GrowWidth => AlignCommand::GrowWidthToLargest,
                    IdeCommand::ShrinkHeight => AlignCommand::ShrinkHeightToSmallest,
                    _ => AlignCommand::GrowHeightToLargest,
                };
                self.with_surface(app, |app, s| s.align(app, a));
            }
            IdeCommand::TabOrder => self.tab_order_dialog(app),
            IdeCommand::ViewBindings => self.bindings_overview(app),
            IdeCommand::ViewBindingsDesigner => self.open_bindings_designer(app),
            IdeCommand::ViewDataDiagram => self.open_data_diagram(app),
            IdeCommand::BindVisually => self.bind_visually(app),
            IdeCommand::ToggleLiveData => self.toggle_live_data(app),
            IdeCommand::Size | IdeCommand::Scale => {
                let Some(s) = self.surface else { return };
                if cmd == IdeCommand::Size {
                    super::super::size_dialogs::run_size(app, s.id())
                } else {
                    super::super::size_dialogs::run_scale(app, s.id())
                }
            }
            IdeCommand::ToggleGrid
            | IdeCommand::ToggleSnap
            | IdeCommand::ToggleGuides
            | IdeCommand::ToggleAnchors => {
                let root = self.design_root;
                let on = self
                    .with_surface(app, |app, s| {
                        let d = &mut s.designer;
                        let flag = match cmd {
                            IdeCommand::ToggleGrid => &mut d.show_grid,
                            IdeCommand::ToggleSnap => &mut d.snap_to_grid,
                            IdeCommand::ToggleGuides => &mut d.use_guides,
                            _ => &mut d.show_anchors,
                        };
                        *flag = !*flag;
                        let on = *flag;
                        s.ctl.invalidate();
                        if let Some(r) = root.and_then(|r| app.control_mut(r)) {
                            r.ctl_mut().invalidate();
                        }
                        on
                    })
                    .unwrap_or(false);
                self.set_toggle(app, cmd, on);
                // Remembered for the next forms (Tools > Options > Form Designer).
                let d = &mut self.settings.designer;
                match cmd {
                    IdeCommand::ToggleGrid => d.show_grid = on,
                    IdeCommand::ToggleSnap => d.snap_to_grid = on,
                    IdeCommand::ToggleGuides => d.guides = on,
                    _ => d.anchors = on,
                }
                self.save_settings(app);
            }
            IdeCommand::ToggleView => {
                let (dg, rg) = (
                    self.design_group(app).unwrap(),
                    self.rfm_group(app).unwrap(),
                );
                let to_rfm = app.get::<PageControl>(dg).and_then(|p| p.active_page())
                    == self.design_page.map(|p| p.id());
                let (pages, target) = if to_rfm {
                    (rg, self.rfm_page)
                } else {
                    (dg, self.design_page)
                };
                let target = target.map(|p| p.id());
                app.with_taken_as::<PageControl, _>(pages, |app, pc| {
                    pc.select_page(app, target);
                });
                self.activate_group_of(pages);
                self.editor_page_changed(app);
            }
            // F12 in a code tab (on no symbol) goes back to the form.
            IdeCommand::OpenCode if self.active_doc(app).is_some() => self.show_design_page(app),
            IdeCommand::OpenCode => self.open_code(app, None),
            IdeCommand::NewProject => self.new_project(app),
            IdeCommand::OpenProject => self.open_project(app),
            IdeCommand::OpenProjectInVsCode => self.open_project_in_vscode(app),
            IdeCommand::RunApp => self.run_app(app),
            IdeCommand::Compile => self.start_build(app, false),
            IdeCommand::OpenFolder => self.open_folder(app),
            IdeCommand::CloseAll => {
                self.close_all_editors(app);
            }
            IdeCommand::Revert => self.revert(app),
            IdeCommand::InstallPackage => self.install_package_dialog(app),
            IdeCommand::UninstallPackage => self.uninstall_package_dialog(app),
            IdeCommand::RebuildPackages => self.rebuild_packages(app),
            IdeCommand::ResetPackages => self.reset_packages(app),
            IdeCommand::CloseProject => self.close_project(app),
            IdeCommand::Options => self.options(app),
            IdeCommand::ExplainBorrowError => self.explain_borrow_error_at_caret(app),
            IdeCommand::ToggleBorrowExplainer => {
                self.settings.no_borrow_explainer = !self.settings.no_borrow_explainer;
                self.save_settings(app);
                self.borrow_viz_changed(app);
                let text = if self.borrow_explainer_on() {
                    "Borrow error explainer is on."
                } else {
                    "Borrow error explainer is off."
                };
                self.set_status(app, text);
            }
            IdeCommand::ToggleRibbon => self.toggle_ribbon(app),
            IdeCommand::ToggleOwnershipView => {
                self.settings.ownership_view = !self.settings.ownership_view;
                self.save_settings(app);
                self.borrow_viz_changed(app);
                let text = if self.ownership_view_on() {
                    "Ownership view is on (approximate: from the syntax and rust-analyzer's types, not the borrow checker)."
                } else {
                    "Ownership view is off."
                };
                self.set_status(app, text);
            }
            IdeCommand::ToggleInlayHints => {
                self.settings.no_inlay_hints = !self.settings.no_inlay_hints;
                self.save_settings(app);
                self.show_inlay_hints(app);
                let on = !self.settings.no_inlay_hints;
                self.set_status(
                    app,
                    if on {
                        "Inlay type hints are shown."
                    } else {
                        "Inlay type hints are hidden."
                    },
                );
            }
            IdeCommand::RunParameters => self.run_parameters(app),
            IdeCommand::BuildConfigurations => self.build_configurations(app),
            IdeCommand::ToggleInspector => self.toggle_inspector(app),
            IdeCommand::FocusEditor
            | IdeCommand::FocusProjects
            | IdeCommand::FocusStructure
            | IdeCommand::FocusPalette
            | IdeCommand::FocusMessages
            | IdeCommand::FocusOutput => self.focus_pane(app, cmd),
            IdeCommand::NextPane => self.cycle_panes(app, true),
            IdeCommand::PreviousPane => self.cycle_panes(app, false),
            IdeCommand::LockControls => {
                self.controls_locked = !self.controls_locked;
                let on = self.controls_locked;
                self.with_surface(app, |_, s| s.designer.locked = on);
                self.set_toggle(app, cmd, on);
                self.set_status(
                    app,
                    if on {
                        "Controls are locked: they are not moved or resized."
                    } else {
                        "Controls are unlocked."
                    },
                );
            }
            IdeCommand::CloseTab => match self.active_doc(app) {
                Some(i) => {
                    self.close_doc(app, i, true);
                }
                None => {
                    // A diagram, a diff tab, the start page: their owner closes it.
                    let page = self.active_group(app).and_then(|p| app[p].active_page());
                    let designer = page.is_some()
                        && (page == self.design_page.map(|p| p.id())
                            || page == self.rfm_page.map(|p| p.id()));
                    let closed = match page {
                        Some(p) if !designer => {
                            self.uml_close_page(app, p)
                                || self.bindings_close_page(app, p)
                                || self.data_diagram_close_page(app, p)
                                || self.features_close_page(app, p)
                        }
                        _ => false,
                    };
                    if !closed {
                        self.set_status(
                            app,
                            "The designer's pages stay open; Ctrl+F4 closes code tabs.",
                        );
                    }
                }
            },
            IdeCommand::NextTab => self.cycle_tabs(app, true),
            IdeCommand::PreviousTab => self.cycle_tabs(app, false),
            IdeCommand::QuickOpen => self.quick_open(app),
            IdeCommand::FindInFiles => self.find_in_files(app),
            IdeCommand::GotoLine => self.goto_line(app),
            IdeCommand::NavigateBack => self.navigate(app, true),
            IdeCommand::NavigateForward => self.navigate(app, false),
            IdeCommand::CommandPalette => self.show_command_palette(app),
            IdeCommand::OpenInVsCode => self.open_file_in_vscode(app),
            IdeCommand::FindReferences => self.find_references(app),
            IdeCommand::GotoImplementation => self.goto_implementation(app),
            IdeCommand::RenameSymbol => self.rename_symbol(app),
            IdeCommand::FormatDocument => self.format_document(app),
            IdeCommand::QuickFix => self.quick_fix(app),
            IdeCommand::GotoSymbol => self.goto_symbol(app),
            IdeCommand::WorkspaceSymbol => self.workspace_symbol(app),
            IdeCommand::RestartLanguageServer => self.restart_server(app),
            IdeCommand::ToggleAnalyzer => self.toggle_analyzer(app),
            IdeCommand::AnalyzerStartMode => self.analyzer_start_mode_dialog(app),
            IdeCommand::About => self.show_about(app),
            IdeCommand::Reopen => self.reopen_pick(app),
            IdeCommand::ToggleRelease => self.toggle_release(app),
            IdeCommand::Find => self.open_find_bar(app, false),
            IdeCommand::Replace => self.open_find_bar(app, true),
            IdeCommand::FindNext => self.find_step(app, true),
            IdeCommand::FindPrevious => self.find_step(app, false),
            IdeCommand::Ext(ExtCommand(id)) => self.run_feature_command(app, id),
            IdeCommand::ProgramReset => self.program_reset(app),
            IdeCommand::OpenFormText => self.open_form_text_in_vscode(app),
            IdeCommand::Run => {
                self.apply_rfm_text(app);
                let shown = self.with_surface(app, |app, s| s.preview(app)).flatten();
                match shown {
                    Some(id) => {
                        self.set_status(app, format!("Running preview {}.", app.debug_name(id)))
                    }
                    None => self.set_status(app, "Preview failed."),
                }
            }
        }
        self.refresh(app);
    }

    /// CCL's command palette over the menu commands (made on first use).
    pub fn show_command_palette(&mut self, app: &mut App) {
        let me = self.me();
        let id = match self.command_palette.filter(|p| app.exists(*p)) {
            Some(p) => p,
            None => {
                let p = app.create::<ccl::cmdpalette::CommandPalette>(Some(me));
                let cp = &mut app[p];
                cp.set_include_actions(false);
                cp.set_include_menu(false);
                cp.set_short_cut(ShortCut::none());
                cp.set_placeholder("Type a command");
                cp.on_execute.set(move |app, sender, a| {
                    let i = a.index as usize;
                    app.defer_until_back(sender.base().id(), move |app| {
                        app.with_taken_as::<Ide, _>(me, |app, ide| {
                            if let Some(cmd) = ide.palette_commands.get(i).map(|(_, c)| *c) {
                                ide.execute(app, cmd);
                            }
                        });
                    });
                });
                self.command_palette = Some(p.id());
                p.id()
            }
        };
        let commands = self.palette_commands.clone();
        app.with_taken_as::<ccl::cmdpalette::CommandPalette, _>(id, |app, cp| {
            cp.items_mut().clear();
            for (i, (name, _)) in commands.iter().enumerate() {
                // "View: Command Palette  (Shift+Ctrl+P)"
                let (caption, key) = name
                    .rsplit_once("  (")
                    .map_or((name.as_str(), ""), |(c, k)| (c, k.trim_end_matches(')')));
                let at = cp.add_item(caption, "", i as i64);
                if let Some(it) = cp.items_mut().get_mut(at) {
                    it.short_cut_text = key.to_string();
                }
            }
            cp.show(app);
        });
    }

    pub fn choose_class(&mut self, app: &mut App, class: Option<String>) {
        let msg = match &class {
            Some(c) => format!(
                "Click on the form to place a {c} (double-click the palette to add it at once)."
            ),
            None => "Ready.".to_string(),
        };
        if let Some(s) = self.surface.and_then(|s| app.get_mut::<DesignSurface>(s)) {
            s.designer.pending_class = class;
        }
        self.set_status(app, msg);
        app.sync();
    }

    /// Adds `class` without a click on the form: into the selected
    /// container, at the next free cascade position.
    pub fn add_at_default(&mut self, app: &mut App, class: &str) {
        if self.form_closed {
            self.set_status(app, "No form is open: File > New Form makes one.");
            return;
        }
        let Some(root) = self.design_root else { return };
        let sel = self
            .with_surface(app, |_, s| s.designer.selected())
            .flatten()
            .unwrap_or(root);
        let container = if sel != root && app.control(sel).is_some_and(|c| c.accepts_children()) {
            sel
        } else {
            root
        };
        let base = super::super::client_in_root(app, root, container).top_left();
        let n = app.registry.owned_by(root).len() as i32 % 10;
        let p = Point::new(base.x + 16 + n * 8, base.y + 16 + n * 8);
        let r = self.with_surface(app, |app, s| {
            (
                s.add_component(app, class, p),
                s.designer.last_error.clone(),
            )
        });
        match r {
            Some((Some(id), _)) => self.set_status(app, format!("Created {}.", app.debug_name(id))),
            Some((None, Some(e))) => self.set_status(app, e),
            _ => self.set_status(app, format!("Could not create {class}.")),
        }
        self.clear_palette(app);
        self.focus_designer(app);
        // (The designer's own selection hook runs inside this call, where the IDE is out: refresh here.)
        self.refresh(app);
    }

    /// A class dragged from the palette is at `pos` (the IDE's client
    /// coordinates), or the drag ended: the designer outlines where it
    /// would land.
    pub fn drag_over(&mut self, app: &mut App, class: &str, pos: Option<Point>) {
        let Some(root) = self.design_root else { return };
        let target = pos.and_then(|pos| {
            let origin = app.client_to_form(root, Point::new(0, 0));
            let (w, h) = app
                .control(root)
                .map_or((0, 0), |c| (c.ctl().width(), c.ctl().height()));
            let p = Point::new(pos.x - origin.x, pos.y - origin.y);
            (p.x >= 0 && p.y >= 0 && p.x < w && p.y < h).then_some(p)
        });
        self.with_surface(app, |app, s| {
            s.set_drop_preview(app, target.map(|p| (class, p)))
        });
    }

    /// A class dragged from the palette was dropped at `pos` (IDE form
    /// coordinates).
    pub fn drop_class(&mut self, app: &mut App, class: &str, pos: Point) {
        let Some(root) = self.design_root else { return };
        self.with_surface(app, |app, s| s.set_drop_preview(app, None));
        let origin = app.client_to_form(root, Point::new(0, 0));
        let (w, h) = app
            .control(root)
            .map_or((0, 0), |c| (c.ctl().width(), c.ctl().height()));
        let p = Point::new(pos.x - origin.x, pos.y - origin.y);
        if p.x < 0 || p.y < 0 || p.x >= w || p.y >= h {
            self.set_status(app, "Drop the component on the form.");
            self.clear_palette(app);
            return;
        }
        // Where the drop preview's guides showed it.
        let r = self.with_surface(app, |app, s| {
            (
                s.add_component_guided(app, class, p),
                s.designer.last_error.clone(),
            )
        });
        match r {
            Some((Some(id), _)) => self.set_status(app, format!("Created {}.", app.debug_name(id))),
            Some((None, Some(e))) => self.set_status(app, e),
            _ => {}
        }
        self.clear_palette(app);
        self.focus_designer(app);
        // (The designer's own selection hook runs inside this call, where the IDE is out: refresh here.)
        self.refresh(app);
    }

    /// The tool palette's Expand All / Collapse All buttons.
    pub fn expand_palette(&mut self, app: &mut App, open: bool) {
        let Some(p) = self.palette else { return };
        app.with_taken_as::<ComponentPalette, _>(p, |app, pal| {
            pal.set_all_expanded(app.metrics(), open)
        });
    }
}
