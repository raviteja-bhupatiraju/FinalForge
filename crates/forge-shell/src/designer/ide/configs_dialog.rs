//! Run > Build Configurations: the project's configurations in a list
//! (Debug, Release and custom ones), and the selected one's options on
//! tabbed pages, as Delphi's Project Options show them.  A new
//! configuration starts from the selected one; OK writes the project's
//! `Cargo.toml`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::*;
use crate::designer::configs::{self, BuildConfig, OPTIONS, OptionKind, PAGES};
use ccl::stdctrls::{CheckBox, Label, ListBox};

/// The dialog's state, shared by its controls' handlers.
pub struct State {
    configs: RefCell<Vec<BuildConfig>>,
    selected: Cell<usize>,
    /// Set while the controls are filled in, so that is not an edit.
    loading: Cell<bool>,
}

/// One option's control.
#[derive(Clone, Copy)]
enum Editor {
    Choice(Handle<ComboBox>),
    Flag(Handle<CheckBox>),
    Number(Handle<Edit>),
}

/// The editors of a dialog, and its inherits box and list.
struct Controls {
    list: Handle<ListBox>,
    inherits: Handle<ComboBox>,
    editors: Vec<(&'static configs::OptionDef, Editor)>,
}

impl Controls {
    /// Shows configuration `state.selected`: its effective values.
    fn show(&self, app: &mut App, state: &State) {
        state.loading.set(true);
        let configs = state.configs.borrow();
        let i = state.selected.get().min(configs.len().saturating_sub(1));
        let c = &configs[i];
        app[self.list]
            .items_mut()
            .set_from_vec(configs.iter().map(BuildConfig::display_name).collect());
        app[self.list].set_item_index(i as i32);
        let parents: Vec<String> = configs
            .iter()
            .filter(|p| p.profile != c.profile)
            .map(BuildConfig::display_name)
            .collect();
        let base = matches!(c.profile.as_str(), "dev" | "release");
        {
            let b = &mut app[self.inherits];
            b.items_mut().set_from_vec(if base {
                vec!["(Cargo's defaults)".into()]
            } else {
                parents.clone()
            });
            let at = c
                .inherits
                .as_deref()
                .map(configs::display_name)
                .and_then(|p| parents.iter().position(|n| *n == p))
                .unwrap_or(0);
            b.set_item_index(if base { 0 } else { at as i32 });
            b.ctl.set_enabled(!base);
        }
        for (o, e) in &self.editors {
            let v = configs::effective(&configs, &c.profile, o.key);
            match (*e, o.kind) {
                (Editor::Choice(h), OptionKind::Choice(choices)) => {
                    let at = choices
                        .iter()
                        .position(|(value, _)| *value == v)
                        .unwrap_or(0);
                    app[h].set_item_index(at as i32);
                }
                (Editor::Flag(h), _) => app[h].set_checked(v == "true"),
                (Editor::Number(h), _) => app[h].set_text(v),
                _ => {}
            }
        }
        drop(configs);
        state.loading.set(false);
    }
}

/// Sets `key` of the selected configuration to `value` (TOML text).
pub fn set_value(state: &State, key: &str, value: String) {
    if state.loading.get() {
        return;
    }
    let mut configs = state.configs.borrow_mut();
    let i = state.selected.get();
    if let Some(c) = configs.get_mut(i) {
        c.values.insert(key.to_string(), value);
    }
}

impl Ide {
    /// Run > Build Configurations.
    pub fn build_configurations(&mut self, app: &mut App) {
        let Some(manifest) = self.manifest_path(app) else {
            self.set_status(
                app,
                "Build configurations belong to a project: open or create one first.",
            );
            self.show_build_config(app);
            return;
        };
        // SHELL-23: unsaved edits in an open Cargo.toml tab go to disk first.
        if !self.flush_doc(app, &manifest) {
            return;
        }
        let text = match std::fs::read_to_string(&manifest) {
            Ok(t) => t,
            Err(e) => {
                self.set_status(app, format!("Could not read {}: {e}", manifest.display()));
                return;
            }
        };
        let current = self.build_profile();
        let configs = configs::read_configs(&text);
        let selected = configs
            .iter()
            .position(|c| c.profile == current)
            .unwrap_or(0);
        let Some(result) = build_configurations_dialog(app, configs, selected) else {
            self.show_build_config(app);
            return;
        };
        match configs::write_configs(&text, &result)
            .and_then(|t| ccl::fsutil::write_atomic(&manifest, t).map_err(|e| e.to_string()))
        {
            Ok(()) => {
                self.reload_doc(app, &manifest);
                let still = result.iter().any(|c| c.profile == current);
                self.set_build_config(app, if still { &current } else { "dev" });
                self.set_status(
                    app,
                    format!("Saved the build configurations in {}.", manifest.display()),
                );
            }
            Err(e) => self.set_status(app, format!("Could not save the build configurations: {e}")),
        }
        self.show_build_config(app);
    }
}

/// The dialog itself: the configurations as edited, or `None` when it
/// was canceled.
pub fn build_configurations_dialog(
    app: &mut App,
    configs: Vec<BuildConfig>,
    selected: usize,
) -> Option<Vec<BuildConfig>> {
    let state = Rc::new(State {
        configs: RefCell::new(configs),
        selected: Cell::new(selected),
        loading: Cell::new(false),
    });
    let f = app.create_form::<Form>();
    {
        let form = &mut app[f];
        form.form.set_caption("Build Configurations");
        form.form.ctl.set_size(640, 420);
        form.form.set_position(Position::MainFormCenter);
        form.form.set_border_style(FormBorderStyle::Dialog);
    }
    let me = f.id();
    let panel = |app: &mut App, parent: ComponentId, align: Align, size: i32| {
        let p = app.create_control::<Panel>(Some(me), parent);
        let pc = &mut app[p];
        pc.ctl.set_align(align);
        if matches!(align, Align::Left | Align::Right) {
            pc.ctl.set_width(size);
        } else {
            pc.ctl.set_height(size);
        }
        pc.bevel_outer = BevelKind::None;
        p
    };
    let label = |app: &mut App, parent: ComponentId, text: &str, x: i32, y: i32| {
        let l = app.create_control::<Label>(Some(me), parent);
        app[l].set_caption(text);
        app[l].ctl.set_position(x, y);
    };
    let button = |app: &mut App, parent: ComponentId, text: &str, x: i32, y: i32| {
        let b = app.create_control::<Button>(Some(me), parent);
        app[b].ctl.set_caption(text);
        app[b].ctl.set_bounds(x, y, 90, 26);
        b
    };

    // Bottom: OK and Cancel.
    let bottom = panel(app, me, Align::Bottom, 44);
    let ok = button(app, bottom.id(), "OK", 440, 9);
    let cancel = button(app, bottom.id(), "Cancel", 538, 9);
    app[ok].modal_result = ModalResult::Ok;
    app[ok].default = true;
    app[cancel].modal_result = ModalResult::Cancel;
    app[cancel].cancel = true;
    app[ok]
        .ctl
        .set_anchors(Anchors::of(&[AnchorKind::Right, AnchorKind::Top]));
    app[cancel]
        .ctl
        .set_anchors(Anchors::of(&[AnchorKind::Right, AnchorKind::Top]));

    // Left: the configurations, New and Delete.
    let left = panel(app, me, Align::Left, 190);
    label(app, left.id(), "Configurations:", 10, 10);
    let list = app.create_control::<ListBox>(Some(me), left.id());
    app[list].ctl.set_bounds(10, 30, 170, 270);
    app[list].ctl.set_anchors(Anchors::of(&[
        AnchorKind::Left,
        AnchorKind::Top,
        AnchorKind::Right,
        AnchorKind::Bottom,
    ]));
    use super::iconbar::{self, tool};
    let list_bar = iconbar::icon_bar(
        app,
        me,
        left.id(),
        "CfgDlg",
        vec![
            tool(
                "new",
                "plus",
                "New Configuration",
                "",
                "add a build configuration that inherits from the selected one",
            ),
            tool(
                "delete",
                "trash",
                "Delete Configuration",
                "",
                "remove the selected custom configuration",
            ),
        ],
    );
    list_bar.place(app, Rect::bounds(10, 306, list_bar.width, 30));
    app[list_bar.bar.typed::<ccl::comctrls::ToolBar>()]
        .ctl
        .set_anchors(Anchors::of(&[AnchorKind::Left, AnchorKind::Bottom]));

    // Right: what the configuration inherits, then the option pages.
    let right = app.create_control::<Panel>(Some(me), me);
    app[right].ctl.set_align(Align::Client);
    app[right].bevel_outer = BevelKind::None;
    let top = panel(app, right.id(), Align::Top, 40);
    label(app, top.id(), "Inherits from:", 10, 14);
    let inherits = app.create_control::<ComboBox>(Some(me), top.id());
    app[inherits].set_style(ComboBoxStyle::DropDownList);
    app[inherits].ctl.set_bounds(110, 10, 200, 23);
    app[inherits]
        .ctl
        .set_hint("A configuration starts from what this one sets; its own options override it.");
    app[inherits].ctl.set_show_hint(true);
    let pages = app.create_control::<PageControl>(Some(me), right.id());
    app[pages].ctl.set_align(Align::Client);
    let mut editors = Vec::new();
    for page in PAGES {
        let sheet = app.create_control::<TabSheet>(Some(me), pages.id());
        app[sheet].set_caption(*page);
        for (row, o) in OPTIONS.iter().filter(|o| o.page == *page).enumerate() {
            let y = 16 + row as i32 * 34;
            let editor = match o.kind {
                OptionKind::Choice(choices) => {
                    label(app, sheet.id(), o.label, 12, y + 4);
                    let c = app.create_control::<ComboBox>(Some(me), sheet.id());
                    app[c].set_style(ComboBoxStyle::DropDownList);
                    app[c]
                        .items_mut()
                        .set_from_vec(choices.iter().map(|(_, l)| l.to_string()).collect());
                    app[c].ctl.set_bounds(170, y, 240, 23);
                    Editor::Choice(c)
                }
                OptionKind::Flag => {
                    let c = app.create_control::<CheckBox>(Some(me), sheet.id());
                    app[c].set_caption(o.label);
                    app[c].ctl.set_bounds(12, y + 2, 300, 20);
                    Editor::Flag(c)
                }
                OptionKind::Number => {
                    label(app, sheet.id(), o.label, 12, y + 4);
                    let c = app.create_control::<Edit>(Some(me), sheet.id());
                    app[c].ctl.set_bounds(170, y, 80, 23);
                    Editor::Number(c)
                }
            };
            let id = match editor {
                Editor::Choice(h) => h.id(),
                Editor::Flag(h) => h.id(),
                Editor::Number(h) => h.id(),
            };
            if let Some(c) = app.control_mut(id) {
                c.ctl_mut().set_hint(o.hint);
                c.ctl_mut().set_show_hint(true);
            }
            editors.push((o, editor));
        }
    }
    let controls = Rc::new(Controls {
        list,
        inherits,
        editors,
    });

    // Edits go into the selected configuration.
    for (o, e) in controls.editors.iter().copied() {
        let state = state.clone();
        match (e, o.kind) {
            (Editor::Choice(h), OptionKind::Choice(choices)) => {
                app[h].on_select.set(move |_, sender, _| {
                    let i = sender
                        .downcast_ref::<ComboBox>()
                        .map_or(-1, |c| c.item_index());
                    if let Some((value, _)) = usize::try_from(i).ok().and_then(|i| choices.get(i)) {
                        set_value(&state, o.key, value.to_string());
                    }
                });
            }
            (Editor::Flag(h), _) => {
                app[h].on_change.set(move |_, sender, _| {
                    let on = sender
                        .downcast_ref::<CheckBox>()
                        .is_some_and(CheckBox::checked);
                    set_value(&state, o.key, on.to_string());
                });
            }
            (Editor::Number(h), _) => {
                app[h].on_change.set(move |_, sender, _| {
                    if let Some(n) = sender
                        .downcast_ref::<Edit>()
                        .and_then(|e| e.text().trim().parse::<u32>().ok())
                    {
                        set_value(&state, o.key, n.to_string());
                    }
                });
            }
            _ => {}
        }
    }
    {
        let (state, controls) = (state.clone(), controls.clone());
        app[inherits].on_select.set(move |app, sender, _| {
            if state.loading.get() {
                return;
            }
            let name = sender
                .downcast_ref::<ComboBox>()
                .and_then(|c| c.selected_text())
                .unwrap_or_default()
                .to_string();
            if let Some(c) = state.configs.borrow_mut().get_mut(state.selected.get()) {
                c.inherits = Some(configs::profile_of(&name));
            }
            // The inherited values change with it.
            let sid = sender.base().id();
            let (state, controls) = (state.clone(), controls.clone());
            app.defer_until_back(sid, move |app| controls.show(app, &state));
        });
    }
    {
        let (state, controls) = (state.clone(), controls.clone());
        app[list].on_selection_change.set(move |app, sender, _| {
            if state.loading.get() {
                return;
            }
            let i = sender
                .downcast_ref::<ListBox>()
                .map_or(-1, |l| l.item_index());
            if let Ok(i) = usize::try_from(i) {
                state.selected.set(i);
                let (state, controls) = (state.clone(), controls.clone());
                app.defer_until_back(sender.base().id(), move |app| controls.show(app, &state));
            }
        });
    }
    {
        let (state, controls) = (state.clone(), controls.clone());
        list_bar.on(app, "new", move |app| {
            let from = state.configs.borrow()[state.selected.get()].profile.clone();
            let Some(name) = input_dialog(
                app,
                "New Configuration",
                &format!(
                    "Name of the configuration (it starts from {}):",
                    configs::display_name(&from)
                ),
                "",
            ) else {
                return;
            };
            let name = name.trim().to_string();
            if let Some(why) = configs::invalid_name(&state.configs.borrow(), &name) {
                app.message_dlg(
                    "Build Configurations",
                    &why,
                    MsgDlgType::Warning,
                    MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
                );
                return;
            }
            let mut configs = state.configs.borrow_mut();
            configs.push(BuildConfig {
                profile: name,
                inherits: Some(from),
                ..Default::default()
            });
            state.selected.set(configs.len() - 1);
            drop(configs);
            controls.show(app, &state);
        });
    }
    {
        let (state, controls) = (state.clone(), controls.clone());
        list_bar.on(app, "delete", move |app| {
            let i = state.selected.get();
            let profile = state.configs.borrow()[i].profile.clone();
            if matches!(profile.as_str(), "dev" | "release") {
                app.message_dlg(
                    "Build Configurations",
                    "Debug and Release are Cargo's own; only custom configurations can be deleted.",
                    MsgDlgType::Information,
                    MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
                );
                return;
            }
            let mut configs = state.configs.borrow_mut();
            configs.remove(i);
            // Configurations that inherited from it now inherit from its parent.
            let parent = configs
                .iter()
                .find(|c| c.profile == profile)
                .and_then(|c| c.inherits.clone());
            for c in configs
                .iter_mut()
                .filter(|c| c.inherits.as_deref() == Some(profile.as_str()))
            {
                c.inherits = parent.clone().or_else(|| Some("release".into()));
            }
            state.selected.set(i.saturating_sub(1));
            drop(configs);
            controls.show(app, &state);
        });
    }
    controls.show(app, &state);
    app.sync();
    let r = app.show_modal(me);
    app.destroy(f);
    (r == ModalResult::Ok).then(|| state.configs.take())
}
