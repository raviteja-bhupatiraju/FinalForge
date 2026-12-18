use super::*;

impl Ide {
    /// Keeps the design host at least as large as the view and the form
    /// (with a margin), so the scroll box can reach every part of the form.
    pub fn fit_design_host(&mut self, app: &mut App) {
        let (Some(sb), Some(host), Some(root)) = (self.design_scroll, self.host, self.design_root)
        else {
            return;
        };
        app.with_taken_as::<ScrollBox, _>(sb, |app, sb| fit_host(app, sb, host, root));
    }

    /// Where a new form sits in the design host (room for its caption).
    /// Where a new form's window opens (the designer draws it at the top
    /// left all the same).
    pub fn design_origin() -> Point {
        Point::new(200, 120)
    }

    /// Hooks the designer surface events to the IDE.
    pub fn hook_surface(&mut self, app: &mut App, surface: Handle<DesignSurface>) {
        let me = self.me();
        let sid = surface.id();
        // The form's menu bar is designed on the host.
        if let Some(h) = self.host {
            DesignHost::close_menu(app, h.id());
            if let Some(h) = app.get_mut::<DesignHost>(h) {
                h.surface = Some(sid);
            }
        }
        let Some(s) = app.get_mut::<DesignSurface>(surface) else {
            return;
        };
        // A new form starts with the designer options.
        let o = &self.settings.designer;
        s.designer.grid = Size::new(o.grid_x, o.grid_y);
        s.designer.show_grid = o.show_grid;
        s.designer.grid_major = o.grid_major;
        s.designer.snap_to_grid = o.snap_to_grid;
        s.designer.use_guides = o.guides;
        s.designer.guide_options = o.guide_options();
        s.designer.show_anchors = o.anchors;
        s.on_selection_change.add(move |app, _, _| {
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.refresh(app));
            });
        });
        s.on_modified.add(move |app, _, _| {
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.refresh(app));
            });
        });
        s.ctl.on_dbl_click.set(move |app, _, _| {
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.default_event(app));
            });
        });
        s.on_refused.add(move |app, _, why| {
            let why = why.clone();
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.set_status(app, why));
            });
        });
        s.on_component_created.add(move |app, _, id| {
            let id = *id;
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.component_dropped(app, id));
            });
        });
        // The designer's context menu (rebuilt with the verbs of the
        // selection by `rebuild_designer_popup`).
        let popup = app.create::<PopupMenu>(Some(me));
        self.designer_popup = Some(popup.id());
        self.popup_verbs = None;
        if let Some(c) = app.control_mut(sid) {
            c.ctl_mut().popup_menu = Some(popup.id());
        }
    }

    /// Fills the designer's context menu: the selected component's verbs
    /// first (Lazarus component editors), then the editing commands.
    pub fn rebuild_designer_popup(&mut self, app: &mut App) {
        let me = self.me();
        let Some(popup) = self.designer_popup.filter(|p| app.exists(*p)) else {
            return;
        };
        let target = self
            .with_surface(app, |_, s| s.designer.selected())
            .flatten();
        let verbs = target
            .map(|t| super::super::component_verbs(app, t))
            .unwrap_or_default();
        let mut captions: Vec<String> = verbs.iter().map(|v| v.0.clone()).collect();
        let inherited = self
            .design_root
            .is_some_and(super::super::inherit::is_inherited_form);
        if inherited {
            captions.push(String::new());
        }
        let data_module = self
            .design_root
            .is_some_and(|r| super::super::is_data_module(app, r));
        if data_module {
            captions.push("\u{1}data module".into());
        }
        captions.push(self.uses_popup_key(app, target));
        let (device_now, dark_now) = self
            .with_surface(app, |app, s| {
                (s.designer.device.map(|d| d.key), s.is_dark_preview(app))
            })
            .unwrap_or((None, false));
        captions.push(format!("preview:{}:{dark_now}", device_now.unwrap_or("")));
        if self.popup_verbs.as_ref() == Some(&captions) {
            return;
        }
        self.popup_verbs = Some(captions);
        for item in app.menu_items(popup) {
            app.destroy(item);
        }
        for (caption, verb) in verbs {
            let item = app.create_menu_item(Some(me), popup, &caption);
            if let Some(mi) = app.get_mut::<MenuItem>(item) {
                mi.on_click.set(move |app, _, _| {
                    let v = verb.clone();
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.run_verb(app, &v));
                });
            }
        }
        if data_module {
            // A data module is made from a database and kept in step.
            for (caption, cmd) in [
                ("Connect to &Database...", IdeCommand::ConnectToDatabase),
                ("&Refresh from Database", IdeCommand::RefreshFromDatabase),
                (
                    "Add All &Tables from the Database",
                    IdeCommand::Ext(ExtCommand("DbExplorer.AddAllTables")),
                ),
            ] {
                let item = app.create_menu_item(Some(me), popup, caption);
                if let Some(mi) = app.get_mut::<MenuItem>(item) {
                    mi.on_click.set(move |app, _, _| {
                        app.with_taken_as::<Ide, _>(me, |app, ide| ide.execute(app, cmd));
                    });
                }
            }
        }
        self.uses_popup_items(app, popup, target);
        if self.popup_verbs.as_ref().is_some_and(|v| !v.is_empty()) {
            app.create_menu_item(Some(me), popup, "-");
        }
        self.preview_menu(app, popup);
        app.create_menu_item(Some(me), popup, "-");
        let entries: &[(&str, IdeCommand)] = &[
            ("Cu&t", IdeCommand::Cut),
            ("&Copy", IdeCommand::Copy),
            ("&Paste", IdeCommand::Paste),
            ("&Delete", IdeCommand::Delete),
            ("Bring to &Front", IdeCommand::BringToFront),
            ("Send to &Back", IdeCommand::SendToBack),
            ("Align &Lefts", IdeCommand::AlignLefts),
            ("Ali&gn Tops", IdeCommand::AlignTops),
            ("Same &Width", IdeCommand::SameWidth),
            ("Same &Height", IdeCommand::SameHeight),
            (
                "Ce&nter Horizontally in Window",
                IdeCommand::CenterHorizontally,
            ),
            ("Si&ze...", IdeCommand::Size),
            ("Scal&e...", IdeCommand::Scale),
            ("Tab &Order...", IdeCommand::TabOrder),
            ("Bind &Visually...", IdeCommand::BindVisually),
            ("B&indings Manager...", IdeCommand::ViewBindings),
            ("Select &All", IdeCommand::SelectAll),
            ("&View as Text", IdeCommand::ToggleView),
        ];
        for (caption, cmd) in entries {
            let item = app.create_menu_item(Some(me), popup, caption);
            let cmd = *cmd;
            if let Some(mi) = app.get_mut::<MenuItem>(item) {
                mi.on_click.set(move |app, _, _| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.execute(app, cmd));
                });
            }
        }
        if inherited {
            app.create_menu_item(Some(me), popup, "-");
            let item = app.create_menu_item(Some(me), popup, "Revert to &Inherited");
            if let Some(mi) = app.get_mut::<MenuItem>(item) {
                mi.on_click.set(move |app, _, _| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.revert_to_inherited(app, None));
                });
            }
        }
    }

    /// Runs a component verb from the context menu.
    pub fn run_verb(&mut self, app: &mut App, verb: &super::super::Verb) {
        let Some(target) = self
            .with_surface(app, |_, s| s.designer.selected())
            .flatten()
        else {
            return;
        };
        match verb {
            super::super::Verb::EditStrings(prop) => {
                let p = prop.clone();
                self.property_dialog(app, &p, PropKind::Strings);
            }
            // The editors below run once the IDE is back (not while it is
            // taken out for this call), so that its Object Inspector and
            // Structure follow what is picked in them.
            super::super::Verb::MenuDesigner => {
                let (Some(surface), Some(root)) = (self.surface, self.design_root) else {
                    return;
                };
                let name = app
                    .get_dyn(target)
                    .map(|c| c.name().to_string())
                    .unwrap_or_default();
                let host = self.host;
                app.defer_until_back(self.me(), move |app| {
                    menu_designer_dialog(
                        app,
                        &format!("Menu Designer - {name}"),
                        surface.id(),
                        root,
                        target,
                    );
                    if let Some(r) = app.control_mut(root) {
                        r.ctl_mut().invalidate();
                    }
                    if let Some(h) = host
                        && let Some(c) = app.control_mut(h)
                    {
                        c.ctl_mut().invalidate();
                    }
                });
            }
            super::super::Verb::ActionListEditor => {
                let (Some(surface), Some(root)) = (self.surface, self.design_root) else {
                    return;
                };
                let name = app
                    .get_dyn(target)
                    .map(|c| c.name().to_string())
                    .unwrap_or_default();
                let me = self.me();
                app.defer_until_back(me, move |app| {
                    let open = super::super::action_editor::action_list_editor_dialog(
                        app,
                        &format!("Editing {name}"),
                        surface.id(),
                        root,
                        target,
                    );
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        ide.refresh(app);
                        // A double clicked action: its handler, as the inspector's.
                        if let Some((action, event)) = open {
                            ide.with_surface(app, |app, s| s.select_one(app, action));
                            ide.refresh(app);
                            ide.create_event_handler(app, &event);
                        }
                    });
                });
            }
            super::super::Verb::FieldsEditor | super::super::Verb::ColumnsEditor => {
                let (Some(surface), Some(root)) = (self.surface, self.design_root) else {
                    return;
                };
                let name = app
                    .get_dyn(target)
                    .map(|c| c.name().to_string())
                    .unwrap_or_default();
                let kind = if *verb == super::super::Verb::FieldsEditor {
                    super::super::fields_editor::Kind::Fields
                } else {
                    super::super::fields_editor::Kind::Columns
                };
                let title = if kind == super::super::fields_editor::Kind::Fields {
                    format!("{name} - Fields Editor")
                } else {
                    format!("Editing {name}.Columns")
                };
                let me = self.me();
                app.defer_until_back(me, move |app| {
                    let open = super::super::fields_editor::fields_editor_dialog(
                        app,
                        &title,
                        surface.id(),
                        root,
                        target,
                        kind,
                    );
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        ide.refresh(app);
                        // A double clicked calculated field: OnCalcFields.
                        if let Some(event) = open {
                            let ds = app.find_component(root, &name).unwrap_or(target);
                            ide.with_surface(app, |app, s| s.select_one(app, ds));
                            ide.refresh(app);
                            ide.create_event_handler(app, &event);
                        }
                    });
                });
            }
            super::super::Verb::Data(v) => {
                let (Some(surface), Some(root)) = (self.surface, self.design_root) else {
                    return;
                };
                let (v, me) = (*v, self.me());
                app.defer_until_back(me, move |app| {
                    let note =
                        super::super::data_editors::run_verb(app, surface.id(), root, target, v);
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        ide.refresh(app);
                        ide.call_feature(app, "qbe.open_pending_dataset", &[]);
                        if let Some(n) = note {
                            ide.set_status(app, n);
                        }
                    });
                });
            }
            super::super::Verb::ImageListEditor => {
                // Images with their names, from any picture file; one undo step.
                let (Some(surface), Some(root)) = (self.surface, self.design_root) else {
                    return;
                };
                let me = self.me();
                app.defer_until_back(me, move |app| {
                    super::super::editors2::imagelist::editor_dialog(
                        app,
                        surface.id(),
                        root,
                        target,
                    );
                    let n = app.get::<ImageList>(target).map_or(0, |l| l.count());
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        ide.set_status(app, format!("The image list holds {n} image(s)."));
                        ide.refresh(app);
                    });
                });
            }
            super::super::Verb::Ext(v) if v.is_dialog() => {
                // The newer components' editors (collections, TaskDialog, Chart).
                let (Some(surface), Some(root)) = (self.surface, self.design_root) else {
                    return;
                };
                let (me, v) = (self.me(), v.clone());
                app.defer_until_back(me, move |app| {
                    let msg =
                        super::super::editors2::run_dialog(app, surface.id(), root, target, &v);
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        if let Some(m) = msg {
                            ide.set_status(app, m);
                        }
                        ide.refresh(app);
                    });
                });
            }
            super::super::Verb::TestDialog
                if super::super::editors2::class_of(app, target) == "TaskDialog" =>
            {
                let r = super::super::editors2::taskdialog::test(app, target).unwrap_or_default();
                self.set_status(app, format!("The dialog returned {r}."));
            }
            super::super::Verb::Design(id) => {
                // The component's own verb: it answers with a message, a
                // list to pick from, or properties to set (one undo step).
                let (id, me) = (id.clone(), self.me());
                app.defer_until_back(me, move |app| {
                    let mut choice = String::new();
                    let mut set: Option<Vec<(String, String)>> = None;
                    let mut note = String::new();
                    let mut inform = false;
                    for _ in 0..3 {
                        let reply = app
                            .get_dyn_mut(target)
                            .and_then(|c| c.design_verb(&id, &choice));
                        match reply {
                            None => note = "Nothing to do.".to_string(),
                            Some(ccl::component::DesignVerbReply::Message(m)) => {
                                note = m;
                                inform = true;
                            }
                            Some(ccl::component::DesignVerbReply::Choose { title, items }) => {
                                let shown: Vec<String> =
                                    items.iter().map(|i| i.0.clone()).collect();
                                let picked = super::super::data_editors::pick_from_list(
                                    app, &title, shown, "",
                                );
                                choice = picked
                                    .and_then(|p| items.into_iter().find(|i| i.0 == p))
                                    .map(|i| i.1)
                                    .unwrap_or_default();
                                if choice.is_empty() {
                                    note = "Canceled.".to_string();
                                    break;
                                }
                                continue;
                            }
                            Some(ccl::component::DesignVerbReply::Set { props, message }) => {
                                set = Some(props);
                                note = message;
                            }
                        }
                        break;
                    }
                    if inform {
                        ccl::dialogs::message_dlg_def(
                            app,
                            "Component",
                            &note,
                            ccl::types::MsgDlgType::Information,
                            ccl::types::MsgDlgButtons::of(&[ccl::types::MsgDlgBtn::Ok]),
                            ccl::types::MsgDlgBtn::Ok,
                        );
                    }
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        if let Some(props) = set
                            && let Some(Err(e)) = ide
                                .with_surface(app, |app, s| s.set_properties(app, target, &props))
                        {
                            note = format!("Could not set the properties: {e}");
                        }
                        ide.set_status(app, note);
                        ide.refresh(app);
                    });
                });
            }
            super::super::Verb::ToolbarEditor => {
                let (Some(surface), Some(root)) = (self.surface, self.design_root) else {
                    return;
                };
                let host = self.host;
                app.defer_until_back(self.me(), move |app| {
                    super::super::toolbar_editor::run(app, surface.id(), root, target);
                    if let Some(h) = host
                        && let Some(c) = app.control_mut(h)
                    {
                        c.ctl_mut().invalidate();
                    }
                });
            }
            super::super::Verb::TestDialog => {
                let ran = app
                    .with_taken_as::<OpenDialog, _>(target, |app, d| d.execute(app))
                    .or_else(|| app.with_taken_as::<SaveDialog, _>(target, |app, d| d.execute(app)))
                    .or_else(|| {
                        app.with_taken_as::<ColorDialog, _>(target, |app, d| d.execute(app))
                    });
                self.set_status(
                    app,
                    match ran {
                        Some(true) => "The dialog returned OK.",
                        Some(false) => "The dialog was canceled.",
                        None => "This dialog cannot be tested here.",
                    },
                );
            }
            v => {
                let r = self
                    .with_surface(app, |app, s| s.execute_verb(app, target, v))
                    .unwrap_or(Ok(()));
                if let Err(e) = r {
                    self.set_status(app, e);
                }
            }
        }
        self.refresh(app);
    }
}
