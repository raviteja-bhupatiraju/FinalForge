//! Tools > Options > Keyboard: the key profile of each layer (IDE and
//! editor: Delphi, Eclipse, IntelliJ IDEA, VS Code, Visual Studio or the
//! user's own), the commands with their keys (searchable, editable), and
//! the profiles' Save As, Rename, Delete, Import and Export.  The page
//! works on a copy of the profiles; OK hands it to
//! [`Ide::set_key_profiles`].  Editing a key of a built-in profile makes a
//! user profile ("Custom") of what both layers give.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use super::features::{OptionsPageBuilder, Width};
use super::keymap::{CommandInfo, command_key};
use super::*;
use crate::keys::{self, KeyProfiles, Layer};
use ccl::stdctrls::Label;

/// A second key pressed this soon after the first makes a chord.
const CHORD_PAUSE: Duration = Duration::from_millis(1200);

/// What the page edits.
pub struct KeyboardPage {
    /// The profiles as edited (OK takes them).
    pub profiles: KeyProfiles,
    /// Each command once: `(settings key, name, default key)`.
    rows: Vec<(String, String, ShortCut)>,
    /// The rows the filter shows (indexes into `rows`).
    shown: Vec<usize>,
    /// The key in the key box, and when its first stroke was pressed.
    pending: ShortCut,
    pending_at: Option<Instant>,
}

impl KeyboardPage {
    fn key(&self, i: usize) -> ShortCut {
        let (k, _, d) = &self.rows[i];
        self.profiles.key(k, *d)
    }

    /// The conflicts within each layer: `"key is used by a and b"`.
    fn conflicts(&self) -> Vec<String> {
        let mut out = Vec::new();
        for layer in [Layer::Ide, Layer::Editor] {
            let keys: Vec<(String, ShortCut)> = (0..self.rows.len())
                .filter(|i| Layer::of(&self.rows[*i].0) == layer)
                .map(|i| (self.rows[i].1.clone(), self.key(i)))
                .collect();
            for (k, names) in keys::conflicts(&keys) {
                out.push(format!(
                    "{k} is used by {} ({} keys): only the first runs.",
                    names.join(" and "),
                    layer.name()
                ));
            }
        }
        out
    }
}

/// One row of the list.
pub fn row_text(name: &str, layer: Layer, sc: ShortCut) -> String {
    let tag = if layer == Layer::Editor {
        "  \u{00b7} editor"
    } else {
        ""
    };
    if sc.key.is_none() {
        format!("{name}{tag}")
    } else {
        format!("{name}{tag}    [{sc}]")
    }
}

/// Builds the page on `p`: `commands` with their default keys, `profiles`
/// as they are now.  OK reads the result's `profiles`.
pub fn keyboard_page(
    app: &mut App,
    p: &mut OptionsPageBuilder,
    commands: &[CommandInfo],
    profiles: KeyProfiles,
) -> Rc<RefCell<KeyboardPage>> {
    let mut rows: Vec<(String, String, ShortCut)> = Vec::new();
    for c in commands {
        let k = command_key(c.cmd);
        if !rows.iter().any(|(x, _, _)| *x == k) {
            rows.push((k, c.name.clone(), c.default));
        }
    }
    let state = Rc::new(RefCell::new(KeyboardPage {
        profiles,
        rows,
        shown: Vec::new(),
        pending: ShortCut::none(),
        pending_at: None,
    }));

    p.group(app, "Profiles");
    let ide_combo = p.combo(app, "&IDE profile:", Vec::new(), -1, Width::Fixed(220));
    let editor_combo = p.combo(app, "&Editor profile:", Vec::new(), -1, Width::Fixed(220));
    p.note(app, "The IDE profile gives the menus' keys (build, run, debug, designer, windows); the editor profile the editing and code navigation keys, which win while a code editor has the focus.");
    let pbar = {
        use super::iconbar::{SEP, tool};
        p.icon_bar(
            app,
            "KeyProfiles",
            vec![
                tool(
                    "saveas",
                    "save-all",
                    "Save As...",
                    "",
                    "save the keys as a new profile",
                ),
                tool(
                    "rename",
                    "pencil",
                    "Rename...",
                    "",
                    "rename the profile in use",
                ),
                tool("delete", "trash", "Delete", "", "delete the profile in use"),
                SEP,
                tool(
                    "import",
                    "file-down",
                    "Import...",
                    "",
                    "read a profile from a .keys file",
                ),
                tool(
                    "export",
                    "file-up",
                    "Export...",
                    "",
                    "write the profile to a .keys file",
                ),
            ],
        )
    };

    p.group(app, "Keys");
    let filter = p.search(app, "&Search:", "A command's name or key", Width::Fill);
    let list = p.create::<ListBox>(app);
    p.grow(list.id(), 160);
    let key_box = p.edit(app, "&Key (press it):", "", Width::Fixed(170));
    app[key_box].ctl.set_hint("Press the key combination (a second one at once makes a chord: Ctrl+K Ctrl+C); Backspace alone clears it");
    app[key_box].ctl.set_show_hint(true);
    let assign = p.button_beside(app, "Assi&gn");
    let clear = p.button_beside(app, "C&lear");
    let reset = p.button_beside(app, "&Reset");
    let note: Handle<Label> = p.note(app, "");
    let layout = p.layout();

    // The profile lists, the command list and the note.
    let fill = {
        let (state, layout) = (state.clone(), layout.clone());
        Rc::new(move |app: &mut App| {
            let mut st = state.borrow_mut();
            let names = st.profiles.names();
            let (ide, editor) = (
                st.profiles.active(Layer::Ide),
                st.profiles.active(Layer::Editor),
            );
            for (combo, active) in [(ide_combo, ide), (editor_combo, editor)] {
                if app[combo].items().to_vec() != names {
                    app[combo].items_mut().set_from_vec(names.clone());
                }
                let at = names
                    .iter()
                    .position(|n| *n == active)
                    .map_or(-1, |i| i as i32);
                if app[combo].item_index() != at {
                    app[combo].set_item_index(at);
                }
            }
            let q = app[filter].text().to_lowercase();
            let shown: Vec<usize> = (0..st.rows.len())
                .filter(|i| {
                    q.is_empty()
                        || st.rows[*i].1.to_lowercase().contains(&q)
                        || st.key(*i).to_string().to_lowercase().contains(&q)
                })
                .collect();
            let lines: Vec<String> = shown
                .iter()
                .map(|i| row_text(&st.rows[*i].1, Layer::of(&st.rows[*i].0), st.key(*i)))
                .collect();
            let at = app[list].item_index();
            app[list].items_mut().set_from_vec(lines);
            if at >= 0 && (at as usize) < shown.len() {
                app[list].set_item_index(at);
            }
            st.shown = shown;
            let text = st.conflicts().first().cloned().unwrap_or_default();
            drop(st);
            if app[note].caption() != text {
                app[note].set_caption(text);
                layout.relayout(app);
            }
        })
    };
    let selected = {
        let state = state.clone();
        move |app: &App| {
            usize::try_from(app[list].item_index())
                .ok()
                .and_then(|i| state.borrow().shown.get(i).copied())
        }
    };
    let status = {
        let layout = layout.clone();
        Rc::new(move |app: &mut App, text: &str| {
            app[note].set_caption(text);
            layout.relayout(app);
        })
    };

    for (combo, layer) in [(ide_combo, Layer::Ide), (editor_combo, Layer::Editor)] {
        let (state, fill) = (state.clone(), fill.clone());
        app[combo].on_select.set(move |app, sender, _| {
            let Some(name) = sender
                .downcast_ref::<ComboBox>()
                .and_then(|c| c.selected_text())
                .map(str::to_string)
            else {
                return;
            };
            {
                let mut st = state.borrow_mut();
                match layer {
                    Layer::Ide => st.profiles.ide = name,
                    Layer::Editor => st.profiles.editor = name,
                }
            }
            let fill = fill.clone();
            app.defer_until_back(sender.base().id(), move |app| fill(app));
        });
    }
    {
        let fill = fill.clone();
        app[filter].on_change.set(move |app, sender, _| {
            let fill = fill.clone();
            app.defer_until_back(sender.base().id(), move |app| fill(app));
        });
    }
    {
        let (state, selected) = (state.clone(), selected.clone());
        let show = Rc::new(move |app: &mut App| {
            if let Some(i) = selected(app) {
                let mut st = state.borrow_mut();
                let sc = st.key(i);
                st.pending = sc;
                st.pending_at = None;
                let layer = Layer::of(&st.rows[i].0);
                drop(st);
                app[key_box].set_text(sc.to_string());
                let profile = state.borrow().profiles.active(layer);
                app[note].set_caption(format!("{} key, from the {profile} profile.", layer.name()));
            }
        });
        app[list].on_selection_change.set(move |app, sender, _| {
            let show = show.clone();
            app.defer_until_back(sender.base().id(), move |app| show(app));
        });
    }
    {
        let state = state.clone();
        let typed = state.clone();
        // The key box is the sender here (taken out of the app).
        let show = |sender: &mut dyn ccl::component::Component, sc: ShortCut| {
            if let Some(e) = sender.downcast_mut::<Edit>() {
                e.set_text(sc.to_string());
            }
        };
        app[key_box].ctl.on_key_down.set(move |_, sender, args| {
            let Some(k) = args.key else { return };
            // Tab and Shift+Tab still move on; Backspace alone clears.
            if k == VirtualKey::TAB
                && !args.shift.contains(ShiftKey::Ctrl)
                && !args.shift.contains(ShiftKey::Alt)
            {
                return;
            }
            let mut st = state.borrow_mut();
            let sc = if k == VirtualKey::BACK && args.shift.is_empty() {
                Some(ShortCut::none())
            } else {
                super::options::pressed_shortcut(k, args.shift)
            };
            if let Some(sc) = sc {
                let chord = st.pending_at.is_some_and(|t| t.elapsed() < CHORD_PAUSE)
                    && st.pending.key.is_some()
                    && !st.pending.is_chord()
                    && sc.key.is_some();
                st.pending = if chord {
                    ShortCut::chord(st.pending, sc)
                } else {
                    sc
                };
                st.pending_at = (!chord && sc.key.is_some()).then(Instant::now);
                show(sender, st.pending);
            }
            args.key = None;
        });
        // The box shows the key, not what was typed.
        app[key_box].ctl.on_key_press.set(move |_, sender, args| {
            args.ch = None;
            let sc = typed.borrow().pending;
            show(sender, sc);
        });
    }
    // Sets the selected command's key (`None`: its base profile's).
    let set_key = {
        let (state, fill, selected) = (state.clone(), fill.clone(), selected.clone());
        Rc::new(move |app: &mut App, sc: Option<ShortCut>| {
            let Some(i) = selected(app) else { return };
            {
                let mut st = state.borrow_mut();
                let (k, _, d) = st.rows[i].clone();
                match sc {
                    Some(sc) => {
                        st.profiles.set_key(&k, sc, d);
                    }
                    None => {
                        let active = st.profiles.active(Layer::of(&k));
                        if let Some(p) = st.profiles.custom.iter_mut().find(|p| p.name == active) {
                            p.remove(&k);
                        }
                    }
                }
                let sc = st.key(i);
                st.pending = sc;
                drop(st);
                app[key_box].set_text(sc.to_string());
            }
            fill(app);
        })
    };
    {
        let (set_key, state) = (set_key.clone(), state.clone());
        app[assign].ctl.on_click.set(move |app, _, _| {
            let sc = state.borrow().pending;
            set_key(app, Some(sc));
        });
    }
    {
        let set_key = set_key.clone();
        app[clear]
            .ctl
            .on_click
            .set(move |app, _, _| set_key(app, Some(ShortCut::none())));
    }
    {
        let set_key = set_key.clone();
        app[reset]
            .ctl
            .on_click
            .set(move |app, _, _| set_key(app, None));
    }

    // The user profile the buttons act on: the IDE layer's, else the
    // editor's.
    let target = {
        let state = state.clone();
        move || {
            let st = state.borrow();
            [Layer::Ide, Layer::Editor]
                .into_iter()
                .map(|l| st.profiles.active(l))
                .find(|n| st.profiles.get(n).is_some_and(|p| !p.builtin))
        }
    };
    {
        let (state, fill) = (state.clone(), fill.clone());
        pbar.on(app, "saveas", move |app| {
            let suggestion = state.borrow().profiles.unique_name("My Keys");
            let Some(name) = input_dialog(
                app,
                "Save Key Profile As",
                "Name of the new profile (both layers' keys as they are now):",
                &suggestion,
            ) else {
                return;
            };
            let name = name.trim().to_string();
            if name.is_empty() {
                return;
            }
            {
                let mut st = state.borrow_mut();
                let p = st.profiles.snapshot(&name);
                st.profiles.add_and_use(p);
            }
            fill(app);
        });
    }
    {
        let (state, fill, target, status) =
            (state.clone(), fill.clone(), target.clone(), status.clone());
        pbar.on(app, "rename", move |app| {
            let Some(old) = target() else {
                return status(
                    app,
                    "The built-in profiles cannot be renamed: Save As makes a copy.",
                );
            };
            let Some(new) = input_dialog(app, "Rename Key Profile", "New name:", &old) else {
                return;
            };
            let r = state.borrow_mut().profiles.rename(&old, &new);
            match r {
                Ok(()) => fill(app),
                Err(e) => status(app, &e),
            }
        });
    }
    {
        let (state, fill, target, status) =
            (state.clone(), fill.clone(), target.clone(), status.clone());
        pbar.on(app, "delete", move |app| {
            let Some(name) = target() else {
                return status(app, "The built-in profiles cannot be deleted.");
            };
            if app.message_dlg(
                "Delete Key Profile",
                &format!("Delete the key profile {name}?"),
                MsgDlgType::Confirmation,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
            ) != ModalResult::Yes
            {
                return;
            }
            let _ = state.borrow_mut().profiles.delete(&name);
            fill(app);
        });
    }
    {
        let (state, fill, status) = (state.clone(), fill.clone(), status.clone());
        pbar.on(app, "import", move |app| {
            let dlg = app.create::<ccl::dialogs::OpenDialog>(None);
            {
                let d = &mut app[dlg].dlg;
                d.title = "Import Key Profile".into();
                d.filter = "Key profiles (*.keys)|*.keys|All files (*.*)|*.*".into();
            }
            let chosen = app
                .with_taken_as::<ccl::dialogs::OpenDialog, _>(dlg, |app, d| {
                    d.execute(app).then(|| d.dlg.file_name.clone())
                })
                .flatten();
            app.destroy(dlg);
            let Some(path) = chosen.map(std::path::PathBuf::from) else {
                return;
            };
            let text = match std::fs::read_to_string(&path) {
                Ok(t) => t,
                Err(e) => return status(app, &format!("Could not read {}: {e}", path.display())),
            };
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "Imported".into());
            let r = {
                let mut st = state.borrow_mut();
                st.profiles.import(&text, &stem).inspect(|name| {
                    st.profiles.ide = name.clone();
                    st.profiles.editor = name.clone();
                })
            };
            match r {
                Ok(name) => {
                    fill(app);
                    status(
                        app,
                        &format!("Imported the profile {name}; both layers use it."),
                    );
                }
                Err(e) => status(app, &e),
            }
        });
    }
    {
        let (state, status) = (state.clone(), status.clone());
        pbar.on(app, "export", move |app| {
            let profile = {
                let st = state.borrow();
                let (ide, editor) = (
                    st.profiles.active(Layer::Ide),
                    st.profiles.active(Layer::Editor),
                );
                st.profiles.snapshot(&if ide == editor {
                    ide
                } else {
                    format!("{ide} + {editor}")
                })
            };
            let dlg = app.create::<ccl::dialogs::SaveDialog>(None);
            {
                let d = &mut app[dlg].dlg;
                d.title = "Export Key Profile".into();
                d.filter = "Key profiles (*.keys)|*.keys".into();
                d.default_ext = "keys".into();
                d.file_name = keys::file_name(&profile.name);
            }
            let chosen = app
                .with_taken_as::<ccl::dialogs::SaveDialog, _>(dlg, |app, d| {
                    d.execute(app).then(|| d.dlg.file_name.clone())
                })
                .flatten();
            app.destroy(dlg);
            let Some(path) = chosen else { return };
            match std::fs::write(&path, profile.to_text()) {
                Ok(()) => status(app, &format!("Exported the keys to {path}.")),
                Err(e) => status(app, &format!("Could not write {path}: {e}")),
            }
        });
    }
    fill(app);
    app[list].set_item_index(0);
    state
}
