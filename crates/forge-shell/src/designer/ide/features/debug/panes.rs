//! The debugger's panes: Debug Console, Locals, Watches, Call Stack and
//! Breakpoints, each with a short "what goes here and how" text while it
//! is empty.  Locals and Watches edit values in place (F2, or the context
//! menu); the Breakpoints pane lists source, function and data
//! breakpoints and edits a breakpoint's condition and hit count in place.

use std::cell::RefCell;
use std::rc::Rc;

use super::*;
use crate::debug::Breakpoint;
use ccl::comctrls::{TreeCheckArgs, TreeEditedArgs, TreeEditingArgs, TreeExpandArgs};
use ccl::menus::PopupMenu;
use ccl::stdctrls::CheckBoxState;
use ccl::stdctrls::Label;
use ccl::stdctrls::Memo;

/// A tree pane whose nodes have children on demand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pane {
    Locals,
    Watches,
}

/// The panes' controls.
#[derive(Default)]
pub struct Panes {
    pub(super) pages: HashMap<(Pane, NodeId), paging::Page>,
    pub(super) loaded_pages: std::collections::HashSet<(Pane, NodeId)>,
    pub console: Option<Handle<ListBox>>,
    pub console_input: Option<Handle<Memo>>,
    /// The completions shown above the console's input.
    pub completion_list: Option<Handle<ListBox>>,
    pub(super) console_bottom: Option<Handle<Panel>>,
    pub stack: Option<Handle<TreeView>>,
    pub locals: Option<Handle<TreeView>>,
    pub watches: Option<Handle<TreeView>>,
    pub breakpoints: Option<Handle<TreeView>>,
    /// Call Stack nodes: (node, thread, frame index).
    stack_nodes: Vec<(NodeId, i64, Option<usize>)>,
    /// The node of each watch.
    watch_nodes: Vec<NodeId>,
    /// The variable behind each node of Locals and of Watches' children.
    pub(super) local_vars: HashMap<NodeId, Variable>,
    pub(super) watch_vars: HashMap<NodeId, Variable>,
    /// The reference of the scope whose variables are Locals' top level.
    pub(super) locals_scope_ref: i64,
    pub threads: Option<Handle<TreeView>>,
    pub modules: Option<Handle<TreeView>>,
    pub memory_text: Option<Handle<ccl::extra::CodeEdit>>,
    pub memory_address: Option<Handle<Edit>>,
}

/// What Locals shows for a variable whose live range has not started (or
/// has ended) at the paused line.
pub fn not_available(value: &str) -> bool {
    let v = value.trim();
    v == "<variable not available>" || v == "<optimized out>" || v == "<not available>"
}

/// The value typed into a row edited in place: the text after `name = `
/// (or all of it), without the `   (type)` the row shows.
pub fn edited_value(text: &str, type_name: Option<&str>) -> String {
    let mut v = text.split_once(" = ").map_or(text, |(_, v)| v).to_string();
    if let Some(t) = type_name {
        let suffix = format!("   ({t})");
        if let Some(stripped) = v.strip_suffix(&suffix) {
            v = stripped.to_string();
        }
    }
    v.trim().to_string()
}

/// A Breakpoints row edited in place: its condition, hit count and log
/// message (`when <condition>`, `hit count <n>`, `logs "<text>"`; the
/// location before them is kept).
pub fn parse_breakpoint_row(text: &str) -> (String, String, String) {
    let (mut cond, mut hit, mut log) = (String::new(), String::new(), String::new());
    let marks = ["when ", "hit count ", "logs "];
    let mut parts: Vec<(usize, &str)> = marks
        .iter()
        .filter_map(|m| text.find(m).map(|i| (i, *m)))
        .collect();
    parts.sort();
    for (k, (i, m)) in parts.iter().enumerate() {
        let end = parts.get(k + 1).map_or(text.len(), |(j, _)| *j);
        let value = text[i + m.len()..end].trim();
        let value = value.strip_suffix("(disabled)").unwrap_or(value).trim();
        match *m {
            "when " => cond = value.to_string(),
            "hit count " => hit = value.to_string(),
            _ => log = value.trim_matches('"').to_string(),
        }
    }
    (cond, hit, log)
}

/// Lines the console keeps.
const CONSOLE_CAP: usize = 20_000;

pub(super) type Action = fn(&mut DebugFeature, &mut Ide, &mut App);

impl DebugFeature {
    /// A row of buttons at the top of `sheet`.
    pub(super) fn button_bar(
        &self,
        app: &mut App,
        me: ComponentId,
        sheet: ComponentId,
        buttons: &[(&str, &str, Action)],
    ) {
        use crate::designer::ide::iconbar::{self, tool};
        const NAMES: [&str; 12] = [
            "b0", "b1", "b2", "b3", "b4", "b5", "b6", "b7", "b8", "b9", "b10", "b11",
        ];
        let items = buttons
            .iter()
            .take(NAMES.len())
            .enumerate()
            .map(|(i, (caption, hint, _))| {
                let label = caption.trim_end_matches("...");
                tool(
                    NAMES[i],
                    Self::button_icon(label),
                    label,
                    "",
                    hint.to_string(),
                )
            })
            .collect();
        let bar = iconbar::icon_bar(app, me, sheet, "Dbg", items);
        for (i, (_, _, f)) in buttons.iter().take(NAMES.len()).enumerate() {
            let f = *f;
            if let Some(b) = bar.button(app, NAMES[i]) {
                bar.on(app, NAMES[i], move |app| {
                    app.defer_until_back(b, move |app| {
                        features::with_feature::<DebugFeature, _>(app, me, &f);
                    });
                });
            }
        }
    }

    /// The icon of a pane button, by its caption.
    fn button_icon(label: &str) -> &'static str {
        match label {
            "Refresh" => "refresh-cw",
            "Previous" => "chevron-left",
            "Next" => "chevron-right",
            "Copy CSV" => "copy",
            "Add Watch" | "Add" | "New Function" => "plus",
            "Edit Value" | "Edit" | "Properties" => "pencil",
            "Break When Changed" => "octagon-alert",
            "View Memory" => "memory-stick",
            "Collapse All" => "chevrons-down-up",
            "Remove" | "Delete" => "trash-2",
            "Remove All" | "Delete All" => "list-x",
            "Go To" => "locate-fixed",
            "Disable All" => "circle-off",
            "Enable All" => "circle-dot",
            "Switch To" => "arrow-right-left",
            "Run This Thread Only" => "route",
            _ => "circle",
        }
    }

    pub(super) fn tree(app: &mut App, me: ComponentId, sheet: ComponentId) -> Handle<TreeView> {
        let t = app.create_control::<TreeView>(Some(me), sheet);
        app[t].ctl.set_align(Align::Client);
        t
    }

    /// Makes the panes' controls.
    pub(super) fn build_panes(&mut self, ide: &mut Ide, app: &mut App) {
        let me = ide.me();
        // Debug Console: the output, and an expression box.
        if let Some(sheet) = ide.page(PAGE_CONSOLE) {
            let bottom = app.create_control::<Panel>(Some(me), sheet.id());
            {
                let p = &mut app[bottom];
                p.ctl.set_align(Align::Bottom);
                p.ctl.set_height(26);
                p.bevel_outer = BevelKind::None;
            }
            let label = app.create_control::<Label>(Some(me), bottom.id());
            app[label].set_caption("Evaluate:");
            app[label].ctl.set_align(Align::Left);
            app[label].ctl.set_width(64);
            let input = app.create_control::<Memo>(Some(me), bottom.id());
            app[input].ctl.set_align(Align::Client);
            app[input].set_text_hint("An expression to evaluate while paused: Enter evaluates, Shift+Enter adds a line, Up/Down recall, Ctrl+Space or Tab completes; ` starts a debugger command");
            Self::hook_console_input(app, me, input);
            // Completions pop up above the input.
            let list = app.create_control::<ListBox>(Some(me), sheet.id());
            app[list].ctl.set_align(Align::Bottom);
            app[list].ctl.set_height(110);
            app[list].ctl.set_visible(false);
            app[list].ctl.on_dbl_click.set(move |app, sender, _| {
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    features::with_feature::<DebugFeature, _>(app, me, |d, ide, app| {
                        d.accept_completion(ide, app)
                    });
                });
            });
            let lb = app.create_control::<ListBox>(Some(me), sheet.id());
            app[lb].ctl.set_align(Align::Client);
            self.ui.console = Some(lb);
            self.ui.console_input = Some(input);
            self.ui.completion_list = Some(list);
            self.ui.console_bottom = Some(bottom);
        }
        // Locals.
        if let Some(sheet) = ide.page(PAGE_LOCALS) {
            self.button_bar(
                app,
                me,
                sheet.id(),
                &[
                    ("Add Watch", "Watch the selected variable", |d, ide, app| {
                        d.watch_selected_local(ide, app)
                    }),
                    (
                        "Edit Value",
                        "Change the selected variable's value (F2, or double-click)",
                        |d, ide, app| d.edit_selected_value(ide, app),
                    ),
                    (
                        "Break When Changed",
                        "A data breakpoint: stop when the selected variable's value changes",
                        |d, ide, app| d.break_when_value_changes(ide, app),
                    ),
                    (
                        "View Memory",
                        "Show the selected variable's memory in the Memory pane",
                        |d, ide, app| d.view_memory_of_selected(ide, app),
                    ),
                    ("Collapse All", "Collapse every variable", |d, _, app| {
                        d.collapse(app, d.ui.locals)
                    }),
                ],
            );
            let t = Self::tree(app, me, sheet.id());
            Self::hook_lazy(app, me, t, Pane::Locals);
            Self::hook_edit(app, me, t, Pane::Locals);
            app[t].ctl.set_hint("F2 or double-click edits a value; right-click for Add Watch, Break When Value Changes, View Memory.");
            app[t].ctl.set_show_hint(true);
            app[t].ctl.on_dbl_click.set(move |app, sender, _| {
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    features::with_feature::<DebugFeature, _>(app, me, |d, ide, app| {
                        d.edit_selected_value(ide, app)
                    });
                });
            });
            let popup = app.create::<PopupMenu>(Some(me));
            let items: [(&str, Action); 7] = [
                ("Visualize &Data", |d, ide, app| {
                    d.visualize_selected(ide, app)
                }),
                ("&Edit Value\tF2", |d, ide, app| {
                    d.edit_selected_value(ide, app)
                }),
                ("Add &Watch", |d, ide, app| d.watch_selected_local(ide, app)),
                ("&Break When Value Changes", |d, ide, app| {
                    d.break_when_value_changes(ide, app)
                }),
                ("View &Memory", |d, ide, app| {
                    d.view_memory_of_selected(ide, app)
                }),
                ("&Copy Value", |d, ide, app| d.copy_selected_value(ide, app)),
                ("Collapse &All", |d, _, app| d.collapse(app, d.ui.locals)),
            ];
            for (caption, f) in items {
                let mi = app.create_menu_item(Some(me), popup.id(), caption);
                app[mi].on_click.set(move |app, _, _| {
                    features::with_feature::<DebugFeature, _>(app, me, &f);
                });
            }
            app[t].popup_menu = Some(popup.id());
            self.ui.locals = Some(t);
        }
        // Watches.
        if let Some(sheet) = ide.page(PAGE_WATCHES) {
            self.button_bar(
                app,
                me,
                sheet.id(),
                &[
                    (
                        "Add...",
                        "Add a watch expression (Debug > Add Watch)",
                        |d, ide, app| d.execute(ide, app, ADD_WATCH),
                    ),
                    (
                        "Edit...",
                        "Change the selected watch (or double-click it)",
                        |d, ide, app| d.edit_selected_watch(ide, app),
                    ),
                    ("Remove", "Remove the selected watch", |d, ide, app| {
                        d.remove_selected_watch(ide, app)
                    }),
                    ("Remove All", "Remove every watch", |d, ide, app| {
                        d.state.watches.clear();
                        d.watches_changed(ide, app);
                    }),
                ],
            );
            let t = Self::tree(app, me, sheet.id());
            Self::hook_lazy(app, me, t, Pane::Watches);
            Self::hook_edit(app, me, t, Pane::Watches);
            app[t].ctl.set_hint("F2 changes a watch's value (where the adapter can); double-click edits its expression.");
            app[t].ctl.set_show_hint(true);
            app[t].ctl.on_dbl_click.set(move |app, sender, _| {
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    features::with_feature::<DebugFeature, _>(app, me, |d, ide, app| {
                        d.edit_selected_watch(ide, app)
                    });
                });
            });
            self.ui.watches = Some(t);
            let popup = app.create::<PopupMenu>(Some(me));
            let item = app.create_menu_item(Some(me), popup.id(), "Visualize &Data");
            app[item].on_click.set(move |app, _, _| {
                features::with_feature::<DebugFeature, _>(app, me, |d, ide, app| {
                    d.visualize_selected(ide, app)
                });
            });
            app[t].popup_menu = Some(popup.id());
        }
        // Call Stack.
        if let Some(sheet) = ide.page(PAGE_STACK) {
            let t = Self::tree(app, me, sheet.id());
            app[t]
                .ctl
                .set_hint("Double-click a frame to see its source and its locals.");
            app[t].ctl.set_show_hint(true);
            app[t].ctl.on_dbl_click.set(move |app, sender, _| {
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    features::with_feature::<DebugFeature, _>(app, me, |d, ide, app| {
                        d.stack_activated(ide, app)
                    });
                });
            });
            app[t]
                .on_expanding
                .set(move |app, sender, a: &mut TreeExpandArgs| {
                    let (sid, node) = (sender.base().id(), a.node);
                    app.defer_until_back(sid, move |app| {
                        features::with_feature::<DebugFeature, _>(app, me, |d, _, _| {
                            d.stack_expanding(node)
                        });
                    });
                });
            self.ui.stack = Some(t);
        }
        // Breakpoints.
        if let Some(sheet) = ide.page(PAGE_BREAKPOINTS) {
            self.button_bar(
                app,
                me,
                sheet.id(),
                &[
                    ("Properties...", "Condition, hit count and log message of the selected breakpoint", |d, ide, app| {
                        if let Some(id) = d.selected_breakpoint(app) {
                            d.any_properties_dialog(ide, app, id);
                        }
                    }),
                    ("Go To", "Show the selected breakpoint's line (or double-click it)", |d, ide, app| d.goto_selected_breakpoint(ide, app)),
                    ("New Function...", "Break when a function is called, by its name (Debug > Breakpoints > New Function Breakpoint)", |d, ide, app| d.new_function_breakpoint(ide, app)),
                    ("Delete", "Delete the selected breakpoint", |d, ide, app| {
                        if let Some(id) = d.selected_breakpoint(app) {
                            d.delete_any_breakpoint(ide, app, id);
                        }
                    }),
                    ("Delete All", "Delete every breakpoint", |d, ide, app| d.delete_all_breakpoints(ide, app)),
                    ("Disable All", "Keep the breakpoints but stop at none", |d, ide, app| d.enable_all(ide, app, false)),
                    ("Enable All", "Stop at every breakpoint again", |d, ide, app| d.enable_all(ide, app, true)),
                ],
            );
            let t = Self::tree(app, me, sheet.id());
            app[t].set_checkboxes(true);
            app[t].set_read_only(false);
            app[t].ctl.set_hint("The check box enables a breakpoint; double-click goes to it; F2 edits its row in place: type `when <condition>` and `hit count <n>` after the location.");
            app[t]
                .on_editing
                .set(move |_, sender, a: &mut TreeEditingArgs| {
                    let ok = sender
                        .downcast_ref::<TreeView>()
                        .and_then(|t| t.items().get(a.node))
                        .is_some_and(|n| n.data != 0 && n.data < DATA_IDS);
                    a.allow = ok;
                });
            app[t]
                .on_edited
                .set(move |app, sender, a: &mut TreeEditedArgs| {
                    let (sid, node, text) = (sender.base().id(), a.node, a.text.clone());
                    app.defer_until_back(sid, move |app| {
                        let Some(id) = app
                            .get::<TreeView>(sid)
                            .and_then(|t| t.items().get(node))
                            .map(|n| n.data)
                            .filter(|d| *d != 0)
                        else {
                            return;
                        };
                        features::with_feature::<DebugFeature, _>(app, me, |d, ide, app| {
                            d.breakpoint_row_edited(ide, app, id, &text)
                        });
                    });
                });
            app[t].ctl.set_show_hint(true);
            app[t]
                .on_check_state_changed
                .set(move |app, sender, a: &mut TreeCheckArgs| {
                    let (sid, node, on) = (
                        sender.base().id(),
                        a.node,
                        a.state == CheckBoxState::Checked,
                    );
                    app.defer_until_back(sid, move |app| {
                        let Some(id) = app
                            .get::<TreeView>(sid)
                            .and_then(|t| t.items().get(node))
                            .map(|n| n.data)
                            .filter(|d| *d != 0)
                        else {
                            return;
                        };
                        features::with_feature::<DebugFeature, _>(app, me, |d, ide, app| {
                            d.set_any_breakpoint_enabled(ide, app, id, on)
                        });
                    });
                });
            app[t].ctl.on_dbl_click.set(move |app, sender, _| {
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    features::with_feature::<DebugFeature, _>(app, me, |d, ide, app| {
                        d.goto_selected_breakpoint(ide, app)
                    });
                });
            });
            self.ui.breakpoints = Some(t);
        }
    }

    /// Children on demand: expanding a node with a variables reference
    /// asks the adapter for them.
    fn hook_lazy(app: &mut App, me: ComponentId, t: Handle<TreeView>, pane: Pane) {
        app[t]
            .on_expanding
            .set(move |app, sender, a: &mut TreeExpandArgs| {
                let (sid, node) = (sender.base().id(), a.node);
                app.defer_until_back(sid, move |app| {
                    let Some(n) = app
                        .get::<TreeView>(sid)
                        .and_then(|t| t.items().get(node))
                        .cloned()
                    else {
                        return;
                    };
                    if n.children().is_empty() && n.data != 0 {
                        features::with_feature::<DebugFeature, _>(app, me, |d, _, _| {
                            d.expand(pane, node, n.data as i64)
                        });
                    }
                });
            });
    }

    /// Values edited in place: only variables' rows; the row's text before
    /// is kept for a value the adapter refuses.
    fn hook_edit(app: &mut App, me: ComponentId, t: Handle<TreeView>, pane: Pane) {
        app[t].set_read_only(false);
        let before: Rc<RefCell<Option<(NodeId, String)>>> = Rc::default();
        let b = before.clone();
        app[t]
            .on_editing
            .set(move |app, sender, a: &mut TreeEditingArgs| {
                let node = a.node;
                let text = sender
                    .downcast_ref::<TreeView>()
                    .and_then(|t| t.items().get(node))
                    .map(|n| n.text.clone())
                    .unwrap_or_default();
                let ok = features::with_feature::<DebugFeature, _>(app, me, |d, _, _| {
                    d.can_edit(pane, node)
                })
                .unwrap_or(false);
                a.allow = ok;
                *b.borrow_mut() = ok.then_some((node, text));
            });
        app[t]
            .on_edited
            .set(move |app, sender, a: &mut TreeEditedArgs| {
                let Some((node, old)) = before.borrow_mut().take().filter(|(n, _)| *n == a.node)
                else {
                    return;
                };
                let (sid, text) = (sender.base().id(), a.text.clone());
                if text == old {
                    return;
                }
                app.defer_until_back(sid, move |app| {
                    features::with_feature::<DebugFeature, _>(app, me, |d, ide, app| {
                        d.value_edited(ide, app, pane, node, &old, &text)
                    });
                });
            });
    }

    pub(super) fn collapse(&mut self, app: &mut App, t: Option<Handle<TreeView>>) {
        let Some(t) = t else { return };
        let ids: Vec<NodeId> = app[t].items().iter_depth_first().map(|(n, _)| n).collect();
        for n in ids {
            if let Some(node) = app[t].items_mut().get_mut(n) {
                node.expanded = false;
            }
        }
        app[t].ctl.invalidate();
    }

    /// Adds a grayed hint row to `t`.
    pub(super) fn hint(app: &mut App, t: Handle<TreeView>, text: &str) {
        for line in text.lines() {
            let n = app[t].items_mut().add(None, line.to_string());
            if let Some(node) = app[t].items_mut().get_mut(n) {
                node.enabled = false;
            }
        }
    }

    pub(super) fn keys(ide: &Ide, id: &'static str) -> String {
        let k = ide.shortcut_of(cmd(id));
        if k.key.is_some() {
            format!(" ({k})")
        } else {
            String::new()
        }
    }

    /// No program is being debugged: what each pane is for.
    pub(super) fn panes_idle(&mut self, ide: &mut Ide, app: &mut App) {
        let (start, bp) = (Self::keys(ide, START), Self::keys(ide, TOGGLE_BP));
        if let Some(t) = self.ui.locals {
            app[t].items_mut().clear();
            Self::hint(
                app,
                t,
                &format!(
                    "The paused program's variables appear here.\nSet a breakpoint: click left of a line number, or put the caret on the line and press Toggle Breakpoint{bp}.\nThen Debug > Start Debugging{start}; when it stops, expand a variable to see inside it."
                ),
            );
        }
        if let Some(t) = self.ui.stack {
            app[t].items_mut().clear();
            self.ui.stack_nodes.clear();
            Self::hint(
                app,
                t,
                &format!(
                    "The call stack of the paused program appears here: the functions that called the one that stopped.\nDouble-click a frame to see its source and its variables. Debug > Start Debugging{start} starts."
                ),
            );
        }
        if self.ui.console.is_some_and(|c| app[c].count() == 0) {
            let lines = [
                "Debug Console: the program's output and what you evaluate while it is paused.".to_string(),
                format!("Start: Debug > Start Debugging{start} builds with debug information and runs under the debugger."),
                "Evaluate: type an expression below while paused (a variable, a field: v.len, self.items).".to_string(),
                "Adapters: Debug > Debugger Setup says which debuggers are installed (CodeLLDB, lldb-dap, GDB) and how to get one.".to_string(),
            ];
            for l in lines {
                self.console_line(ide, app, &l);
            }
        }
        self.refresh_watches(ide, app);
    }

    /// Paused: the locals are being fetched.
    pub(super) fn panes_paused(&mut self, _ide: &mut Ide, app: &mut App) {
        if let Some(t) = self.ui.locals {
            app[t].items_mut().clear();
        }
        self.ui.local_vars.clear();
    }

    // ---- console ----------------------------------------------------------------------

    /// A line in the Debug Console.
    pub fn console_line(&mut self, _ide: &mut Ide, app: &mut App, text: &str) {
        let Some(lb) = self.ui.console else { return };
        for line in text.lines() {
            if app[lb].count() >= CONSOLE_CAP + 1000 {
                let keep = app[lb].items().as_slice()[1000..].to_vec();
                app[lb].items_mut().set_from_vec(keep);
            }
            app[lb].items_mut().add(line.to_string());
        }
        app.with_taken_as::<ListBox, _>(lb, |app, l| l.scroll_to_end(app));
    }

    pub(super) fn clear_console(&mut self, _ide: &mut Ide, app: &mut App) {
        if let Some(lb) = self.ui.console {
            app[lb].items_mut().clear();
        }
        self.partial.clear();
    }

    /// The console's lines (tests).
    pub fn console_lines(&self, app: &App) -> Vec<String> {
        self.ui
            .console
            .map(|lb| app[lb].items().as_slice().to_vec())
            .unwrap_or_default()
    }

    // ---- locals ---------------------------------------------------------------------------

    pub(super) fn variable_text(v: &Variable) -> String {
        if not_available(&v.value) {
            return format!(
                "{}  (not available here: not initialized yet at this line, or out of scope)",
                v.name
            );
        }
        match &v.type_name {
            Some(t) if !t.is_empty() => format!("{} = {}   ({t})", v.name, v.value),
            _ => format!("{} = {}", v.name, v.value),
        }
    }

    fn add_variable(
        &mut self,
        app: &mut App,
        pane: Pane,
        t: Handle<TreeView>,
        parent: Option<NodeId>,
        v: &Variable,
    ) -> NodeId {
        // A top-level local is shown as the language names it (Nim's C
        // `count_1` is `count`); the stored variable keeps the adapter's
        // name, which setVariable and Add Watch need.
        let text = if pane == Pane::Locals && parent.is_none() {
            Self::variable_text(&Variable {
                name: self.displayed_local(&v.name),
                ..v.clone()
            })
        } else {
            Self::variable_text(v)
        };
        let n = app[t].items_mut().add(parent, text);
        if let Some(node) = app[t].items_mut().get_mut(n) {
            node.data = v.reference.max(0) as u64;
            node.lazy = v.reference > 0;
            if not_available(&v.value) {
                node.font_color = Some(Color::Rgb(0x80, 0x80, 0x80));
            }
        }
        match pane {
            Pane::Locals => self.ui.local_vars.insert(n, v.clone()),
            Pane::Watches => self.ui.watch_vars.insert(n, v.clone()),
        };
        self.install_variable_pages(app, pane, n, v);
        n
    }

    /// The frame's scopes: the first one's variables (Locals) go at the
    /// top level, the others (Registers, Statics) get a collapsed node
    /// each, filled when expanded.  Returns where each scope's variables
    /// go: `None` for the top level, `Some(node)` for a node.
    pub(super) fn locals_scopes(
        &mut self,
        _ide: &mut Ide,
        app: &mut App,
        scopes: &[Scope],
    ) -> Vec<Option<NodeId>> {
        let Some(t) = self.ui.locals else {
            return vec![None; scopes.len()];
        };
        app[t].items_mut().clear();
        self.ui.local_vars.clear();
        self.ui.pages.retain(|(pane, _), _| *pane != Pane::Locals);
        self.ui
            .loaded_pages
            .retain(|(pane, _)| *pane != Pane::Locals);
        self.ui.locals_scope_ref = scopes.first().map_or(0, |s| s.reference);
        if scopes.is_empty() {
            Self::hint(
                app,
                t,
                "This frame has no variables the debugger can show (code without debug information?).",
            );
        }
        scopes
            .iter()
            .enumerate()
            .map(|(i, s)| {
                if i == 0
                    && s.named_variables
                        .unwrap_or(0)
                        .saturating_add(s.indexed_variables.unwrap_or(0))
                        <= paging::PAGE_SIZE
                {
                    return None;
                }
                let n = app[t].items_mut().add(None, s.name.clone());
                if let Some(node) = app[t].items_mut().get_mut(n) {
                    node.bold = true;
                    node.data = s.reference.max(0) as u64;
                    node.lazy = s.reference > 0;
                }
                let v = Variable {
                    name: s.name.clone(),
                    value: String::new(),
                    type_name: None,
                    reference: s.reference,
                    evaluate_name: None,
                    memory_reference: None,
                    named_variables: s.named_variables,
                    indexed_variables: s.indexed_variables,
                };
                self.install_variable_pages(app, Pane::Locals, n, &v);
                Some(n)
            })
            .collect()
    }

    pub(super) fn locals_variables(
        &mut self,
        _ide: &mut Ide,
        app: &mut App,
        node: Option<NodeId>,
        vars: &[Variable],
    ) {
        let Some(t) = self.ui.locals else { return };
        if node.is_none() && vars.is_empty() {
            Self::hint(app, t, "No local variables here.");
        }
        // The top level's variables go above the scope nodes.
        let first_scope = if node.is_none() {
            app[t].items().roots().first().copied()
        } else {
            None
        };
        for v in vars {
            let n = self.add_variable(app, Pane::Locals, t, node, v);
            if let Some(before) = first_scope {
                app[t]
                    .items_mut()
                    .move_to(n, Some(before), ccl::comctrls::NodeAttachMode::Insert);
            }
        }
        if let Some(n) = node
            && let Some(nd) = app[t].items_mut().get_mut(n)
        {
            nd.lazy = false;
            nd.expanded = !vars.is_empty();
        }
        app[t].ctl.invalidate();
    }

    pub(super) fn children_arrived(
        &mut self,
        _ide: &mut Ide,
        app: &mut App,
        pane: Pane,
        node: NodeId,
        vars: &[Variable],
    ) {
        let t = match pane {
            Pane::Locals => self.ui.locals,
            Pane::Watches => self.ui.watches,
        };
        let Some(t) = t else { return };
        if !app[t].items().is_alive(node)
            || !app[t]
                .items()
                .get(node)
                .is_some_and(|n| n.children().is_empty())
        {
            return;
        }
        for v in vars {
            self.add_variable(app, pane, t, Some(node), v);
        }
        if let Some(n) = app[t].items_mut().get_mut(node) {
            n.lazy = false;
            n.expanded = !vars.is_empty();
        }
        app[t].ctl.invalidate();
    }

    /// The text of the Locals pane (tests): `(depth, text)`.
    pub fn locals_rows(&self, app: &App) -> Vec<(usize, String)> {
        self.ui
            .locals
            .map(|t| {
                app[t]
                    .items()
                    .iter_depth_first()
                    .map(|(n, d)| {
                        (
                            d,
                            app[t]
                                .items()
                                .get(n)
                                .map(|n| n.text.clone())
                                .unwrap_or_default(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Expands Locals' row `text` (tests; the user clicks its button).
    pub fn expand_local(&mut self, app: &mut App, text: &str) -> bool {
        let Some(t) = self.ui.locals else {
            return false;
        };
        let Some((node, data)) = app[t]
            .items()
            .iter_depth_first()
            .find(|(n, _)| app[t].items().get(*n).is_some_and(|x| x.text == text))
            .map(|(n, _)| (n, app[t].items().get(n).unwrap().data))
        else {
            return false;
        };
        if data == 0 {
            return false;
        }
        self.expand(Pane::Locals, node, data as i64);
        true
    }

    fn watch_selected_local(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(t) = self.ui.locals else { return };
        let Some(n) = app[t].selected() else {
            ide.set_status(app, "Select a variable in Locals first.");
            return;
        };
        let text = app[t]
            .items()
            .get(n)
            .map(|n| n.text.clone())
            .unwrap_or_default();
        let name = text
            .split(" = ")
            .next()
            .unwrap_or_default()
            .trim()
            .to_string();
        if !name.is_empty() {
            self.add_watch(ide, app, &name);
        }
    }

    // ---- watches ------------------------------------------------------------------------

    pub fn add_watch(&mut self, ide: &mut Ide, app: &mut App, expr: &str) {
        let expr = expr.trim();
        if expr.is_empty() {
            return;
        }
        self.state.watches.push(expr.to_string());
        self.watches_changed(ide, app);
        ide.show_page(app, PAGE_WATCHES);
    }

    fn watches_changed(&mut self, ide: &mut Ide, app: &mut App) {
        self.save_state(ide, app);
        self.tags.retain(|_, tag| {
            !matches!(
                tag,
                Tag::Watch { .. }
                    | Tag::Page {
                        pane: Pane::Watches,
                        ..
                    }
            )
        });
        self.refresh_watches(ide, app);
        if self.phase == Phase::Paused {
            self.evaluate_watches(ide, app);
        }
    }

    fn selected_watch(&self, app: &App) -> Option<usize> {
        let t = self.ui.watches?;
        let mut n = app[t].selected()?;
        while let Some(p) = app[t].items().get(n).and_then(|x| x.parent()) {
            n = p;
        }
        self.ui.watch_nodes.iter().position(|w| *w == n)
    }

    fn edit_selected_watch(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(i) = self.selected_watch(app) else {
            ide.set_status(app, "Select a watch first (or Add... one).");
            return;
        };
        let old = self.state.watches[i].clone();
        if let Some(w) = input_dialog(app, "Edit Watch", "Expression to watch:", &old) {
            if w.trim().is_empty() {
                self.state.watches.remove(i);
            } else {
                self.state.watches[i] = w.trim().to_string();
            }
            self.watches_changed(ide, app);
        }
    }

    fn remove_selected_watch(&mut self, ide: &mut Ide, app: &mut App) {
        if let Some(i) = self.selected_watch(app) {
            self.state.watches.remove(i);
            self.watches_changed(ide, app);
        }
    }

    /// Rebuilds the Watches pane (values come when paused).
    pub(super) fn refresh_watches(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(t) = self.ui.watches else { return };
        app[t].items_mut().clear();
        self.ui.watch_nodes.clear();
        self.ui.watch_vars.clear();
        self.ui.pages.retain(|(pane, _), _| *pane != Pane::Watches);
        self.ui
            .loaded_pages
            .retain(|(pane, _)| *pane != Pane::Watches);
        let paused = self.phase == Phase::Paused;
        for w in self.state.watches.clone() {
            let n = app[t].items_mut().add(
                None,
                if paused {
                    format!("{w} = ...")
                } else {
                    format!("{w}   (evaluated when the program is paused)")
                },
            );
            self.ui.watch_nodes.push(n);
        }
        if self.state.watches.is_empty() {
            let add = Self::keys(ide, ADD_WATCH);
            Self::hint(
                app,
                t,
                &format!(
                    "No watches. Add one with Debug > Add Watch{add}, the Add... button, or right-click an expression in the editor > Add Watch.\nWatches are kept with the project and evaluated each time the program stops."
                ),
            );
        }
        app[t].ctl.invalidate();
    }

    pub(super) fn watch_value(
        &mut self,
        _ide: &mut Ide,
        app: &mut App,
        index: usize,
        result: Result<Variable, String>,
    ) {
        let (Some(t), Some(node), Some(expr)) = (
            self.ui.watches,
            self.ui.watch_nodes.get(index).copied(),
            self.state.watches.get(index).cloned(),
        ) else {
            return;
        };
        let variable = result.as_ref().ok().cloned();
        let (text, reference) = match result {
            Ok(v) => (
                match v.type_name {
                    Some(ty) if !ty.is_empty() => format!("{expr} = {}   ({ty})", v.value),
                    _ => format!("{expr} = {}", v.value),
                },
                v.reference,
            ),
            Err(e) => (format!("{expr}: {e}"), 0),
        };
        let children: Vec<NodeId> = app[t]
            .items()
            .get(node)
            .map(|n| n.children().to_vec())
            .unwrap_or_default();
        for c in children {
            self.ui.watch_vars.remove(&c);
            app[t].items_mut().delete(c);
        }
        self.ui
            .watch_vars
            .retain(|n, _| app[t].items().is_alive(*n));
        self.ui
            .pages
            .retain(|(pane, n), _| *pane != Pane::Watches || app[t].items().is_alive(*n));
        self.ui
            .loaded_pages
            .retain(|(pane, n)| *pane != Pane::Watches || app[t].items().is_alive(*n));
        self.ui.watch_vars.remove(&node);
        self.ui.pages.remove(&(Pane::Watches, node));
        self.ui.loaded_pages.remove(&(Pane::Watches, node));
        self.tags.retain(|_, tag| !matches!(tag, Tag::Page { pane: Pane::Watches, node: n, .. } if *n == node || !app[t].items().is_alive(*n)));
        if let Some(n) = app[t].items_mut().get_mut(node) {
            n.text = text;
            n.data = reference.max(0) as u64;
            n.lazy = reference > 0;
        }
        if let Some(mut v) = variable {
            v.name = expr.clone();
            if v.evaluate_name.is_none() {
                v.evaluate_name = Some(expr);
            }
            self.ui.watch_vars.insert(node, v.clone());
            self.install_variable_pages(app, Pane::Watches, node, &v);
        }
        app[t].ctl.invalidate();
    }

    /// The Watches pane's rows (tests).
    pub fn watch_rows(&self, app: &App) -> Vec<String> {
        self.ui
            .watches
            .map(|t| {
                app[t]
                    .items()
                    .iter_depth_first()
                    .map(|(n, _)| {
                        app[t]
                            .items()
                            .get(n)
                            .map(|n| n.text.clone())
                            .unwrap_or_default()
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    // ---- call stack ------------------------------------------------------------------------

    pub(super) fn refresh_stack_pane(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(t) = self.ui.stack else { return };
        if self.phase == Phase::Idle {
            return;
        }
        app[t].items_mut().clear();
        self.ui.stack_nodes.clear();
        let mut threads = self.threads.clone();
        if threads.is_empty()
            && let Some(id) = self.thread_id
        {
            threads.push(Thread {
                id,
                name: format!("Thread {id}"),
            });
        }
        let mut selected = None;
        for th in &threads {
            let current = Some(th.id) == self.thread_id;
            let label = if current {
                format!("{} (id {}): {}", th.name, th.id, self.stop_reason)
            } else {
                format!("{} (id {})", th.name, th.id)
            };
            let tn = app[t].items_mut().add(None, label);
            self.ui.stack_nodes.push((tn, th.id, None));
            if let Some(n) = app[t].items_mut().get_mut(tn) {
                n.bold = current;
                n.lazy = !current;
                n.expanded = current;
            }
            if current {
                let filter = stepfilter::Filter::current(ide, self.root.as_deref());
                for (i, f) in self.frames.clone().iter().enumerate() {
                    if i != self.frame_index && library_run(&self.frames, i) {
                        continue;
                    }
                    let at = match &f.path {
                        Some(p) => format!(
                            "  {}:{}",
                            p.file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_default(),
                            f.line
                        ),
                        None => "  (no source)".to_string(),
                    };
                    let mark = if i == self.frame_index { "> " } else { "  " };
                    let fnode = app[t]
                        .items_mut()
                        .add(Some(tn), format!("{mark}{}{at}", display_name(&f.name)));
                    if let Some(n) = app[t].items_mut().get_mut(fnode) {
                        n.enabled =
                            f.path.as_ref().is_some_and(|p| p.is_file()) || i == self.frame_index;
                        n.bold = i == self.frame_index;
                        // A frame Step Into skips (library code, `skipFiles`) is dimmed.
                        if filter.active() && stepfilter::is_filtered(&filter, f.path.as_deref()) {
                            n.font_color = Some(Color::Rgb(0x80, 0x80, 0x80));
                        }
                    }
                    self.ui.stack_nodes.push((fnode, th.id, Some(i)));
                    if i == self.frame_index {
                        selected = Some(fnode);
                    }
                }
            }
        }
        if threads.is_empty() {
            Self::hint(app, t, "Waiting for the call stack...");
        }
        app[t].set_selected(selected);
        app[t].ctl.invalidate();
        ide.set_page_badge(app, PAGE_STACK, None);
    }

    /// Another thread's frames (its node was expanded).
    pub(super) fn other_thread_stack(
        &mut self,
        _ide: &mut Ide,
        app: &mut App,
        thread: i64,
        frames: Vec<StackFrame>,
    ) {
        let Some(t) = self.ui.stack else { return };
        let Some(tn) = self
            .ui
            .stack_nodes
            .iter()
            .find(|(_, th, f)| *th == thread && f.is_none())
            .map(|(n, _, _)| *n)
        else {
            return;
        };
        let frames: Vec<StackFrame> = frames
            .into_iter()
            .map(|mut f| {
                self.language_frame(&mut f);
                f
            })
            .collect();
        for (i, f) in frames.iter().enumerate() {
            if library_run(&frames, i) {
                continue;
            }
            let at = match &f.path {
                Some(p) => format!(
                    "  {}:{}",
                    p.file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default(),
                    f.line
                ),
                None => "  (no source)".to_string(),
            };
            app[t]
                .items_mut()
                .add(Some(tn), format!("  {}{at}", display_name(&f.name)));
        }
        if let Some(n) = app[t].items_mut().get_mut(tn) {
            n.lazy = false;
            n.expanded = true;
        }
        app[t].ctl.invalidate();
    }

    fn stack_expanding(&mut self, node: NodeId) {
        let Some(thread) = self
            .ui
            .stack_nodes
            .iter()
            .find(|(n, _, f)| *n == node && f.is_none())
            .map(|(_, t, _)| *t)
        else {
            return;
        };
        if Some(thread) != self.thread_id
            && let Some(s) = self.session.as_mut()
        {
            s.stack(thread);
        }
    }

    /// A Call Stack row was double-clicked: that frame.
    fn stack_activated(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(t) = self.ui.stack else { return };
        let Some(sel) = app[t].selected() else { return };
        if let Some((_, th, Some(i))) = self
            .ui
            .stack_nodes
            .iter()
            .find(|(n, _, _)| *n == sel)
            .copied()
            && Some(th) == self.thread_id
        {
            self.select_frame(ide, app, i);
        }
    }

    /// The Call Stack's rows (tests).
    pub fn stack_rows(&self, app: &App) -> Vec<String> {
        self.ui
            .stack
            .map(|t| {
                app[t]
                    .items()
                    .iter_depth_first()
                    .map(|(n, _)| {
                        app[t]
                            .items()
                            .get(n)
                            .map(|n| n.text.clone())
                            .unwrap_or_default()
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The Call Stack's rows drawn dimmed (frames Step Into skips).
    pub fn dimmed_stack_rows(&self, app: &App) -> Vec<String> {
        self.ui
            .stack
            .map(|t| {
                app[t]
                    .items()
                    .iter_depth_first()
                    .filter_map(|(n, _)| {
                        app[t]
                            .items()
                            .get(n)
                            .filter(|n| n.font_color.is_some())
                            .map(|n| n.text.clone())
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    // ---- breakpoints ----------------------------------------------------------------------

    pub(super) fn refresh_breakpoints_pane(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(t) = self.ui.breakpoints else { return };
        app[t].items_mut().clear();
        let mut list: Vec<Breakpoint> = self.state.breakpoints.all().to_vec();
        list.sort_by(|a, b| a.path.cmp(&b.path).then(a.line.cmp(&b.line)));
        for b in &list {
            let rel = self
                .root
                .as_ref()
                .and_then(|r| b.path.strip_prefix(r).ok())
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|| b.path.to_string_lossy().to_string());
            let mut text = b.describe();
            if let Some(name) = b.path.file_name().map(|n| n.to_string_lossy().to_string()) {
                text = text.replacen(&name, &rel, 1);
            }
            let n = app[t].items_mut().add(None, text);
            if let Some(node) = app[t].items_mut().get_mut(n) {
                node.data = b.id;
                node.check_state = if b.enabled {
                    CheckBoxState::Checked
                } else {
                    CheckBoxState::Unchecked
                };
            }
        }
        for f in self.state.functions.clone() {
            let n = app[t].items_mut().add(None, f.describe());
            if let Some(node) = app[t].items_mut().get_mut(n) {
                node.data = f.id;
                node.check_state = if f.enabled {
                    CheckBoxState::Checked
                } else {
                    CheckBoxState::Unchecked
                };
            }
        }
        for d in self.data_bps.clone() {
            let state = match d.verified {
                _ if !d.enabled => "  (disabled)".to_string(),
                Some(false) => format!(
                    "  (not set{})",
                    d.message.map(|m| format!(": {m}")).unwrap_or_default()
                ),
                _ if !d.armed() => {
                    let place = d
                        .function
                        .as_deref()
                        .map(|f| format!(" in {}", display_name(f)))
                        .unwrap_or_default();
                    match (&self.session, d.message) {
                        (Some(_), Some(m)) => format!("  ({m})"),
                        _ => format!("  (set when the program stops{place})"),
                    }
                }
                _ => String::new(),
            };
            let what = if d.description.is_empty() {
                String::new()
            } else {
                format!("  ({})", d.description)
            };
            let n = app[t]
                .items_mut()
                .add(None, format!("Data: {} changes{what}{state}", d.name));
            if let Some(node) = app[t].items_mut().get_mut(n) {
                node.data = d.id;
                node.check_state = if d.enabled {
                    CheckBoxState::Checked
                } else {
                    CheckBoxState::Unchecked
                };
            }
        }
        for b in self.instr_bps.clone() {
            let state = match b.verified {
                _ if !b.enabled => "  (disabled)".to_string(),
                Some(false) => format!(
                    "  (not set{})",
                    b.message.map(|m| format!(": {m}")).unwrap_or_default()
                ),
                _ => String::new(),
            };
            let label = if b.label.is_empty() {
                String::new()
            } else {
                format!("  {}", b.label)
            };
            let n = app[t].items_mut().add(
                None,
                format!("Instruction: 0x{:X}{label}{state}", b.address),
            );
            if let Some(node) = app[t].items_mut().get_mut(n) {
                node.data = b.id;
                node.check_state = if b.enabled {
                    CheckBoxState::Checked
                } else {
                    CheckBoxState::Unchecked
                };
            }
        }
        let count =
            list.len() + self.state.functions.len() + self.data_bps.len() + self.instr_bps.len();
        if count == 0 {
            let bp = Self::keys(ide, TOGGLE_BP);
            Self::hint(
                app,
                t,
                &format!(
                    "No breakpoints. Click left of a line number, or press Toggle Breakpoint{bp} on a line.\nRight-click a breakpoint in the gutter (or Properties... here) for a condition, a hit count or a log message (a logpoint prints instead of stopping).\nNew Function... breaks when a function is called; Locals > Break When Changed stops when a value changes;\na click left of an instruction in the Disassembly stops at that instruction."
                ),
            );
        }
        app[t].ctl.invalidate();
        ide.set_page_badge(app, PAGE_BREAKPOINTS, (count > 0).then_some(count));
    }

    pub(super) fn selected_breakpoint(&self, app: &App) -> Option<u64> {
        let t = self.ui.breakpoints?;
        let n = app[t].selected()?;
        app[t].items().get(n).map(|n| n.data).filter(|d| *d != 0)
    }

    fn goto_selected_breakpoint(&mut self, ide: &mut Ide, app: &mut App) {
        let id = self.selected_breakpoint(app);
        if id.is_some_and(|id| id >= INSTR_IDS) {
            self.show_disassembly(ide, app);
            return;
        }
        let Some(b) = id.and_then(|id| self.state.breakpoints.get(id)).cloned() else {
            ide.set_status(app, "Function and data breakpoints have no line to go to.");
            return;
        };
        ide.open_file(app, &b.path, Some(TextPos::new(b.line, 0)));
    }

    fn enable_all(&mut self, ide: &mut Ide, app: &mut App, on: bool) {
        let files = self.state.breakpoints.files();
        let ids: Vec<u64> = self.state.breakpoints.all().iter().map(|b| b.id).collect();
        for id in ids {
            if let Some(b) = self.state.breakpoints.get_mut(id) {
                b.enabled = on;
            }
        }
        for f in &mut self.state.functions {
            f.enabled = on;
        }
        for d in &mut self.data_bps {
            d.enabled = on;
        }
        for b in &mut self.instr_bps {
            b.enabled = on;
        }
        for f in files {
            self.breakpoints_changed(ide, app, &f);
        }
        self.functions_changed(ide, app);
        self.send_data_breakpoints();
        self.data_bps_changed(ide, app);
        self.instruction_breakpoints_changed(ide, app);
    }

    /// The Breakpoints pane's rows (tests).
    pub fn breakpoint_rows(&self, app: &App) -> Vec<String> {
        self.ui
            .breakpoints
            .map(|t| {
                app[t]
                    .items()
                    .iter_depth_first()
                    .map(|(n, _)| {
                        app[t]
                            .items()
                            .get(n)
                            .map(|n| n.text.clone())
                            .unwrap_or_default()
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// A frame's function for people: Nim's `_ZN2np4mainE` is `np::main`.
/// Whether frame `i` continues a run of library code (named for what it
/// is, without source or line, as the frame before it): the Call Stack
/// shows such a run as one row.
pub fn library_run(frames: &[StackFrame], i: usize) -> bool {
    let lib = |f: &StackFrame| {
        f.path.is_none()
            && f.line == 0
            && (f.name == crate::lang::debug::EXTERNAL_CODE
                || f.name == crate::lang::debug::CCL_RUNTIME_CODE)
    };
    i > 0 && lib(&frames[i]) && lib(&frames[i - 1])
}

pub fn display_name(name: &str) -> String {
    let Some(mut rest) = name.strip_prefix("_ZN") else {
        return name.to_string();
    };
    let mut parts = Vec::new();
    while let Some(digits) =
        Some(rest.chars().take_while(|c| c.is_ascii_digit()).count()).filter(|d| *d > 0)
    {
        let Ok(n) = rest[..digits].parse::<usize>() else {
            break;
        };
        let Some(part) = rest.get(digits..digits + n) else {
            break;
        };
        parts.push(part.to_string());
        rest = &rest[digits + n..];
    }
    if parts.is_empty() {
        name.to_string()
    } else {
        parts.join("::")
    }
}

impl Panes {
    /// The watches' rows, in order.
    pub(super) fn watch_nodes_list(&self) -> &[NodeId] {
        &self.watch_nodes
    }
}
