//! Run > Edit Configurations: the project's run configurations in a list
//! (New, Copy, Delete), the selected one's settings beside it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::*;
use ccl::stdctrls::{CheckBox, Label};

pub struct State {
    configs: RefCell<Vec<RunConfig>>,
    selected: Cell<usize>,
    loading: Cell<bool>,
}

#[derive(Clone, Copy)]
struct Controls {
    title: Handle<Label>,
    list: Handle<ListBox>,
    name: Handle<Edit>,
    program: Handle<Edit>,
    args: Handle<Edit>,
    cwd: Handle<Edit>,
    env: Handle<Memo>,
    profile: Handle<ComboBox>,
    what: Handle<ComboBox>,
    features: Handle<Edit>,
    no_default: Handle<CheckBox>,
    target: Handle<Edit>,
    build: Handle<CheckBox>,
    console: Handle<ComboBox>,
    active: Handle<CheckBox>,
    before: Handle<Edit>,
    compound: Handle<Edit>,
}

/// The `what` box's items: the project's program, then binaries and
/// examples.
pub fn what_items(bins: &[String], examples: &[String]) -> Vec<String> {
    std::iter::once("(the project's program)".to_string())
        .chain(bins.iter().map(|b| format!("bin: {b}")))
        .chain(examples.iter().map(|e| format!("example: {e}")))
        .collect()
}

pub fn profile_items(profiles: &[String]) -> Vec<String> {
    std::iter::once("(the status bar's)".to_string())
        .chain(
            profiles
                .iter()
                .map(|p| crate::designer::configs::display_name(p)),
        )
        .collect()
}

impl Controls {
    fn show(
        &self,
        app: &mut App,
        state: &State,
        profiles: &[String],
        whats: &[String],
        active: &str,
    ) {
        state.loading.set(true);
        let configs = state.configs.borrow();
        app[self.list]
            .items_mut()
            .set_from_vec(configs.iter().map(|c| c.name.clone()).collect());
        let empty = configs.is_empty();
        app[self.title].set_caption(if empty {
            "None yet: click + below to add one."
        } else {
            "Configurations:"
        });
        for id in [
            self.name.id(),
            self.program.id(),
            self.args.id(),
            self.cwd.id(),
            self.env.id(),
            self.profile.id(),
            self.what.id(),
            self.features.id(),
            self.no_default.id(),
            self.target.id(),
            self.build.id(),
            self.console.id(),
            self.active.id(),
            self.before.id(),
            self.compound.id(),
        ] {
            if let Some(c) = app.control_mut(id) {
                c.ctl_mut().set_enabled(!empty);
            }
        }
        if let Some(c) = configs.get(state.selected.get().min(configs.len().saturating_sub(1))) {
            app[self.list].set_item_index(state.selected.get() as i32);
            app[self.name].set_text(&c.name);
            app[self.program].set_text(&c.program);
            app[self.args].set_text(&c.args);
            app[self.cwd].set_text(&c.cwd);
            app[self.env].set_text(&crate::workflow::env_text(&c.env));
            let p = profiles
                .iter()
                .position(|p| *p == c.profile)
                .map_or(0, |i| i + 1);
            app[self.profile].set_item_index(p as i32);
            let w = if !c.example.is_empty() {
                format!("example: {}", c.example)
            } else if !c.bin.is_empty() {
                format!("bin: {}", c.bin)
            } else {
                String::new()
            };
            let wi = whats.iter().position(|x| *x == w).unwrap_or(0);
            app[self.what].set_item_index(wi as i32);
            app[self.features].set_text(&c.features);
            app[self.no_default].set_checked(c.no_default_features);
            app[self.target].set_text(&c.target);
            app[self.build].set_checked(c.build);
            app[self.console].set_item_index(if c.console == Console::Terminal { 1 } else { 0 });
            app[self.active].set_checked(c.name == active);
            app[self.before].set_text(c.before.join(", "));
            app[self.compound].set_text(c.compound.join(", "));
        }
        drop(configs);
        state.loading.set(false);
    }
}

pub fn edit(state: &State, f: impl FnOnce(&mut RunConfig)) {
    if state.loading.get() {
        return;
    }
    if let Some(c) = state.configs.borrow_mut().get_mut(state.selected.get()) {
        f(c);
    }
}

/// The dialog: the configurations as edited and the one ticked "active"
/// (`None` when it was canceled).
pub fn edit_configurations(
    app: &mut App,
    configs: Vec<RunConfig>,
    selected: usize,
    profiles: &[String],
    bins: &[String],
    examples: &[String],
    cargo: bool,
) -> Option<(Vec<RunConfig>, Option<String>)> {
    let first_active = configs
        .get(selected)
        .map(|c| c.name.clone())
        .unwrap_or_default();
    let state = Rc::new(State {
        configs: RefCell::new(configs),
        selected: Cell::new(selected),
        loading: Cell::new(false),
    });
    let active = Rc::new(RefCell::new(first_active));
    let profiles: Rc<Vec<String>> = Rc::new(profiles.to_vec());
    let whats: Rc<Vec<String>> = Rc::new(what_items(bins, examples));
    let f = app.create_form::<Form>();
    {
        let form = &mut app[f];
        form.form.set_caption("Run Configurations");
        form.form.ctl.set_size(720, 600);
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
    let button = |app: &mut App, parent: ComponentId, text: &str, x: i32, y: i32, w: i32| {
        let b = app.create_control::<Button>(Some(me), parent);
        app[b].ctl.set_caption(text);
        app[b].ctl.set_bounds(x, y, w, 26);
        b
    };
    let bottom = panel(app, me, Align::Bottom, 44);
    label(
        app,
        bottom.id(),
        "Saved in the project's .rust-studio/run.toml.",
        12,
        14,
    );
    let ok = button(app, bottom.id(), "OK", 520, 9, 90);
    let cancel = button(app, bottom.id(), "Cancel", 618, 9, 90);
    app[ok].modal_result = ModalResult::Ok;
    app[ok].default = true;
    app[cancel].modal_result = ModalResult::Cancel;
    app[cancel].cancel = true;

    let left = panel(app, me, Align::Left, 200);
    let title = app.create_control::<Label>(Some(me), left.id());
    app[title].set_caption("Configurations:");
    app[title].ctl.set_position(10, 10);
    let list = app.create_control::<ListBox>(Some(me), left.id());
    app[list].ctl.set_bounds(10, 30, 180, 360);
    use crate::designer::ide::iconbar::{self, tool};
    let list_bar = iconbar::icon_bar(
        app,
        me,
        left.id(),
        "RunCfg",
        vec![
            tool("new", "plus", "New", "", "add a run configuration"),
            tool(
                "copy",
                "copy",
                "Copy",
                "",
                "duplicate the selected configuration",
            ),
            tool(
                "delete",
                "trash",
                "Delete",
                "",
                "remove the selected configuration",
            ),
        ],
    );
    list_bar.place(app, Rect::bounds(10, 396, list_bar.width, 30));

    let right = app.create_control::<Panel>(Some(me), me);
    app[right].ctl.set_align(Align::Client);
    app[right].bevel_outer = BevelKind::None;
    let r = right.id();
    let (lx, cx, w) = (12, 160, 330);
    let mut y = 12;
    let mut row = |app: &mut App, text: &str, hint: &str| -> Handle<Edit> {
        label(app, r, text, lx, y + 4);
        let e = app.create_control::<Edit>(Some(me), r);
        app[e].ctl.set_bounds(cx, y, w, 23);
        app[e].ctl.set_hint(hint);
        app[e].ctl.set_show_hint(true);
        y += 32;
        e
    };
    let name = row(app, "Name:", "What the status bar's box shows");
    let program = row(
        app,
        "Program:",
        "Empty: the program the build makes. Or a path (relative to the project) to run instead",
    );
    let args = row(
        app,
        "Arguments:",
        "The program's command-line arguments (quote ones with spaces)",
    );
    let cwd = row(
        app,
        "Working folder:",
        "Relative to the project; empty: the project folder",
    );
    label(app, r, "Environment:", lx, y + 4);
    let env = app.create_control::<Memo>(Some(me), r);
    app[env].ctl.set_bounds(cx, y, w, 60);
    app[env]
        .ctl
        .set_hint("One NAME=value per line (RUST_LOG=debug)");
    app[env].ctl.set_show_hint(true);
    y += 70;
    let combo = |app: &mut App, text: &str, items: Vec<String>, y: i32, hint: &str| {
        label(app, r, text, lx, y + 4);
        let c = app.create_control::<ComboBox>(Some(me), r);
        app[c].set_style(ComboBoxStyle::DropDownList);
        app[c].items_mut().set_from_vec(items);
        app[c].ctl.set_bounds(cx, y, w, 23);
        app[c].ctl.set_hint(hint);
        app[c].ctl.set_show_hint(true);
        c
    };
    let profile = combo(
        app,
        "Build configuration:",
        profile_items(&profiles),
        y,
        "Debug, Release or a custom profile (Run > Build Configurations); choosing this configuration selects it in the status bar",
    );
    y += 32;
    let what = combo(
        app,
        if cargo {
            "Binary or example:"
        } else {
            "Program to build:"
        },
        whats.to_vec(),
        y,
        "Which binary target or example cargo builds and runs",
    );
    app[what].ctl.set_enabled(cargo);
    y += 32;
    label(app, r, "Features:", lx, y + 4);
    let features = app.create_control::<Edit>(Some(me), r);
    app[features].ctl.set_bounds(cx, y, 170, 23);
    app[features]
        .ctl
        .set_hint("Cargo features to turn on, space or comma separated");
    app[features].ctl.set_show_hint(true);
    let no_default = app.create_control::<CheckBox>(Some(me), r);
    app[no_default].set_caption("No default features");
    app[no_default].ctl.set_bounds(cx + 180, y + 2, 160, 20);
    y += 32;
    label(app, r, "Target triple:", lx, y + 4);
    let target = app.create_control::<Edit>(Some(me), r);
    app[target].ctl.set_bounds(cx, y, w, 23);
    app[target].ctl.set_hint(
        "Cross-compile for this target (rustup target add it first); empty: this computer",
    );
    app[target].ctl.set_show_hint(true);
    if !cargo {
        app[features].ctl.set_enabled(false);
        app[no_default].ctl.set_enabled(false);
        app[target].ctl.set_enabled(false);
    }
    y += 34;
    let build = app.create_control::<CheckBox>(Some(me), r);
    app[build].set_caption("Before launch: build");
    app[build].ctl.set_bounds(lx, y, 200, 20);
    let console = combo(
        app,
        "Run in:",
        vec![
            "The Output pane".into(),
            "A terminal (the program can read input)".into(),
        ],
        y + 28,
        "Where the program's output goes",
    );
    y += 64;
    label(app, r, "Before launch:", lx, y + 4);
    let before = app.create_control::<Edit>(Some(me), r);
    app[before].ctl.set_bounds(cx, y, w, 23);
    app[before].ctl.set_hint(
        "Steps that run first, in order, comma separated: task:<name> runs a task, config:<name> builds another configuration. A failing step stops the launch",
    );
    app[before].ctl.set_show_hint(true);
    y += 32;
    label(app, r, "Compound of:", lx, y + 4);
    let compound = app.create_control::<Edit>(Some(me), r);
    app[compound].ctl.set_bounds(cx, y, w, 23);
    app[compound].ctl.set_hint(
        "Names of configurations this one starts together, comma separated (empty: an ordinary configuration). Ctrl+F2 stops them all",
    );
    app[compound].ctl.set_show_hint(true);
    y += 36;
    let active_box = app.create_control::<CheckBox>(Some(me), r);
    app[active_box].set_caption("Active: F9 runs this configuration");
    app[active_box].ctl.set_bounds(lx, y, 300, 20);

    let controls = Controls {
        title,
        list,
        name,
        program,
        args,
        cwd,
        env,
        profile,
        what,
        features,
        no_default,
        target,
        build,
        console,
        active: active_box,
        before,
        compound,
    };
    let refresh = {
        let (state, profiles, whats, active) = (
            state.clone(),
            profiles.clone(),
            whats.clone(),
            active.clone(),
        );
        Rc::new(move |app: &mut App| {
            controls.show(app, &state, &profiles, &whats, &active.borrow())
        })
    };

    // Edits go into the selected configuration.
    for (e, field) in [
        (name, 0),
        (program, 1),
        (args, 2),
        (cwd, 3),
        (features, 4),
        (target, 5),
        (before, 6),
        (compound, 7),
    ] {
        let (state, active) = (state.clone(), active.clone());
        app[e].on_change.set(move |app, sender, _| {
            let v = sender
                .downcast_ref::<Edit>()
                .map(|e| e.text().to_string())
                .unwrap_or_default();
            let mut renamed: Option<(String, String)> = None;
            edit(&state, |c| match field {
                0 => {
                    renamed = Some((c.name.clone(), v.trim().to_string()));
                    c.name = v.trim().to_string();
                }
                1 => c.program = v.trim().to_string(),
                2 => c.args = v.trim().to_string(),
                3 => c.cwd = v.trim().to_string(),
                4 => c.features = v.trim().to_string(),
                6 => c.before = crate::workflow::runconfig::split_list(&v),
                7 => c.compound = crate::workflow::runconfig::split_list(&v),
                _ => c.target = v.trim().to_string(),
            });
            if let Some((old, new)) = renamed.filter(|(o, n)| o != n) {
                if *active.borrow() == old {
                    *active.borrow_mut() = new.clone();
                }
                let i = state.selected.get();
                if let Some(lb) = app.get_mut::<ListBox>(list.id())
                    && i < lb.items().len()
                {
                    lb.items_mut().set(i, new);
                }
            }
        });
    }
    {
        let state = state.clone();
        app[env].on_change.set(move |_, sender, _| {
            let v = sender
                .downcast_ref::<Memo>()
                .map(|m| m.text())
                .unwrap_or_default();
            edit(&state, |c| c.env = crate::workflow::parse_env(&v));
        });
    }
    {
        let (state, profiles) = (state.clone(), profiles.clone());
        app[profile].on_select.set(move |_, sender, _| {
            let i = sender
                .downcast_ref::<ComboBox>()
                .map_or(0, |c| c.item_index());
            edit(&state, |c| {
                c.profile = usize::try_from(i - 1)
                    .ok()
                    .and_then(|i| profiles.get(i))
                    .cloned()
                    .unwrap_or_default()
            });
        });
    }
    {
        let (state, whats) = (state.clone(), whats.clone());
        app[what].on_select.set(move |_, sender, _| {
            let i = sender
                .downcast_ref::<ComboBox>()
                .map_or(0, |c| c.item_index());
            let w = usize::try_from(i)
                .ok()
                .filter(|i| *i > 0)
                .and_then(|i| whats.get(i))
                .cloned()
                .unwrap_or_default();
            edit(&state, |c| {
                c.bin.clear();
                c.example.clear();
                if let Some(b) = w.strip_prefix("bin: ") {
                    c.bin = b.to_string();
                } else if let Some(e) = w.strip_prefix("example: ") {
                    c.example = e.to_string();
                }
            });
        });
    }
    {
        let state = state.clone();
        app[console].on_select.set(move |_, sender, _| {
            let i = sender
                .downcast_ref::<ComboBox>()
                .map_or(0, |c| c.item_index());
            edit(&state, |c| {
                c.console = if i == 1 {
                    Console::Terminal
                } else {
                    Console::Output
                }
            });
        });
    }
    for (b, field) in [(no_default, 0), (build, 1)] {
        let state = state.clone();
        app[b].on_change.set(move |_, sender, _| {
            let on = sender
                .downcast_ref::<CheckBox>()
                .is_some_and(CheckBox::checked);
            edit(&state, |c| {
                if field == 0 {
                    c.no_default_features = on
                } else {
                    c.build = on
                }
            });
        });
    }
    {
        let (state, active) = (state.clone(), active.clone());
        app[active_box].on_change.set(move |_, sender, _| {
            if state.loading.get() {
                return;
            }
            let on = sender
                .downcast_ref::<CheckBox>()
                .is_some_and(CheckBox::checked);
            let name = state
                .configs
                .borrow()
                .get(state.selected.get())
                .map(|c| c.name.clone())
                .unwrap_or_default();
            if on {
                *active.borrow_mut() = name;
            } else if *active.borrow() == name {
                active.borrow_mut().clear();
            }
        });
    }
    {
        let (state, refresh) = (state.clone(), refresh.clone());
        app[list].on_selection_change.set(move |app, sender, _| {
            if state.loading.get() {
                return;
            }
            let i = sender
                .downcast_ref::<ListBox>()
                .map_or(-1, |l| l.item_index());
            if let Ok(i) = usize::try_from(i) {
                state.selected.set(i);
                let refresh = refresh.clone();
                app.defer_until_back(sender.base().id(), move |app| refresh(app));
            }
        });
    }
    // New, Copy, Delete.
    for (b, what_button) in [("new", 0), ("copy", 1), ("delete", 2)] {
        let (state, refresh) = (state.clone(), refresh.clone());
        list_bar.on(app, b, move |app| {
            {
                let mut configs = state.configs.borrow_mut();
                let i = state.selected.get();
                match what_button {
                    0 | 1 => {
                        let mut c = if what_button == 1
                            && let Some(c) = configs.get(i)
                        {
                            c.clone()
                        } else {
                            RunConfig::new("")
                        };
                        let base = if what_button == 1 {
                            format!("{} (copy)", c.name)
                        } else {
                            "Configuration".to_string()
                        };
                        let mut n = 1;
                        let mut name = base.clone();
                        while configs.iter().any(|x| x.name.eq_ignore_ascii_case(&name)) {
                            n += 1;
                            name = format!("{base} {n}");
                        }
                        c.name = name;
                        c.discovered = false;
                        configs.push(c);
                        state.selected.set(configs.len() - 1);
                    }
                    _ => {
                        if i < configs.len() {
                            configs.remove(i);
                            state.selected.set(i.saturating_sub(1));
                        }
                    }
                }
            }
            refresh(app);
        });
    }
    refresh(app);
    app.sync();
    let r = app.show_modal(me);
    app.destroy(f);
    if r != ModalResult::Ok {
        return None;
    }
    // Names must be unique and not empty.
    let mut configs = state.configs.take();
    let mut seen: Vec<String> = Vec::new();
    for (i, c) in configs.iter_mut().enumerate() {
        if c.name.trim().is_empty() {
            c.name = format!("Configuration {}", i + 1);
        }
        while seen.iter().any(|s| s.eq_ignore_ascii_case(&c.name)) {
            c.name.push_str(" (2)");
        }
        seen.push(c.name.clone());
    }
    let a = active.borrow().clone();
    let active = configs.iter().any(|c| c.name == a).then_some(a);
    Some((configs, active))
}
