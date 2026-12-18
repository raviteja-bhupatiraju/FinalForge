use super::*;

/// The height of the status row: the bar and the build and run configuration boxes at its right
/// (a native combo box is taller than the old 23 px and was cut at the window edge).
pub const STATUS_ROW: i32 = 26;

impl Ide {
    pub fn build_ui(&mut self, app: &mut App) {
        let me = self.form.ctl.base.id();
        self.form.set_caption("Final Forge - Form1");
        self.form.ctl.set_size(1200, 760);
        // Centered until a saved place is read (settings.rs, `window.place`).
        self.form.set_position(Position::ScreenCenter);
        self.form.set_key_preview(false);
        // Files and folders dragged from the desktop open (`drop_ui.rs`).
        self.form.set_allow_drop_files(true);
        self.palette_classes = palette_classes();

        // ---- menu -------------------------------------------------------
        // The built-in commands, then the features' (features.rs): the
        // planner orders the menus and groups and puts the separators.
        self.install_features();
        crate::startup::phase("install_features");
        let menu = app.create::<MainMenu>(Some(me));
        let items: Vec<(&str, &str, &str, IdeCommand)> = vec![
            (
                "&File",
                "New &Items...",
                "Shift+Ctrl+N",
                IdeCommand::NewItems,
            ),
            ("&File", "&New Form", "Ctrl+N", IdeCommand::New),
            ("&File", "New &Data Module", "", IdeCommand::NewDataModule),
            (
                "&File",
                "New Data&base Data Module...",
                "",
                IdeCommand::NewDatabaseDataModule,
            ),
            (
                "&File",
                "&Use Data Module...",
                "Alt+F11",
                IdeCommand::UseDataModule,
            ),
            (
                "&File",
                "New Fra&me (User Component)",
                "",
                IdeCommand::NewFrame,
            ),
            ("&File", "-", "", IdeCommand::New),
            (
                "&File",
                "Open Pro&ject...",
                "Ctrl+F11",
                IdeCommand::OpenProject,
            ),
            ("&File", "&Reopen", "", IdeCommand::Reopen),
            ("&File", "&Open File...", "Ctrl+O", IdeCommand::Open),
            ("&File", "Open &Folder...", "", IdeCommand::OpenFolder),
            ("&File", "Close &Project", "", IdeCommand::CloseProject),
            // Several folders in one window (workspaces.markdown).
            (
                "&File/Wor&kspace",
                "&Add Folder to Workspace...",
                "",
                IdeCommand::Ext(ExtCommand(features::roots_cmds::ADD)),
            ),
            (
                "&File/Wor&kspace",
                "&Remove Folder from Workspace...",
                "",
                IdeCommand::Ext(ExtCommand(features::roots_cmds::REMOVE)),
            ),
            ("&File/Wor&kspace", "-", "", IdeCommand::New),
            (
                "&File/Wor&kspace",
                "&New Project in Workspace...",
                "",
                IdeCommand::Ext(ExtCommand(features::roots_cmds::NEW_PROJECT)),
            ),
            (
                "&File/Wor&kspace",
                "&Open Workspace...",
                "",
                IdeCommand::Ext(ExtCommand(features::roots_cmds::OPEN)),
            ),
            (
                "&File/Wor&kspace",
                "&Save Workspace As...",
                "",
                IdeCommand::Ext(ExtCommand(features::roots_cmds::SAVE_AS)),
            ),
            (
                "&File/Wor&kspace",
                "&Close Workspace",
                "",
                IdeCommand::Ext(ExtCommand(features::roots_cmds::CLOSE)),
            ),
            (
                "&File/Data&base",
                "Database &Explorer",
                "",
                IdeCommand::Ext(ExtCommand("DbExplorer.Show")),
            ),
            (
                "&File/Data&base",
                "&New Connection...",
                "",
                IdeCommand::Ext(ExtCommand("DbExplorer.NewConnection")),
            ),
            (
                "&File/Data&base",
                "Use &Demo Database (Harbor Foods)",
                "",
                IdeCommand::Ext(ExtCommand("DemoDb.AddHarborFoods")),
            ),
            ("&File/Data&base", "-", "", IdeCommand::New),
            (
                "&File/Data&base",
                "&Connect to Database...",
                "",
                IdeCommand::ConnectToDatabase,
            ),
            (
                "&File/Data&base",
                "&Refresh from Database",
                "",
                IdeCommand::RefreshFromDatabase,
            ),
            (
                "&File/Data&base",
                "&Live Data in the Designer",
                "",
                IdeCommand::ToggleLiveData,
            ),
            ("&File", "-", "", IdeCommand::New),
            // VS Code beside the IDE (vscode_ui.rs).
            (
                "&File/VS Cod&e",
                "Open &Project in VS Code",
                "Shift+Ctrl+Alt+V",
                IdeCommand::OpenProjectInVsCode,
            ),
            (
                "&File/VS Cod&e",
                "Open &File in VS Code",
                "Shift+Alt+V",
                IdeCommand::OpenInVsCode,
            ),
            (
                "&File/VS Cod&e",
                "Open Form &Text in VS Code",
                "",
                IdeCommand::OpenFormText,
            ),
            ("&File", "-", "", IdeCommand::New),
            ("&File", "&Save", "Ctrl+S", IdeCommand::Save),
            ("&File", "Save &As...", "", IdeCommand::SaveAs),
            ("&File", "Sa&ve All", "Shift+Ctrl+S", IdeCommand::SaveAll),
            ("&File", "&Close Tab", "Ctrl+F4", IdeCommand::CloseTab),
            ("&File", "Close A&ll", "", IdeCommand::CloseAll),
            ("&File", "Revert Chan&ges", "", IdeCommand::Revert),
            ("&File", "-", "", IdeCommand::New),
            ("&File", "E&xit", "", IdeCommand::Exit),
            ("&Edit", "&Undo", "Ctrl+Z", IdeCommand::Undo),
            ("&Edit", "&Redo", "Ctrl+Y", IdeCommand::Redo),
            ("&Edit", "Cu&t", "Ctrl+X", IdeCommand::Cut),
            ("&Edit", "&Copy", "Ctrl+C", IdeCommand::Copy),
            ("&Edit", "&Paste", "Ctrl+V", IdeCommand::Paste),
            ("&Edit", "&Delete", "", IdeCommand::Delete),
            ("&Edit", "Select &All", "Ctrl+A", IdeCommand::SelectAll),
            ("&Edit", "Re&name Symbol...", "F2", IdeCommand::RenameSymbol),
            (
                "&Edit",
                "F&ormat Document",
                "Shift+Alt+F",
                IdeCommand::FormatDocument,
            ),
            ("&Edit", "&Quick Fix...", "Ctrl+.", IdeCommand::QuickFix),
            ("&Edit", "Bring to &Front", "", IdeCommand::BringToFront),
            ("&Edit", "Send to &Back", "", IdeCommand::SendToBack),
            ("&Edit/Ali&gn", "Align &Lefts", "", IdeCommand::AlignLefts),
            ("&Edit/Ali&gn", "Align &Tops", "", IdeCommand::AlignTops),
            ("&Edit/Ali&gn", "Align &Rights", "", IdeCommand::AlignRights),
            (
                "&Edit/Ali&gn",
                "Align &Bottoms",
                "",
                IdeCommand::AlignBottoms,
            ),
            (
                "&Edit/Ali&gn",
                "Align Horizontal &Centers",
                "",
                IdeCommand::AlignHCenters,
            ),
            (
                "&Edit/Ali&gn",
                "Align &Vertical Centers",
                "",
                IdeCommand::AlignVCenters,
            ),
            (
                "&Edit/Ali&gn",
                "Center &Horizontally in Window",
                "",
                IdeCommand::CenterHorizontally,
            ),
            (
                "&Edit/Ali&gn",
                "Center Verticall&y in Window",
                "",
                IdeCommand::CenterVertically,
            ),
            (
                "&Edit/Ali&gn",
                "Space Equally Hori&zontally",
                "",
                IdeCommand::SpaceEquallyHorizontally,
            ),
            (
                "&Edit/Ali&gn",
                "Space Equally V&ertically",
                "",
                IdeCommand::SpaceEquallyVertically,
            ),
            ("&Edit/Si&ze", "Same &Width", "", IdeCommand::SameWidth),
            ("&Edit/Si&ze", "Same &Height", "", IdeCommand::SameHeight),
            (
                "&Edit/Si&ze",
                "&Shrink Width to Smallest",
                "",
                IdeCommand::ShrinkWidth,
            ),
            (
                "&Edit/Si&ze",
                "&Grow Width to Largest",
                "",
                IdeCommand::GrowWidth,
            ),
            (
                "&Edit/Si&ze",
                "Shrin&k Height to Smallest",
                "",
                IdeCommand::ShrinkHeight,
            ),
            (
                "&Edit/Si&ze",
                "Gr&ow Height to Largest",
                "",
                IdeCommand::GrowHeight,
            ),
            ("&Edit/Si&ze", "Si&ze...", "", IdeCommand::Size),
            ("&Edit/Si&ze", "S&cale...", "", IdeCommand::Scale),
            ("&Edit", "Tab Ord&er...", "", IdeCommand::TabOrder),
            ("&Edit", "Loc&k Controls", "", IdeCommand::LockControls),
            // Delphi's keys: F12 toggles form/unit, Alt+F12 views the form as text.
            (
                "&View",
                "&Object Inspector",
                "F11",
                IdeCommand::ToggleInspector,
            ),
            ("&View", "Toggle Form/&Unit", "F12", IdeCommand::OpenCode),
            (
                "&View",
                "View Form as &Text",
                "Alt+F12",
                IdeCommand::ToggleView,
            ),
            (
                "&View",
                "Command &Palette...",
                "Shift+Ctrl+P",
                IdeCommand::CommandPalette,
            ),
            ("&View", "&Next Tab", "Ctrl+Tab", IdeCommand::NextTab),
            (
                "&View",
                "Pre&vious Tab",
                "Shift+Ctrl+Tab",
                IdeCommand::PreviousTab,
            ),
            (
                "&View/Form &Designer",
                "Show &Grid",
                "",
                IdeCommand::ToggleGrid,
            ),
            (
                "&View/Form &Designer",
                "&Snap to Grid",
                "",
                IdeCommand::ToggleSnap,
            ),
            (
                "&View/Form &Designer",
                "Alignment Gui&des",
                "",
                IdeCommand::ToggleGuides,
            ),
            (
                "&View/Form &Designer",
                "Show &Anchors",
                "",
                IdeCommand::ToggleAnchors,
            ),
            ("&View", "&Bottom Pane", "", IdeCommand::ToggleMessages),
            ("&View/&Appearance", "&Ribbon", "", IdeCommand::ToggleRibbon),
            ("&View", "Reset Window &Layout", "", IdeCommand::ResetLayout),
            (
                "&View/Form &Designer",
                "Bindings &Manager...",
                "",
                IdeCommand::ViewBindings,
            ),
            (
                "&View/Form &Designer",
                "Bindings Designe&r",
                "Shift+Alt+B",
                IdeCommand::ViewBindingsDesigner,
            ),
            (
                "&View/Form &Designer",
                "Da&ta Diagram",
                "Shift+Alt+E",
                IdeCommand::ViewDataDiagram,
            ),
            (
                "&View",
                "Inlay T&ype Hints",
                "Ctrl+Alt+I",
                IdeCommand::ToggleInlayHints,
            ),
            (
                "&View/B&orrow Checker",
                "&Error Explainer",
                "",
                IdeCommand::ToggleBorrowExplainer,
            ),
            (
                "&View/B&orrow Checker",
                "&Ownership View (Approximate)",
                "",
                IdeCommand::ToggleOwnershipView,
            ),
            (
                "&View/B&orrow Checker",
                "E&xplain Error at Caret",
                "",
                IdeCommand::ExplainBorrowError,
            ),
            ("&View/&Focus", "&Editor", "Ctrl+1", IdeCommand::FocusEditor),
            (
                "&View/&Focus",
                "&Projects",
                "Shift+Ctrl+E",
                IdeCommand::FocusProjects,
            ),
            (
                "&View/&Focus",
                "&Structure",
                "Shift+Alt+F11",
                IdeCommand::FocusStructure,
            ),
            (
                "&View/&Focus",
                "&Tool Palette",
                "Ctrl+Alt+P",
                IdeCommand::FocusPalette,
            ),
            (
                "&View/&Focus",
                "&Messages",
                "Shift+Alt+M",
                IdeCommand::FocusMessages,
            ),
            (
                "&View/&Focus",
                "&Output",
                "Shift+Ctrl+U",
                IdeCommand::FocusOutput,
            ),
            ("&View/&Focus", "-", "", IdeCommand::New),
            ("&View/&Focus", "&Next Pane", "F6", IdeCommand::NextPane),
            (
                "&View/&Focus",
                "Pre&vious Pane",
                "Shift+F6",
                IdeCommand::PreviousPane,
            ),
            ("Se&arch", "&Find...", "Ctrl+F", IdeCommand::Find),
            ("Se&arch", "R&eplace...", "Ctrl+H", IdeCommand::Replace),
            ("Se&arch", "Find &Next", "F3", IdeCommand::FindNext),
            (
                "Se&arch",
                "Find &Previous",
                "Shift+F3",
                IdeCommand::FindPrevious,
            ),
            ("Se&arch", "&Go to File...", "Ctrl+P", IdeCommand::QuickOpen),
            (
                "Se&arch",
                "Find in F&iles...",
                "Shift+Ctrl+F",
                IdeCommand::FindInFiles,
            ),
            ("Se&arch", "Go to &Line...", "Ctrl+G", IdeCommand::GotoLine),
            (
                "Se&arch",
                "Go to &Symbol in File...",
                "Shift+Ctrl+O",
                IdeCommand::GotoSymbol,
            ),
            (
                "Se&arch",
                "Go to Symbol in &Workspace...",
                "Ctrl+T",
                IdeCommand::WorkspaceSymbol,
            ),
            (
                "Se&arch",
                "Find All &References",
                "Shift+F12",
                IdeCommand::FindReferences,
            ),
            (
                "Se&arch",
                "Go to I&mplementation",
                "Ctrl+F12",
                IdeCommand::GotoImplementation,
            ),
            ("Se&arch", "&Back", "Alt+Left", IdeCommand::NavigateBack),
            (
                "Se&arch",
                "F&orward",
                "Alt+Right",
                IdeCommand::NavigateForward,
            ),
            ("&Run", "&Run", "F9", IdeCommand::RunApp),
            ("&Run", "&Compile", "Ctrl+F9", IdeCommand::Compile),
            (
                "&Run",
                "Program R&eset",
                "Ctrl+F2",
                IdeCommand::ProgramReset,
            ),
            ("&Run", "Para&meters...", "", IdeCommand::RunParameters),
            (
                "&Run",
                "&Build Configurations...",
                "",
                IdeCommand::BuildConfigurations,
            ),
            ("&Run", "&Preview Form", "Shift+Ctrl+F9", IdeCommand::Run),
            (
                "&Run",
                "Restart rust-&analyzer",
                "",
                IdeCommand::RestartLanguageServer,
            ),
            (
                "&Run",
                "Pa&use or Resume rust-analyzer",
                "",
                IdeCommand::ToggleAnalyzer,
            ),
            (
                "&Run",
                "rust-analyzer Start &Mode...",
                "",
                IdeCommand::AnalyzerStartMode,
            ),
            ("&Project", "View &Forms...", "", IdeCommand::ViewForms),
            (
                "&Project",
                "&Remove from Project...",
                "",
                IdeCommand::RemoveFromProject,
            ),
            ("&Project", "-", "", IdeCommand::New),
            ("&Project", "Use &GTK Widgetset", "", IdeCommand::UseGtk),
            (
                "&Project",
                "Fetch GTK R&untime",
                "",
                IdeCommand::FetchGtkRuntime,
            ),
            ("&Project", "-", "", IdeCommand::New),
            (
                "&Project",
                "&Deployment (Build Installer)...",
                "",
                IdeCommand::BuildInstaller,
            ),
            (
                "&Component",
                "&Install Package...",
                "",
                IdeCommand::InstallPackage,
            ),
            (
                "&Component",
                "&Uninstall Package...",
                "",
                IdeCommand::UninstallPackage,
            ),
            ("&Component", "-", "", IdeCommand::New),
            (
                "&Component",
                "Re&build Packages",
                "",
                IdeCommand::RebuildPackages,
            ),
            (
                "&Component",
                "&Reset Packages to Defaults...",
                "",
                IdeCommand::ResetPackages,
            ),
            ("&Tools", "&Options...", "", IdeCommand::Options),
            ("&Help", "&About Final Forge...", "", IdeCommand::About),
        ];
        let mut entries: Vec<features::MenuEntry> = items
            .into_iter()
            .map(|(menu, caption, shortcut, cmd)| features::MenuEntry {
                path: menu.split('/').map(str::to_string).collect(),
                caption: caption.to_string(),
                key: ShortCut::parse(shortcut).unwrap(),
                cmd,
                // Feature items in Help go above About, those in File above Exit.
                group: if matches!(cmd, IdeCommand::About | IdeCommand::Exit) {
                    features::ABOUT_GROUP
                } else {
                    features::BUILTIN_GROUP
                },
                check: false,
                separator: caption == "-",
            })
            .collect();
        entries.extend(self.feature_menu_entries());
        for (top, nodes) in features::plan_menus(&entries) {
            let item = app.create_menu_item(Some(me), menu.id(), &top);
            self.create_menu_nodes(app, item.id(), &[top], &nodes);
        }
        self.add_palette_only_commands();
        self.rebuild_reopen_menu(app);
        self.form.set_menu(Some(menu.id()));

        crate::startup::phase("after_construction: menu");
        // The ribbon goes above the tool bar (top-aligned controls stack in creation order).
        self.build_ribbon(app);
        // ---- tool bar -----------------------------------------------------
        let tool_images = app.create::<ImageList>(Some(me));
        let toolbar = app.create_control::<ToolBar>(Some(me), me);
        {
            let tb = ui_mut::<ToolBar>(app, toolbar);
            tb.images = Some(tool_images.id());
            tb.button_width = 26;
            tb.button_height = 26;
            tb.ctl.set_bounds(0, 0, 1200, 30);
        }
        // The hints get the commands' current keys (apply_shortcuts).
        let buttons: &[(Option<&str>, &str, Option<IdeCommand>)] = &[
            (Some("new"), "New form", Some(IdeCommand::New)),
            (Some("open"), "Open...", Some(IdeCommand::Open)),
            (Some("save"), "Save", Some(IdeCommand::Save)),
            (
                Some("save_all"),
                "Save all: the form and its code file",
                Some(IdeCommand::SaveAll),
            ),
            (None, "", None),
            (Some("undo"), "Undo", Some(IdeCommand::Undo)),
            (Some("redo"), "Redo", Some(IdeCommand::Redo)),
            (None, "", None),
            (Some("cut"), "Cut", Some(IdeCommand::Cut)),
            (Some("copy"), "Copy", Some(IdeCommand::Copy)),
            (Some("paste"), "Paste", Some(IdeCommand::Paste)),
            (Some("delete"), "Delete", Some(IdeCommand::Delete)),
            (None, "", None),
            (
                Some("align_left"),
                "Align lefts",
                Some(IdeCommand::AlignLefts),
            ),
            (Some("align_top"), "Align tops", Some(IdeCommand::AlignTops)),
            (
                Some("same_width"),
                "Same width",
                Some(IdeCommand::SameWidth),
            ),
            (
                Some("same_height"),
                "Same height",
                Some(IdeCommand::SameHeight),
            ),
            (
                Some("bring_front"),
                "Bring to front",
                Some(IdeCommand::BringToFront),
            ),
            (
                Some("send_back"),
                "Send to back",
                Some(IdeCommand::SendToBack),
            ),
            (None, "", None),
            (Some("grid"), "Show grid", Some(IdeCommand::ToggleGrid)),
            (Some("snap"), "Snap to grid", Some(IdeCommand::ToggleSnap)),
            (
                Some("anchor"),
                "Show anchors (click a pin to anchor, drag it onto a control to glue)",
                Some(IdeCommand::ToggleAnchors),
            ),
            (
                Some("live_data"),
                "Live data: datasets with Active = True show their rows in the designer (never written back or saved)",
                Some(IdeCommand::ToggleLiveData),
            ),
            (None, "", None),
            (
                Some("inlay_hints"),
                "Inlay type hints: show the types rust-analyzer infers in the code",
                Some(IdeCommand::ToggleInlayHints),
            ),
            (
                Some("borrow_explainer"),
                "Borrow error explainer: a marker on each borrow-checker error; click it to see why",
                Some(IdeCommand::ToggleBorrowExplainer),
            ),
            (
                Some("ownership_view"),
                "Ownership view (approximate): where the variable under the caret is live, moved and borrowed",
                Some(IdeCommand::ToggleOwnershipView),
            ),
            (None, "", None),
            (Some("run"), "Run the project", Some(IdeCommand::RunApp)),
            (
                Some("stop"),
                "Stop the running build or program (kills the whole process tree)",
                Some(IdeCommand::ProgramReset),
            ),
            (
                Some("open_external"),
                "Open the project in VS Code (changes saved there show here at once)",
                Some(IdeCommand::OpenProjectInVsCode),
            ),
        ];
        let feature_buttons = self.feature_tool_buttons();
        let mut buttons = buttons.to_vec();
        if !feature_buttons.is_empty() {
            buttons.push((None, "", None));
            buttons.extend(
                feature_buttons
                    .into_iter()
                    .map(|(g, h, c)| (Some(g), h, Some(c))),
            );
        }
        for (glyph, hint, cmd) in &buttons {
            let b = app.create_control::<ToolButton>(Some(me), toolbar.id());
            let image = glyph.map(|g| ui_mut::<ImageList>(app, tool_images).add_command_glyph(g));
            let tb = ui_mut::<ToolButton>(app, b);
            if !hint.is_empty() {
                tb.ctl.set_accessible_name(accessible_label(hint));
            }
            match (image, cmd) {
                (Some(i), Some(cmd)) => {
                    tb.image_index = i;
                    // Vector icons: they take the theme's colors and the UI size (a bitmap glyph does not).
                    if let Some(icon) = glyph.and_then(iconbar::command_icon) {
                        ccl::icons::register_all();
                        tb.image_index = -1;
                        tb.set_icon_name(icon);
                    }
                    tb.ctl.set_hint(*hint);
                    tb.ctl.set_show_hint(true);
                    self.tool_buttons.push((*cmd, b.id(), hint.to_string()));
                    let toggle = matches!(
                        cmd,
                        IdeCommand::ToggleGrid
                            | IdeCommand::ToggleSnap
                            | IdeCommand::ToggleAnchors
                            | IdeCommand::ToggleInlayHints
                            | IdeCommand::ToggleBorrowExplainer
                            | IdeCommand::ToggleOwnershipView
                            | IdeCommand::ToggleLiveData
                    );
                    if toggle {
                        tb.style = ToolButtonStyle::Check;
                        tb.set_down(true);
                    }
                    let cmd = *cmd;
                    tb.ctl.on_click.set(move |app, _, _| {
                        app.with_taken_as::<Ide, _>(me, |app, ide| ide.execute(app, cmd));
                    });
                    let bid = b.id();
                    tb.ctl.on_mouse_enter.set(move |app, _, _| {
                        let t = app
                            .control(bid)
                            .map(|c| c.ctl().hint().to_string())
                            .unwrap_or_default();
                        app.with_taken_as::<Ide, _>(me, |app, ide| ide.set_status(app, t));
                    });
                    if toggle {
                        self.toggles.push((cmd, b.id()));
                    }
                }
                _ => tb.style = ToolButtonStyle::Divider,
            }
        }

        // Stop is enabled only while a build or program runs.
        self.sync_stop_command(app);

        crate::startup::phase("after_construction: tool bar");
        // ---- status bar ----------------------------------------------------
        // The bar shares the bottom edge with the build configuration.
        let bottom = app.create_control::<Panel>(Some(me), me);
        {
            let p = ui_mut::<Panel>(app, bottom);
            p.ctl.set_bounds(0, 600, 800, STATUS_ROW);
            p.ctl.set_align(Align::Bottom);
            p.bevel_outer = BevelKind::None;
        }
        let build_config = app.create_control::<ComboBox>(Some(me), bottom.id());
        {
            let c = &mut app[build_config];
            c.ctl.set_bounds(700, 0, 90, STATUS_ROW);
            c.ctl.set_align(Align::Right);
            c.ctl.set_hint("Build configuration: Compile and Run build the debug or the release (optimized) version");
            c.ctl.set_show_hint(true);
            c.set_style(ComboBoxStyle::DropDownList);
            c.items_mut().set_from_vec(vec![
                "Debug".into(),
                "Release".into(),
                settings::EDIT_CONFIGURATIONS.into(),
            ]);
            c.set_item_index(0);
            c.on_select.set(move |app, sender, _| {
                let chosen = sender
                    .downcast_ref::<ComboBox>()
                    .and_then(|c| c.selected_text())
                    .unwrap_or_default()
                    .to_string();
                app.defer_until_back(sender.base().id(), move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| match chosen.as_str() {
                        settings::EDIT_CONFIGURATIONS => {
                            ide.execute(app, IdeCommand::BuildConfigurations)
                        }
                        name => {
                            ide.set_build_config(app, &crate::designer::configs::profile_of(name))
                        }
                    });
                });
            });
        }
        self.build_config = Some(build_config);
        let status = app.create_control::<StatusBar>(Some(me), bottom.id());
        // A terminal's message panel is 25 cells at most, so the panels after it survive a 100-column screen.
        let message_max = if app.metrics().character_cell().is_some() {
            200
        } else {
            320
        };
        {
            let s = ui_mut::<StatusBar>(app, status);
            s.ctl.set_align(Align::Client);
            s.set_size_grip(false);
            // Position, language, modified, the message: each grows to its text
            // (these widths are the least; see `StatusBar::add_auto_panel`).
            s.add_auto_panel(110);
            s.add_auto_panel(110);
            s.add_auto_panel(80);
            s.add_auto_panel(200);
            s.set_panel_text(3, "Ready.");
            // Bound feedback growth and share narrow-window space with the other
            // panels; elastic feedback can collapse to zero. Full text stays in its hint.
            // The message grows to its text when the bar has the room; a long
            // message that does not fit stays at 320 and shares a narrow bar's shortage.
            {
                let msg = s.panels_mut().get_mut(3).unwrap();
                msg.max_width = message_max;
                msg.fit_room = true;
            }
            // Stable ids: the code finds a panel by name (the order may change).
            for (i, (id, clickable)) in [
                ("position", true),
                ("language", true),
                ("modified", false),
                ("message", false),
            ]
            .into_iter()
            .enumerate()
            {
                s.set_panel_id(i, id);
                s.set_panel_clickable(i, clickable);
            }
            s.set_panel_tip(0, "Go to line");
            s.set_panel_tip(1, "Change the language of this file");
            // The position goes to a line, the language to the picker, a
            // feature's panel to its feature (indentation, encoding...).
            s.on_panel_click.set(move |app, sender, a| {
                let (index, sid) = (a.index, sender.base().id());
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| match index {
                        0 => ide.execute(app, IdeCommand::GotoLine),
                        1 => ide.run_feature_command(app, "Files.ChangeLanguage"),
                        ccl::comctrls::StatusBar::LEAD => {
                            ide.run_feature_command(app, "Problems.Show")
                        }
                        ccl::comctrls::StatusBar::OVERFLOW => ide.status_overflow_menu(app),
                        i => {
                            // A feature's panel; else the language server's (rust-analyzer missing installs it).
                            if !ide.feature_status_clicked(app, i) && i >= ide.lsp_panel_base {
                                ide.lsp_panel_clicked(app);
                            }
                        }
                    });
                });
            });
        }
        self.add_feature_status_items(app, status);
        self.lsp_panel_base = app[status].panels().len();

        crate::startup::phase("after_construction: status bar");
        // ---- left: structure + object inspector ------------------------------
        let left = app.create_control::<Panel>(Some(me), me);
        {
            let p = ui_mut::<Panel>(app, left);
            p.ctl.set_bounds(0, 30, 340, 600);
            p.ctl.set_align(Align::Left);
            p.bevel_outer = BevelKind::None;
        }
        // Feature tool windows docked left are tabs beside Structure.
        let structure_parent = if self.features.has_pages(features::PagePlace::Left) {
            let pc = app.create_control::<PageControl>(Some(me), left.id());
            app[pc].ctl.set_bounds(0, 0, 340, 222);
            app[pc].ctl.set_align(Align::Top);
            let sheet = app.create_control::<TabSheet>(Some(me), pc.id());
            app[sheet].set_caption("Structure");
            self.features.left_dock = Some(pc);
            Some(sheet.id())
        } else {
            header(app, me, left.id(), "Structure", 0);
            None
        };
        let tree_images = app.create::<ImageList>(Some(me));
        {
            let il = ui_mut::<ImageList>(app, tree_images);
            for c in std::iter::once("Form".to_string())
                .chain(self.palette_classes.iter().cloned())
                .chain(["MenuItem".to_string()])
            {
                let i = il.add_class_glyph(&c);
                il.set_cell_glyph(i, forge_core::designer::class_icons::cell_symbol(&c, ""));
                self.tree_images.insert(c.to_ascii_lowercase(), i);
            }
        }
        let structure =
            app.create_control::<TreeView>(Some(me), structure_parent.unwrap_or(left.id()));
        {
            let t = ui_mut::<TreeView>(app, structure);
            t.ctl.set_bounds(0, 22, 280, 200);
            t.ctl.set_align(if structure_parent.is_some() {
                Align::Client
            } else {
                Align::Top
            });
            // The whole row is the selection (a bar as wide as the pane, not as the label).
            t.set_row_select(true);
            t.images = Some(tree_images.id());
            t.ctl.border_style = BorderStyle::None;
            // A click selects; it never starts editing a label.
            t.set_read_only(true);
            // Rows can be dragged out (several at once) onto the Bindings Designer's diagram.
            t.set_multi_select(true);
            t.set_allow_item_drag(true);
            t.on_item_drag.set(move |app, sender, a| {
                let (sid, a) = (sender.base().id(), a.clone());
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.structure_item_drag(app, &a));
                });
            });
            // "Bindings" opens the Bindings Manager.
            t.ctl.on_dbl_click.set(move |app, sender, _| {
                app.defer_until_back(sender.base().id(), move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.structure_dbl_click(app));
                });
            });
            t.on_change.set(move |app, sender, a| {
                let data = a.node.and_then(|n| {
                    sender
                        .downcast_ref::<TreeView>()
                        .and_then(|t| t.items.get(n))
                        .map(|n| n.data)
                });
                if let Some(d) = data {
                    let sid = sender.base().id();
                    app.defer_until_back(sid, move |app| {
                        app.with_taken_as::<Ide, _>(me, |app, ide| {
                            ide.structure_clicked(app, d as i32)
                        });
                    });
                }
            });
        }
        // No form: a glyph, the sentence and New Form (Double-click a .rfm file in Projects opens one too).
        let empty_structure = empty_state::empty_state(
            app,
            me,
            structure_parent.unwrap_or(left.id()),
            "app-window",
            "No form is open. Double-click a .rfm file in Projects, or make one.",
            Some(("New Form", IdeCommand::New)),
        );
        {
            let l = &mut app[empty_structure];
            l.ctl.set_bounds(0, 22, 280, 200);
            l.ctl.set_align(if structure_parent.is_some() {
                Align::Client
            } else {
                Align::Top
            });
            l.ctl.set_visible(false);
        }
        self.empty_structure = Some(empty_structure);
        let split1 = app.create_control::<Splitter>(Some(me), left.id());
        let left_dock_split = structure_parent.map(|_| split1.id());
        app.control_mut(split1)
            .unwrap()
            .ctl_mut()
            .set_bounds(0, 222, 280, 5);
        app.control_mut(split1)
            .unwrap()
            .ctl_mut()
            .set_align(Align::Top);
        // The Object Inspector is a pane in a dock of its own under Structure (it can be docked
        // elsewhere); without a left dock it keeps a header.
        let inspector_parent = if structure_parent.is_some() {
            let pc = app.create_control::<PageControl>(Some(me), left.id());
            app[pc].ctl.set_bounds(0, 227, 280, 370);
            app[pc].ctl.set_align(Align::Client);
            let sheet = app.create_control::<TabSheet>(Some(me), pc.id());
            app[sheet].set_caption("Object Inspector");
            self.features.left_low = Some(pc);
            sheet.id()
        } else {
            header(app, me, left.id(), "Object Inspector", 227);
            left.id()
        };
        let selector = app.create_control::<ComboBox>(Some(me), inspector_parent);
        {
            let cb = ui_mut::<ComboBox>(app, selector);
            cb.style = ComboBoxStyle::DropDownList;
            cb.drop_down_count = 16;
            cb.ctl.set_bounds(0, 249, 280, 23);
            cb.ctl.set_align(Align::Top);
            cb.on_select.set(move |app, sender, _| {
                let i = sender
                    .downcast_ref::<ComboBox>()
                    .map_or(-1, |c| c.item_index());
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.structure_clicked(app, i));
                });
            });
        }
        let inspector_search = filter_box(app, me, inspector_parent, "Search properties");
        {
            let e = ui_mut::<SearchBox>(app, inspector_search);
            e.ctl.set_bounds(0, 272, 280, 23);
            e.ctl.set_align(Align::Top);
            e.on_change.set(move |app, sender, _| {
                let text = sender
                    .downcast_ref::<SearchBox>()
                    .map(|e| e.text())
                    .unwrap_or_default();
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.filter_inspector(app, &text));
            });
        }
        let inspector_pages = app.create_control::<PageControl>(Some(me), inspector_parent);
        app.control_mut(inspector_pages)
            .unwrap()
            .ctl_mut()
            .set_align(Align::Client);
        let mut grids = Vec::new();
        for (caption, events) in [("Properties", false), ("Events", true)] {
            // Each grid has its own menu, so "Reset" acts on the grid
            // that was right-clicked.
            let grid_popup = app.create::<PopupMenu>(Some(me));
            let reset = app.create_menu_item(
                Some(me),
                grid_popup.id(),
                if events {
                    "&Clear Handler"
                } else {
                    "&Reset to Default"
                },
            );
            ui_mut::<MenuItem>(app, reset)
                .on_click
                .set(move |app, _, _| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.reset_property(app, events));
                });
            let revert = app.create_menu_item(Some(me), grid_popup.id(), "Revert to &Inherited");
            ui_mut::<MenuItem>(app, revert)
                .on_click
                .set(move |app, _, _| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        ide.revert_to_inherited(app, Some(events))
                    });
                });
            // Arrange by Category: headings from the properties' metadata.
            let arrange = app.create_menu_item(Some(me), grid_popup.id(), "&Arrange by Category");
            ui_mut::<MenuItem>(app, arrange)
                .on_click
                .set(move |app, sender, _| {
                    let Some(m) = sender.downcast_mut::<MenuItem>() else {
                        return;
                    };
                    let on = !m.checked();
                    m.set_checked(on);
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        ide.arrange_inspector_by_category(app, events, on)
                    });
                });
            // The calm default is Favorites and Common first; "All" is the flat A-Z list, and "Modified"
            // keeps only what differs from the default.
            for (caption, mode, checked) in [
                ("A&ll Properties (A-Z)", 0u8, false),
                ("&Modified Only", 1, false),
                ("&Pin as Favorite\tF", 2, false),
            ] {
                let mi = app.create_menu_item(Some(me), grid_popup.id(), caption);
                self.inspector_menu_items.push((events, mode, mi.id()));
                ui_mut::<MenuItem>(app, mi).set_checked(checked);
                ui_mut::<MenuItem>(app, mi)
                    .on_click
                    .set(move |app, sender, _| {
                        let on = sender
                            .downcast_mut::<MenuItem>()
                            .map(|m| {
                                let on = !m.checked();
                                if mode < 2 {
                                    m.set_checked(on);
                                }
                                on
                            })
                            .unwrap_or(false);
                        app.with_taken_as::<Ide, _>(me, |app, ide| {
                            ide.inspector_view(app, events, mode, on)
                        });
                    });
            }
            for (caption, value) in [("&Copy Value", true), ("Copy &Name", false)] {
                let mi = app.create_menu_item(Some(me), grid_popup.id(), caption);
                ui_mut::<MenuItem>(app, mi).on_click.set(move |app, _, _| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        ide.copy_inspector_row(app, events, value)
                    });
                });
            }
            // Bind... (LiveBindings): the selected property to a source.
            if !events {
                app.create_menu_item(Some(me), grid_popup.id(), "-");
                let mut items = Vec::new();
                for (caption, f) in [
                    ("&Bind...", Ide::bind_selected_row as fn(&mut Ide, &mut App)),
                    ("&Edit Binding...", Ide::bind_selected_row),
                    ("Remo&ve Binding", Ide::remove_selected_binding),
                    ("Bindings &Manager...", Ide::bindings_overview),
                    ("Bindings &Designer", Ide::open_bindings_designer),
                ] {
                    let mi = app.create_menu_item(Some(me), grid_popup.id(), caption);
                    ui_mut::<MenuItem>(app, mi).on_click.set(move |app, _, _| {
                        app.with_taken_as::<Ide, _>(me, |app, ide| f(ide, app));
                    });
                    items.push(mi.id());
                }
                self.binding_menu = Some((items[0], items[1], items[2]));
                ui_mut::<PopupMenu>(app, grid_popup)
                    .on_popup
                    .set(move |app, _, _| {
                        app.with_taken_as::<Ide, _>(me, |app, ide| ide.update_binding_menu(app));
                    });
            }
            let sheet = app.create_control::<TabSheet>(Some(me), inspector_pages.id());
            ui_mut::<TabSheet>(app, sheet).set_caption(caption);
            let g = crate::designer::propgrid::create(app, me, sheet.id());
            app.with_taken_as::<PropertyGrid, _>(g, |app, pg| pg.set_view(app, true, false));
            {
                let pg = ui_mut::<PropertyGrid>(app, g);
                pg.set_events(events);
                pg.ctl.set_align(Align::Client);
                pg.on_edit.set(move |app, sender, a: &mut PropEditArgs| {
                    a.handled = true;
                    let (path, text, targets) = (a.path.clone(), a.text.clone(), a.targets.clone());
                    let gid = sender.base().id();
                    app.defer_until_back(gid, move |app| {
                        app.with_taken_as::<Ide, _>(me, |app, ide| {
                            ide.property_edited_for(app, &targets, &path, &text)
                        });
                    });
                });
                pg.on_ellipsis
                    .set(move |app, sender, a: &mut PropPathArgs| {
                        let Some(kind) = a.kind else { return };
                        a.handled = true;
                        let path = a.path.clone();
                        let gid = sender.base().id();
                        app.defer_until_back(gid, move |app| {
                            app.with_taken_as::<Ide, _>(me, |app, ide| {
                                ide.property_dialog(app, &path, kind)
                            });
                        });
                    });
                pg.ctl.popup_menu = Some(grid_popup.id());
                pg.on_pins_changed.set(move |app, sender, _| {
                    let gid = sender.base().id();
                    app.defer_until_back(gid, move |app| {
                        app.with_taken_as::<Ide, _>(me, |app, ide| {
                            ide.save_inspector_view(app, events)
                        });
                    });
                });
                pg.on_reset.set(move |app, sender, _| {
                    let gid = sender.base().id();
                    app.defer_until_back(gid, move |app| {
                        app.with_taken_as::<Ide, _>(me, |app, ide| ide.reset_property(app, events));
                    });
                });
                pg.on_find.set(move |app, sender, _| {
                    let gid = sender.base().id();
                    app.defer_until_back(gid, move |app| {
                        app.with_taken_as::<Ide, _>(me, |app, ide| {
                            if let Some(e) = ide.inspector_search {
                                app.set_focus(e.id());
                            }
                        });
                    });
                });
                pg.on_event_dbl_click
                    .set(move |app, sender, a: &mut PropPathArgs| {
                        let path = a.path.clone();
                        let gid = sender.base().id();
                        app.defer_until_back(gid, move |app| {
                            app.with_taken_as::<Ide, _>(me, |app, ide| {
                                ide.create_event_handler(app, &path)
                            });
                        });
                    });
            }
            grids.push(g);
        }

        crate::startup::phase("after_construction: left panes");
        // ---- splitters between the panes ----------------------------------
        let split_left = app.create_control::<Splitter>(Some(me), me);
        app.control_mut(split_left)
            .unwrap()
            .ctl_mut()
            .set_bounds(340, 30, 5, 600);

        crate::startup::phase("after_construction: splitters");
        // ---- right: tool palette -------------------------------------------
        let right = app.create_control::<Panel>(Some(me), me);
        {
            let p = ui_mut::<Panel>(app, right);
            p.ctl.set_bounds(980, 30, 220, 600);
            p.ctl.set_align(Align::Right);
            p.bevel_outer = BevelKind::None;
        }
        let split_right = app.create_control::<Splitter>(Some(me), me);
        {
            let c = app.control_mut(split_right).unwrap().ctl_mut();
            c.set_bounds(975, 30, 5, 600);
            c.set_align(Align::Right);
        }
        // Delphi's Projects window above the palette.
        // Feature tool windows docked right are tabs beside Projects.
        let explorer_parent = if self.features.has_pages(features::PagePlace::Right) {
            let pc = app.create_control::<PageControl>(Some(me), right.id());
            app[pc].ctl.set_bounds(0, 0, 220, 252);
            app[pc].ctl.set_align(Align::Top);
            let sheet = app.create_control::<TabSheet>(Some(me), pc.id());
            app[sheet].set_caption("Projects");
            self.features.right_dock = Some(pc);
            Some(sheet.id())
        } else {
            header(app, me, right.id(), "Projects", 0);
            None
        };
        // With no project open the pane says what to do (made first: it stays above the tree).
        let empty = app.create_control::<Panel>(Some(me), explorer_parent.unwrap_or(right.id()));
        {
            let n = &mut app[empty];
            n.set_bounds(0, 22, 220, 164);
            n.set_align(Align::Top);
            n.bevel_outer = BevelKind::None;
            let text = app.create_control::<ccl::stdctrls::Label>(Some(me), empty.id());
            let l = &mut app[text];
            l.ctl.set_bounds(8, 6, 204, 52);
            l.ctl.set_anchors(Anchors::of(&[
                AnchorKind::Left,
                AnchorKind::Top,
                AnchorKind::Right,
            ]));
            l.set_word_wrap(true);
            l.set_caption("No project is open. Open a folder, start a new project, or go back to a recent one.");
            for (caption, cmd, y, hint) in [
                (
                    "&Open Folder...",
                    IdeCommand::OpenFolder,
                    62,
                    "Show a folder in this pane (File > Open Folder)",
                ),
                (
                    "&New Project...",
                    IdeCommand::NewItems,
                    94,
                    "Applications, templates, samples and tutorials (Shift+Ctrl+N)",
                ),
                (
                    "&Recent...",
                    IdeCommand::Reopen,
                    126,
                    "Choose from the projects opened lately (File > Reopen)",
                ),
            ] {
                let b = app.create_control::<Button>(Some(me), empty.id());
                let btn = &mut app[b];
                btn.ctl.set_bounds(8, y, 204, 26);
                btn.ctl.set_anchors(Anchors::of(&[
                    AnchorKind::Left,
                    AnchorKind::Top,
                    AnchorKind::Right,
                ]));
                btn.ctl.set_caption(caption);
                btn.ctl.set_hint(hint);
                btn.ctl.set_show_hint(true);
                btn.ctl.on_click.set(move |app, _, _| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.execute(app, cmd));
                });
            }
        }
        self.explorer_empty = Some(empty);
        let explorer =
            app.create_control::<TreeView>(Some(me), explorer_parent.unwrap_or(right.id()));
        {
            let il = &mut app[tool_images];
            ccl::icons::register_all();
            self.file_icons = Some(tool_images.id());
            self.explorer_images = ccl::filekind::add_images(il);
            let t = &mut app[explorer];
            t.set_bounds(0, 22, 220, 230);
            t.set_row_select(true);
            t.set_align(if explorer_parent.is_some() {
                Align::Client
            } else {
                Align::Top
            });
            t.images = Some(tool_images.id());
            t.set_border_style(BorderStyle::None);
            t.set_read_only(true);
            t.on_dbl_click.set(move |app, sender, _| {
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.explorer_open(app));
                });
            });
            // A single click looks at the file in a preview tab.
            t.ctl.on_click.set(move |app, sender, _| {
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.explorer_preview(app));
                });
            });
            t.on_key_down.set(move |app, sender, a| {
                let Some(key) = a.key else { return };
                let sid = sender.base().id();
                if key == VirtualKey::RETURN {
                    a.key = None;
                    app.defer_until_back(sid, move |app| {
                        app.with_taken_as::<Ide, _>(me, |app, ide| ide.explorer_open(app));
                    });
                    return;
                }
                // Del, F2, Ctrl+Z and Ctrl+Y act on the project's files.
                let shift = a.shift;
                let ours = matches!(key, VirtualKey::DELETE)
                    || key == VirtualKey(0x71)
                    || (shift.contains(ShiftKey::Ctrl)
                        && (key == VirtualKey::from_char('z')
                            || key == VirtualKey::from_char('y')));
                if ours {
                    a.key = None;
                    app.defer_until_back(sid, move |app| {
                        app.with_taken_as::<Ide, _>(me, |app, ide| {
                            ide.explorer_key(app, key, shift)
                        });
                    });
                }
            });
        }
        self.explorer = Some(explorer);
        ui_mut::<TreeView>(app, explorer)
            .ctl
            .set_accessible_name("Project explorer");
        self.hook_explorer(app, explorer);
        let split_projects = app.create_control::<Splitter>(Some(me), right.id());
        app[split_projects].set_bounds(0, 252, 220, 5);
        app[split_projects].set_align(Align::Top);
        self.layout_parts(
            left.id(),
            right.id(),
            left_dock_split,
            explorer_parent.map(|_| split_projects.id()),
        );
        self.layout_outer_splits(split_left.id(), split_right.id());
        if app.widgetset().cell_size().is_some() {
            self.form.ctl.on_resize.add(move |app, _, _| {
                app.defer_until_back(me, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.fit_terminal(app));
                });
            });
        }
        // The Tool Palette is a pane in a dock of its own under Projects (it can be docked
        // elsewhere); without a right dock it keeps a header.
        let palette_parent = if explorer_parent.is_some() {
            let pc = app.create_control::<PageControl>(Some(me), right.id());
            app[pc].ctl.set_bounds(0, 257, 220, 300);
            app[pc].ctl.set_align(Align::Client);
            let sheet = app.create_control::<TabSheet>(Some(me), pc.id());
            app[sheet].set_caption("Tool Palette");
            self.features.right_low = Some(pc);
            sheet.id()
        } else {
            header(app, me, right.id(), "Tool Palette", 257);
            right.id()
        };
        // The search box, with Expand All / Collapse All buttons beside it.
        let search_row = app.create_control::<Panel>(Some(me), palette_parent);
        {
            let p = ui_mut::<Panel>(app, search_row);
            p.ctl.set_bounds(0, 279, 220, 23);
            p.ctl.set_align(Align::Top);
            p.bevel_outer = BevelKind::None;
        }
        let palette_tools = app.create_control::<ToolBar>(Some(me), search_row.id());
        {
            let tb = ui_mut::<ToolBar>(app, palette_tools);
            tb.images = Some(tool_images.id());
            tb.button_width = 22;
            tb.button_height = 22;
            tb.ctl.set_bounds(176, 0, 46, 23);
            tb.ctl.set_align(Align::Right);
        }
        for (glyph, hint, open) in [
            ("expand_all", "Expand all categories", true),
            ("collapse_all", "Collapse all categories", false),
        ] {
            let b = app.create_control::<ToolButton>(Some(me), palette_tools.id());
            let image = ui_mut::<ImageList>(app, tool_images).add_command_glyph(glyph);
            let tb = ui_mut::<ToolButton>(app, b);
            tb.image_index = image;
            tb.ctl.set_accessible_name(accessible_label(hint));
            tb.ctl.set_hint(hint);
            tb.ctl.set_show_hint(true);
            tb.ctl.on_click.set(move |app, _, _| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.expand_palette(app, open));
            });
        }
        let palette_search = filter_box(app, me, search_row.id(), "Search components");
        {
            let e = ui_mut::<SearchBox>(app, palette_search);
            e.ctl.set_bounds(0, 0, 174, 23);
            e.ctl.set_align(Align::Client);
            e.on_change.set(move |app, sender, _| {
                let text = sender
                    .downcast_ref::<SearchBox>()
                    .map(|e| e.text())
                    .unwrap_or_default();
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.filter_palette(app, &text));
            });
        }
        let palette = app.create_control::<ComponentPalette>(Some(me), palette_parent);
        super::super::palette::register_accessibility();
        {
            let p = ui_mut::<ComponentPalette>(app, palette);
            p.ctl.set_align(Align::Client);
            p.on_select.set(move |app, sender, a| {
                let class = a.class.clone();
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.choose_class(app, class));
                });
            });
            p.on_hover.set(move |app, sender, a| {
                let tip = a.class.as_ref().map(|c| {
                    sender
                        .downcast_ref::<ComponentPalette>()
                        .map_or_else(String::new, |p| p.tip_of(c))
                });
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.palette_tip(app, tip));
                });
            });
            p.on_activate.set(move |app, sender, a| {
                let class = a.class.clone();
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    if let Some(c) = class {
                        app.with_taken_as::<Ide, _>(me, |app, ide| ide.add_at_default(app, &c));
                    }
                });
            });
            p.on_drop.set(move |app, sender, a| {
                let (class, pos) = (a.class.clone(), a.pos);
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    let pos = app.client_to_form(sid, pos);
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.drop_class(app, &class, pos));
                });
            });
            p.on_drag_over.set(move |app, sender, a| {
                let (class, pos) = (a.class.clone(), a.pos);
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    let pos = pos.map(|p| app.client_to_form(sid, p));
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.drag_over(app, &class, pos));
                });
            });
        }

        crate::startup::phase("after_construction: right palette");
        // ---- center: design / rfm pages over the Messages pane ------------
        let centre = app.create_control::<Panel>(Some(me), me);
        {
            let p = ui_mut::<Panel>(app, centre);
            p.ctl.set_align(Align::Client);
            p.bevel_outer = BevelKind::None;
        }
        let messages_pane = app.create_control::<Panel>(Some(me), centre.id());
        {
            let p = ui_mut::<Panel>(app, messages_pane);
            p.ctl.set_bounds(0, 400, 600, 130);
            p.ctl.set_align(Align::Bottom);
            p.bevel_outer = BevelKind::None;
            p.ctl.set_visible(false);
        }
        // Delphi's Messages window: build progress and compiler messages,
        // and the program's output, on pages.
        let bottom_pages = app.create_control::<PageControl>(Some(me), messages_pane.id());
        app.control_mut(bottom_pages)
            .unwrap()
            .ctl_mut()
            .set_align(Align::Client);
        let mut lists = Vec::new();
        for caption in ["Messages", "Problems", "Output", "Search Results"] {
            let sheet = app.create_control::<TabSheet>(Some(me), bottom_pages.id());
            app[sheet].set_caption(caption);
            let lb = app.create_control::<ListBox>(Some(me), sheet.id());
            app[lb].set_align(Align::Client);
            app[lb].set_border_style(BorderStyle::None);
            if caption == "Messages" || caption == "Output" {
                let (glyph, text) = if caption == "Messages" {
                    (
                        "message-square",
                        "Nothing yet. Build progress and compiler messages show here.",
                    )
                } else {
                    (
                        "terminal",
                        "Nothing yet. What your program prints shows here.",
                    )
                };
                let e = empty_state::empty_state(app, me, sheet.id(), glyph, text, None);
                self.list_empty.push((lb, e));
            }
            // Copy a line (Ctrl+C) or everything, from the keyboard or the
            // right-click menu.
            app[lb].on_key_down.set(move |app, sender, a| {
                if a.key == Some(VirtualKey::from_char('C')) && a.shift.contains(ShiftKey::Ctrl) {
                    a.key = None;
                    if let Some(l) = sender.downcast_ref::<ListBox>() {
                        let text = if a.shift.contains(ShiftKey::Shift) {
                            l.items().as_slice().join(
                                "
",
                            )
                        } else {
                            l.selected_text().unwrap_or_default().to_string()
                        };
                        app.set_clipboard_text(&text);
                    }
                }
            });
            let popup = app.create::<PopupMenu>(Some(me));
            let item = |app: &mut App, caption: &str, f: fn(&mut App, Handle<ListBox>)| {
                let mi = app.create_menu_item(Some(me), popup.id(), caption);
                app[mi].on_click.set(move |app, _, _| f(app, lb));
                mi
            };
            item(app, "&Copy	Ctrl+C", |app, lb| {
                let text = app[lb].selected_text().unwrap_or_default().to_string();
                app.set_clipboard_text(&text);
            });
            item(app, "Copy &All	Shift+Ctrl+C", |app, lb| {
                let text = app[lb].items().as_slice().join(
                    "
",
                );
                app.set_clipboard_text(&text);
            });
            if caption != "Problems" {
                if caption == "Messages" {
                    // The rows' levels live in the IDE: clearing only the list would give the next rows the old levels.
                    let mi = app.create_menu_item(Some(me), popup.id(), "C&lear");
                    app[mi].on_click.set(move |app, _, _| {
                        let sid = lb.id();
                        app.defer_until_back(sid, move |app| {
                            app.with_taken_as::<Ide, _>(me, |app, ide| ide.clear_messages(app));
                        });
                    });
                } else {
                    item(app, "C&lear", |app, lb| {
                        app[lb].items_mut().clear();
                        app[lb].set_item_index(-1);
                    });
                }
            }
            if caption == "Messages" || caption == "Output" {
                let mi = app.create_menu_item(Some(me), popup.id(), "&Wrap Long Lines");
                app[mi].set_checked(true);
                app[mi].on_click.set(move |app, sender, _| {
                    if let Some(m) = sender.downcast_mut::<MenuItem>() {
                        let on = !m.checked();
                        m.set_checked(on);
                        msgview::set_wrap(on);
                    }
                    app[lb].ctl.invalidate();
                });
                // Severity filters and folding of repeated lines: lines stay in the list (copy and get_output
                // are unchanged); hidden ones just take no room.
                for (kind, label) in [
                    (0usize, "Show &Errors"),
                    (1, "Show Warn&ings"),
                    (2, "Show Inf&o and Other Lines"),
                ] {
                    let mi = app.create_menu_item(Some(me), popup.id(), label);
                    app[mi].set_checked(true);
                    app[mi].on_click.set(move |app, sender, _| {
                        if let Some(m) = sender.downcast_mut::<MenuItem>() {
                            let on = !m.checked();
                            m.set_checked(on);
                            msgview::set_shows(kind, on);
                        }
                        app[lb].ctl.invalidate();
                    });
                }
                let mi = app.create_menu_item(Some(me), popup.id(), "&Fold Repeated Lines");
                app[mi].set_checked(true);
                app[mi].on_click.set(move |app, sender, _| {
                    if let Some(m) = sender.downcast_mut::<MenuItem>() {
                        let on = !m.checked();
                        m.set_checked(on);
                        msgview::set_collapse(on);
                    }
                    app[lb].ctl.invalidate();
                });
            }
            app[lb].popup_menu = Some(popup.id());
            lists.push((sheet, lb));
        }
        let (messages_page, messages) = lists[0];
        let (problems_page, problems) = lists[1];
        let (output_page, output) = lists[2];
        let (search_page, search_results) = lists[3];
        // Severity icons, bars and wrapping for Messages and Output (presentation only).
        msgview::install(
            app,
            messages,
            move |app, i| {
                app.get::<Ide>(me)
                    .and_then(|ide| ide.build_messages.get(i).cloned().flatten())
                    .map(|m| m.level)
            },
            me,
        );
        msgview::install(app, output, |_, _| None, me);
        app[problems].on_dbl_click.set(move |app, sender, _| {
            let index = sender
                .downcast_ref::<ListBox>()
                .map_or(-1, |l| l.item_index());
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.open_problem(app, index));
            });
        });
        self.problems = Some(problems);
        ui_mut::<ListBox>(app, problems)
            .ctl
            .set_accessible_name("Problems");
        self.problems_page = Some(problems_page.id());
        app[search_results].on_dbl_click.set(move |app, sender, _| {
            let index = sender
                .downcast_ref::<ListBox>()
                .map_or(-1, |l| l.item_index());
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.open_search_result(app, index));
            });
        });
        self.search_page = Some(search_page.id());
        self.search_results = Some(search_results);
        ui_mut::<ListBox>(app, search_results)
            .ctl
            .set_accessible_name("Search results");
        // Output lines that name `file:line[:col]` (a program's panic, a tool's error) open there too.
        app[output].on_dbl_click.set(move |app, sender, _| {
            let index = sender
                .downcast_ref::<ListBox>()
                .map_or(-1, |l| l.item_index());
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.open_output_reference(app, index));
            });
        });
        app[messages].on_dbl_click.set(move |app, sender, _| {
            let index = sender
                .downcast_ref::<ListBox>()
                .map_or(-1, |l| l.item_index());
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.open_message(app, index));
            });
        });
        app[messages].on_click.set(move |app, sender, _| {
            let index = sender
                .downcast_ref::<ListBox>()
                .map_or(-1, |l| l.item_index());
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.message_selected(app, index));
            });
        });
        self.bottom_pages = Some(bottom_pages);
        self.messages_page = Some(messages_page.id());
        self.output_page = Some(output_page.id());
        self.output = Some(output);
        ui_mut::<ListBox>(app, output)
            .ctl
            .set_accessible_name("Output");
        let messages_splitter = app.create_control::<Splitter>(Some(me), centre.id());
        {
            let c = app.control_mut(messages_splitter).unwrap().ctl_mut();
            c.set_bounds(0, 395, 600, 5);
            c.set_align(Align::Bottom);
            c.set_visible(false);
        }
        self.messages_pane = Some(messages_pane);
        self.messages = Some(messages);
        ui_mut::<ListBox>(app, messages)
            .ctl
            .set_accessible_name("Messages");
        self.messages_splitter = Some(messages_splitter.id());
        self.build_find_bar(app, centre.id());
        let editor_pages = app.create_control::<PageControl>(Some(me), centre.id());
        {
            let pc = ui_mut::<PageControl>(app, editor_pages);
            pc.ctl.set_align(Align::Client);
            pc.set_show_close_buttons(true);
            pc.on_close_tab.set(move |app, sender, a| {
                // The designer's pages stay; a code tab closes through the
                // IDE, which asks about unsaved changes.
                a.allow = false;
                let page = a.page;
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        if let Some(i) = ide.docs.iter().position(|d| d.page.id() == page) {
                            ide.close_doc(app, i, true);
                        } else if app.exists(page)
                            && !ide.uml_close_page(app, page)
                            && !ide.bindings_close_page(app, page)
                            && !ide.data_diagram_close_page(app, page)
                        {
                            ide.features_close_page(app, page);
                        }
                    });
                });
            });
            pc.on_change.set(move |app, sender, _| {
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.editor_page_changed(app));
                });
            });
            // A code tab's menu: Close Others, Copy Path, Reveal...
            pc.ctl.on_context_popup.set(move |app, sender, a| {
                a.handled = true;
                let (pos, sid) = (a.mouse_pos, sender.base().id());
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.editor_tab_menu(app, sid, pos));
                });
            });
        }
        let design_page = app.create_control::<TabSheet>(Some(me), editor_pages.id());
        ui_mut::<TabSheet>(app, design_page).set_caption("Design");
        // The design area scrolls when the form is larger than the view.
        let design_scroll = app.create_control::<ScrollBox>(Some(me), design_page.id());
        {
            let sb = ui_mut::<ScrollBox>(app, design_scroll);
            sb.ctl.set_align(Align::Client);
            sb.ctl.set_border_style(BorderStyle::None);
            sb.increment = 24;
            // The host follows the viewport in the same layout pass, so a
            // shrinking pane never shows (and paints) scroll bars that the
            // next idle tick would take away again.
            sb.ctl.on_resize.set(move |app, sender, _| {
                let Some(sb) = sender.downcast_mut::<ScrollBox>() else {
                    return;
                };
                let Some((host, root)) = app
                    .get::<Ide>(me)
                    .and_then(|ide| ide.host.zip(ide.design_root))
                else {
                    return;
                };
                fit_host(app, sb, host, root);
            });
        }
        let host = app.create_control::<DesignHost>(Some(me), design_scroll.id());
        app.control_mut(host)
            .unwrap()
            .ctl_mut()
            .set_bounds(0, 0, 640, 480);
        let rfm_page = app.create_control::<TabSheet>(Some(me), editor_pages.id());
        ui_mut::<TabSheet>(app, rfm_page).set_caption("Form1.rfm");
        let rfm_memo = app.create_control::<ccl::extra::CodeEdit>(Some(me), rfm_page.id());
        {
            let m = ui_mut::<ccl::extra::CodeEdit>(app, rfm_memo);
            m.ctl.set_align(Align::Client);
            m.set_language(ccl::extra::CodeLanguage::Rfm);
        }
        self.wire_rfm_memo(app, rfm_memo);

        self.toolbar = Some(toolbar);
        self.status = Some(status);
        self.palette = Some(palette);
        self.palette_search = Some(palette_search);
        self.structure = Some(structure);
        ui_mut::<TreeView>(app, structure)
            .ctl
            .set_accessible_name("Structure");
        self.selector = Some(selector);
        self.inspector_search = Some(inspector_search);
        self.inspector_pages = Some(inspector_pages);
        self.inspector = Some(grids[0]);
        self.events = Some(grids[1]);
        self.editor_pages = Some(editor_pages);
        self.init_editor_groups(app, editor_pages, centre.id());
        app[editor_pages].blank_without_tabs = true;
        let empty_editor = empty_state::empty_state(
            app,
            me,
            centre.id(),
            "folder-open",
            "Nothing is open. Open a project (File > Open Project) or a file, or create a form (File > New Form).",
            Some(("Open Project", IdeCommand::OpenProject)),
        );
        app[empty_editor].ctl.set_visible(false);
        self.empty_editor = Some(empty_editor);
        self.design_page = Some(design_page);
        self.rfm_page = Some(rfm_page);
        // The form's two tabs: the Design view and its .rfm text, with the icons of the other tabs.
        let design_image = ui_mut::<ImageList>(app, tool_images).add_icon_name("layout-template");
        ui_mut::<ImageList>(app, tool_images).set_cell_glyph(
            design_image,
            ccl::comctrls::cell_icons::glyph("layout-template").unwrap_or('\0'),
        );
        let rfm_image = self.kind_image(ccl::filekind::FileKind::Form);
        app[editor_pages].set_images(self.file_icons);
        app[design_page].set_image_index(design_image);
        app[rfm_page].set_image_index(rfm_image);
        self.rfm_memo = Some(rfm_memo);
        self.host = Some(host);
        self.design_scroll = Some(design_scroll);
        self.status = Some(status);
        // The features set up once every control of the window exists.
        crate::startup::phase("after_construction: center controls");
        self.setup_features(app);
        crate::startup::phase("setup_features");
        self.register_panes(app, menu.id());
        crate::startup::phase("register_panes");
        self.apply_shortcuts(app);
        crate::startup::phase("apply_shortcuts");
        self.open_dialog = Some(app.create::<OpenDialog>(Some(me)));
        self.save_dialog = Some(app.create::<SaveDialog>(Some(me)));
        self.color_dialog = Some(app.create::<ColorDialog>(Some(me)));
        {
            let d = self.open_dialog.unwrap();
            let od = ui_mut::<OpenDialog>(app, d);
            od.dlg.filter = "Forms and code (*.rfm;*.crawform;*.rs;*.craw;*.c;*.h;*.cpp;*.hpp;*.toml;*.md)|*.rfm;*.lfm;*.crawform;*.rs;*.craw;*.toml;*.md;*.c;*.h;*.cc;*.cpp;*.cxx;*.c++;*.hh;*.hpp;*.hxx;*.ipp;*.inl;*.tpp;*.cu;*.cuh;*.cmake|C/C++ sources and headers (*.c;*.h;*.cpp;*.hpp;*.cc;*.cxx;*.hh)|*.c;*.h;*.cc;*.cpp;*.cxx;*.c++;*.hh;*.hpp;*.hxx;*.ipp;*.inl;*.tpp;*.cu;*.cuh;CMakeLists.txt;*.cmake|Forms (*.rfm;*.lfm;*.crawform)|*.rfm;*.lfm;*.crawform|All files (*.*)|*.*".into();
            od.dlg.title = "Open File".into();
            od.dlg.options = od.dlg.options.with(ccl::dialogs::OpenOption::FileMustExist);
            let d = self.save_dialog.unwrap();
            let sd = ui_mut::<SaveDialog>(app, d);
            sd.dlg.filter = "Final Forge forms (*.rfm)|*.rfm".into();
            sd.dlg.default_ext = "rfm".into();
            sd.dlg.title = "Save form".into();
            sd.dlg.options = sd
                .dlg
                .options
                .with(ccl::dialogs::OpenOption::OverwritePrompt);
        }
        crate::startup::phase("after_construction: center pages");
        self.new_form(app);
        crate::startup::phase("new_form");
        self.fill_ribbon(app);
        self.apply_ribbon(app);

        // Text commands.
        app.on_command.add(move |app, cmd| {
            let text = cmd.clone();
            app.with_taken_as::<Ide, _>(me, |app, ide| ide.command(app, &text));
        });
    }
}
